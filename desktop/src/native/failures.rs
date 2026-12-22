//! Turns GitHub failures into one clear message and remembers when to stay quiet.
use super::Reply;
use serde_json::Value as V;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub const OFFLINE: &str = "No connection to GitHub.";
pub const TIMEOUT: &str = "GitHub took too long to respond. Check your connection.";
pub const SIGN_IN: &str = "Your GitHub sign-in expired or was revoked. Please sign in again.";
pub const LIMIT: &str = "GitHub's hourly request limit is used up.";
pub const SLOW_DOWN: &str = "GitHub asked Diffy to slow down for a moment.";
const REJECTED: &str = "GitHub rejected the request.";
const SSO: &str =
    "This organization requires single sign-on. Authorize GitHub CLI for it on GitHub, then retry.";
const RESTRICTED: &str =
    "This organization restricts third-party apps. An owner has to approve GitHub CLI.";
const FORBIDDEN: &str = "You don't have permission for this on GitHub.";
const NOT_FOUND: &str = "Not found on GitHub, or your account has no access to it.";
const INVALID: &str = "GitHub did not accept this data. Check it and try again.";
const SERVER: &str = "GitHub is having problems. Try again in a moment.";
const SCOPE: &str = "Your GitHub sign-in lacks a permission needed for this.";
const PROJECT_SCOPE: &str = "Your GitHub sign-in lacks the \"project\" permission. Allow project access on the dashboard or run: gh auth refresh --scopes project";

/// Response headers needed for caching, limits and permissions.
pub(super) const HEADERS: [&str; 8] = [
    "etag",
    "x-poll-interval",
    "x-oauth-scopes",
    "retry-after",
    "x-ratelimit-remaining",
    "x-ratelimit-reset",
    "x-ratelimit-resource",
    "date",
];

pub(super) type Headers = BTreeMap<String, String>;

pub fn connection(error: &'static str) -> bool {
    error == OFFLINE || error == TIMEOUT
}

pub fn limited(error: &'static str) -> bool {
    error == LIMIT || error == SLOW_DOWN
}

pub(super) fn transport(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() && !error.is_connect() {
        TIMEOUT
    } else {
        OFFLINE
    }
}

fn organization(message: &str) -> Option<&'static str> {
    if message.contains("saml") || message.contains("single sign-on") {
        Some(SSO)
    } else if message.contains("oauth app access restrictions") {
        Some(RESTRICTED)
    } else {
        None
    }
}

/// The message for an unsuccessful HTTP status.
pub(super) fn status(reply: &Reply) -> &'static str {
    let body = reply.body.to_lowercase();
    if throttled(reply, &body) {
        return if primary(&reply.headers) {
            LIMIT
        } else {
            SLOW_DOWN
        };
    }
    match reply.status {
        401 => SIGN_IN,
        403 => organization(&body).unwrap_or(FORBIDDEN),
        404 => NOT_FOUND,
        405 => "GitHub does not allow this action right now.",
        409 => "This conflicts with a newer change on GitHub. Refresh and try again.",
        410 | 451 => "This is no longer available on GitHub.",
        400 | 422 => INVALID,
        500.. => SERVER,
        _ => REJECTED,
    }
}

fn errors(reply: &V) -> &[V] {
    reply["errors"].as_array().map_or(&[], Vec::as_slice)
}

fn kind(error: &V) -> &str {
    error["type"].as_str().unwrap_or_default()
}

fn message(error: &V) -> String {
    error["message"].as_str().unwrap_or_default().to_lowercase()
}

pub(super) fn graphql_throttled(reply: &V) -> bool {
    errors(reply).iter().any(|e| {
        kind(e).starts_with("RATE_LIMIT") || message(e).contains("exceeded a secondary rate limit")
    })
}

/// The message for GraphQL errors, which GitHub sends with HTTP 200.
pub fn graphql(reply: &V) -> &'static str {
    if graphql_throttled(reply) {
        return LIMIT;
    }
    if let Some(found) = errors(reply).iter().find_map(|e| organization(&message(e))) {
        return found;
    }
    if project_denied(reply) {
        return PROJECT_SCOPE;
    }
    errors(reply)
        .iter()
        .find_map(|e| match kind(e) {
            "INSUFFICIENT_SCOPES" => Some(SCOPE),
            "FORBIDDEN" => Some(FORBIDDEN),
            "NOT_FOUND" => Some(NOT_FOUND),
            "UNPROCESSABLE" => Some(INVALID),
            "SERVICE_UNAVAILABLE" | "INTERNAL" => Some(SERVER),
            _ if message(e).contains("something went wrong") || message(e).contains("timeout") => {
                Some(SERVER)
            }
            _ => None,
        })
        .unwrap_or(REJECTED)
}

fn scope_error(error: &V) -> bool {
    kind(error) == "INSUFFICIENT_SCOPES" && message(error).contains("project")
}

fn project_path(error: &V) -> bool {
    error["path"].as_array().is_some_and(|path| {
        path.iter()
            .filter_map(V::as_str)
            .any(|p| p == "projectItems" || p == "projectsV2")
    })
}

/// Whether leaving out the project fields could make this query succeed.
pub fn project_failed(reply: &V) -> bool {
    errors(reply)
        .iter()
        .any(|e| scope_error(e) || project_path(e))
}

/// Whether the account may not read projects, as opposed to a passing failure.
pub fn project_denied(reply: &V) -> bool {
    errors(reply)
        .iter()
        .any(|e| scope_error(e) || project_path(e) && kind(e) == "FORBIDDEN")
}

/// Callers handle partial data, missing project access and rejected input themselves.
/// Everything else without any usable data gets a precise message here.
pub(super) fn unusable(reply: &V) -> bool {
    let empty = match &reply["data"] {
        V::Object(data) => data.is_empty() || data.len() == 1 && data.values().all(V::is_null),
        _ => true,
    };
    empty
        && !errors(reply).is_empty()
        && !project_failed(reply)
        && errors(reply).iter().all(|e| kind(e) != "UNPROCESSABLE")
}

// ---------- Limits ----------

fn header<T: std::str::FromStr>(headers: &Headers, name: &str) -> Option<T> {
    headers.get(name)?.trim().parse().ok()
}

fn primary(headers: &Headers) -> bool {
    !headers.contains_key("retry-after") && header(headers, "x-ratelimit-remaining") == Some(0u64)
}

fn throttled(reply: &Reply, body: &str) -> bool {
    reply.status == 429
        || reply.status == 403
            && (reply.headers.contains_key("retry-after")
                || primary(&reply.headers)
                || body.contains("rate limit")
                || body.contains("abuse detection"))
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

fn resource(path: &str) -> &'static str {
    match path.split(['/', '?']).nth(1) {
        Some("graphql") => "graphql",
        Some("search") => "search",
        _ => "core",
    }
}

/// Deadlines from GitHub. Primary limits stop one resource, secondary limits stop everything.
#[derive(Default)]
pub(super) struct Limits(Mutex<HashMap<&'static str, (u64, &'static str)>>);

const EVERYTHING: &str = "";

impl Limits {
    pub fn blocked(&self, path: &str, now: u64) -> Option<(u64, &'static str)> {
        let mut limits = self.0.lock().unwrap();
        limits.retain(|_, (until, _)| *until > now);
        [EVERYTHING, resource(path)]
            .iter()
            .filter_map(|key| limits.get(key).copied())
            .max()
    }

    /// Learns from every reply. `graphql` marks a limit reported with HTTP 200.
    pub fn observe(&self, path: &str, reply: &Reply, graphql: bool, now: u64) {
        let headers = &reply.headers;
        let failed = graphql || reply.status >= 400 && throttled(reply, &reply.body.to_lowercase());
        let own = headers
            .get("x-ratelimit-resource")
            .is_none_or(|name| name == resource(path));
        // Use GitHub's clock for the reset time in case the local one is off.
        let clock = headers
            .get("date")
            .and_then(|raw| jiff::fmt::rfc2822::parse(raw).ok())
            .map_or(now, |date| date.timestamp().as_second().max(0) as u64);
        let reset = header::<u64>(headers, "x-ratelimit-reset")
            .map(|at| at.saturating_sub(clock).max(1))
            .filter(|_| own && primary(headers));
        let retry = headers.get("retry-after").filter(|_| failed).map(|raw| {
            match raw.trim().parse::<u64>() {
                Ok(seconds) => seconds,
                Err(_) => jiff::fmt::rfc2822::parse(raw).map_or(60, |date| {
                    (date.timestamp().as_second().max(0) as u64).saturating_sub(clock)
                }),
            }
        });
        let (key, wait, message) = match (retry, reset) {
            (Some(wait), _) => (EVERYTHING, wait, SLOW_DOWN),
            (None, Some(wait)) => (resource(path), wait, LIMIT),
            // GitHub recommends at least a minute when it gives no time.
            (None, None) if failed => (EVERYTHING, 60, SLOW_DOWN),
            _ => return,
        };
        // Limits reset hourly. Never trust a broken header for longer.
        let until = now + wait.clamp(1, 3700);
        let mut limits = self.0.lock().unwrap();
        let entry = limits.entry(key).or_insert((until, message));
        if entry.0 < until {
            *entry = (until, message);
        }
    }
}

/// Remembers that this sign-in cannot read projects, so searches skip those fields.
#[derive(Default)]
pub struct Projects(Mutex<Option<Instant>>);

impl Projects {
    const RECHECK: u64 = 3600;

    pub fn available(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .is_none_or(|at| at.elapsed().as_secs() >= Self::RECHECK)
    }
    pub fn deny(&self) {
        *self.0.lock().unwrap() = Some(Instant::now());
    }
    pub fn reset(&self) {
        *self.0.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reply(status: u16, headers: &[(&str, &str)], body: &str) -> Reply {
        Reply {
            status,
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: body.into(),
        }
    }

    #[test]
    fn statuses_have_distinct_messages() {
        let plain = |code| status(&reply(code, &[], ""));
        assert_eq!(plain(401), SIGN_IN);
        assert_eq!(plain(403), FORBIDDEN);
        assert_eq!(plain(404), NOT_FOUND);
        assert_eq!(plain(422), INVALID);
        assert_eq!(plain(502), SERVER);
        assert_eq!(plain(418), REJECTED);
        assert_eq!(plain(429), SLOW_DOWN);
        let sso = "Resource protected by organization SAML enforcement.";
        assert_eq!(status(&reply(403, &[], sso)), SSO);
        let used = [("x-ratelimit-remaining", "0")];
        assert_eq!(status(&reply(403, &used, "")), LIMIT);
        // A used-up budget does not explain a missing page.
        assert_eq!(status(&reply(404, &used, "")), NOT_FOUND);
        assert_eq!(status(&reply(403, &[("retry-after", "5")], "")), SLOW_DOWN);
    }

    #[test]
    fn graphql_errors_are_mapped_and_partial_data_survives() {
        let failed = |kind: &str, text: &str| json!({"data":{"node":null},"errors":[{"type":kind,"message":text}]});
        assert_eq!(graphql(&failed("RATE_LIMITED", "")), LIMIT);
        assert_eq!(graphql(&failed("NOT_FOUND", "")), NOT_FOUND);
        assert_eq!(
            graphql(&failed("FORBIDDEN", "Organization SAML enforcement")),
            SSO
        );
        assert_eq!(graphql(&json!({"errors":[{"message":"?"}]})), REJECTED);
        assert!(unusable(&failed("NOT_FOUND", "")));
        assert!(!unusable(&failed("UNPROCESSABLE", "")));
        assert!(!unusable(&json!({"data":{"node":null}})));
        assert!(!unusable(
            &json!({"data":{"a":null,"b":null},"errors":[{"type":"NOT_FOUND"}]})
        ));
        assert!(!unusable(
            &json!({"data":{"nodes":[null]},"errors":[{"type":"NOT_FOUND"}]})
        ));
    }

    #[test]
    fn only_project_access_errors_disable_projects() {
        let scope = json!({"errors":[{"type":"INSUFFICIENT_SCOPES","message":"The 'projectItems' field requires one of the following scopes: ['read:project']"}]});
        assert!(project_denied(&scope) && project_failed(&scope) && !unusable(&scope));
        let path = json!(["search", "nodes", 0, "projectItems"]);
        assert!(project_denied(
            &json!({"errors":[{"type":"FORBIDDEN","path":path}]})
        ));
        let passing = json!({"errors":[{"message":"Something went wrong","path":path}]});
        assert!(project_failed(&passing) && !project_denied(&passing));
        for other in [
            json!({"errors":[{"type":"RATE_LIMITED","message":"project"}]}),
            json!({"errors":[{"type":"FORBIDDEN","path":["search","nodes",0]}]}),
            json!({"errors":[{"type":"INSUFFICIENT_SCOPES","message":"requires read:org"}]}),
        ] {
            assert!(!project_failed(&other) && !project_denied(&other));
        }
    }

    #[test]
    fn primary_limits_stop_one_resource_until_the_reset() {
        let limits = Limits::default();
        let used = [
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", "1300"),
            ("x-ratelimit-resource", "graphql"),
        ];
        limits.observe("/graphql", &reply(200, &used, ""), true, 1000);
        assert_eq!(limits.blocked("/graphql", 1299), Some((1300, LIMIT)));
        assert!(limits.blocked("/repos/a/b", 1001).is_none());
        assert!(limits.blocked("/graphql", 1300).is_none());
        // GitHub's own clock decides how long that is.
        let skewed = [
            used[0],
            ("x-ratelimit-reset", "120"),
            ("date", "Thu, 01 Jan 1970 00:01:00 GMT"),
        ];
        limits.observe("/user", &reply(403, &skewed, ""), false, 5000);
        assert_eq!(limits.blocked("/user", 5001), Some((5060, LIMIT)));
    }

    #[test]
    fn secondary_limits_stop_everything_and_default_to_a_minute() {
        let limits = Limits::default();
        limits.observe("/user", &reply(200, &[], ""), false, 0);
        limits.observe("/user", &reply(403, &[], "no access"), false, 0);
        assert!(limits.blocked("/user", 1).is_none());
        limits.observe(
            "/user",
            &reply(429, &[("retry-after", "30")], ""),
            false,
            100,
        );
        assert_eq!(limits.blocked("/graphql", 101), Some((130, SLOW_DOWN)));
        assert!(limits.blocked("/graphql", 130).is_none());
        let body = "You have exceeded a secondary rate limit.";
        limits.observe("/user", &reply(403, &[], body), false, 200);
        assert_eq!(
            limits.blocked("/search/issues", 201),
            Some((260, SLOW_DOWN))
        );
    }
}
