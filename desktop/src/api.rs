#[path = "native/conflicts.rs"]
mod conflicts;
pub use conflicts::local_conflicts;
#[path = "native/failures.rs"]
pub mod failures;
#[path = "native/media_fetch.rs"]
pub mod media_fetch;
use crate::{cache::Cache, data::Baseline};
use reqwest::{Method, Url, blocking::Client};
use std::{
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};

struct Call {
    method: String,
    path: String,
    body: Option<String>,
}

struct Reply {
    status: u16,
    headers: failures::Headers,
    body: String,
}

impl Reply {
    /// Every caller reports a failed status through this one mapping.
    fn accepted(self) -> Result<String, &'static str> {
        if (200..300).contains(&self.status) {
            Ok(self.body)
        } else {
            Err(failures::status(&self))
        }
    }
}

#[path = "native/reads.rs"]
mod reads;

pub struct Backend {
    reads: reads::Shared,
    token: RwLock<String>,
    // A local profile has neither a GitHub transport nor a cache of another account.
    client: Option<Client>,
    pub(crate) cache: Option<Cache>,
    limits: failures::Limits,
    /// The permissions of a classic or OAuth token. Fine-grained tokens don't report any.
    scopes: Mutex<Option<String>>,
    pub projects: failures::Projects,
    /// The last complete dashboard search, for the cheap change check.
    pub(crate) synced: Mutex<Option<Arc<Baseline>>>,
}
const LOCAL_ONLY: &str =
    "Sign in to GitHub to use this feature. Your local chats will stay on this device.";

fn endpoint(path: &str) -> Result<Url, &'static str> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['\\', '#'])
        || path.split('/').any(|p| p == "..")
    {
        return Err("Invalid GitHub path.");
    }
    let url =
        Url::parse(&format!("https://api.github.com{path}")).map_err(|_| "Invalid address.")?;
    match url.path().split('/').nth(1) {
        Some(
            "graphql" | "user" | "repos" | "notifications" | "search" | "users" | "orgs" | "issues"
            | "organizations" | "events",
        ) => Ok(url),
        _ => Err("Unknown GitHub endpoint."),
    }
}

impl Backend {
    pub fn mark_read(&self, thread: Option<&str>) -> Result<(), &'static str> {
        let (method, path, body) = match thread {
            Some(id) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => {
                ("PATCH", format!("/notifications/threads/{id}"), None)
            }
            Some(_) => return Err("Invalid notification."),
            None => (
                "PUT",
                "/notifications".into(),
                Some(
                    serde_json::json!({
                        "read": true, "last_read_at": jiff::Timestamp::now().to_string()
                    })
                    .to_string(),
                ),
            ),
        };
        self.request(Call {
            method: method.into(),
            path,
            body,
        })?
        .accepted()
        .map(|_| ())
    }

    pub fn set_pull_milestone(
        &self,
        repo: &str,
        number: u64,
        milestone: u64,
    ) -> Result<(), &'static str> {
        self.request(Call {
            method: "PATCH".into(),
            path: format!("/repos/{repo}/issues/{number}"),
            body: Some(serde_json::json!({"milestone": milestone}).to_string()),
        })?
        .accepted()
        .map(|_| ())
    }

    pub fn job_log(&self, repo: &str, job: u64) -> Result<String, &'static str> {
        let reply = self.request(Call {
            method: "GET".into(),
            path: format!("/repos/{repo}/actions/jobs/{job}/logs"),
            body: None,
        })?;
        match reply.status {
            // Logs of unfinished or expired jobs are missing.
            404 | 410 => Err("Log not available."),
            _ => reply.accepted(),
        }
    }

    pub fn json(
        &self,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, &'static str> {
        if body.is_none() {
            return self.reads.get(path, || self.fetch_json(path, None));
        }
        self.fetch_json(path, body)
    }

    fn fetch_json(
        &self,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, &'static str> {
        let response = self.request(Call {
            method: if body.is_some() { "POST" } else { "GET" }.into(),
            path: path.into(),
            body: body.map(|v| v.to_string()),
        })?;
        if path == "/graphql" && response.status == 200 {
            return self.graphql(response);
        }
        let body = response.accepted()?;
        if body.trim().is_empty()
            && ["/rerun", "/cancel", "/approve", "/pending_deployments"]
                .iter()
                .any(|suffix| path.ends_with(suffix))
        {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&body).map_err(|_| "Invalid GitHub response.")
    }

    fn graphql(&self, response: Reply) -> Result<serde_json::Value, &'static str> {
        let value: serde_json::Value =
            serde_json::from_str(&response.body).map_err(|_| "Invalid GitHub response.")?;
        if failures::graphql_throttled(&value) {
            let now = failures::now();
            self.limits.observe("/graphql", &response, true, now);
            return Err(self
                .limits
                .blocked("/graphql", now)
                .map_or(failures::LIMIT, |(_, message)| message));
        }
        if failures::unusable(&value) {
            return Err(failures::graphql(&value));
        }
        Ok(value)
    }

    /// When a dashboard refresh may be sent again after GitHub reported a limit.
    pub fn paused_until(&self) -> Option<u64> {
        self.limits
            .blocked("/graphql", failures::now())
            .map(|(until, _)| until)
    }

    pub fn lacks_project_scope(&self) -> bool {
        let app = ["github_pat_", "ghu_", "ghs_"];
        if app.iter().any(|prefix| self.token().starts_with(prefix)) {
            return false;
        }
        self.scopes
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|scopes| !scopes.split(',').any(|scope| scope.trim() == "project"))
    }

    fn token(&self) -> String {
        self.token.read().unwrap().clone()
    }

    /// Any method. Successful replies without a body, such as 204, return null.
    pub fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, &'static str> {
        let body = self
            .request(Call {
                method: method.into(),
                path: path.into(),
                body: body.map(|v| v.to_string()),
            })?
            .accepted()?;
        if body.trim().is_empty() {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&body).map_err(|_| "Invalid GitHub response.")
    }

    pub fn uses_token(&self, token: &str) -> bool {
        !self.is_local() && *self.token.read().unwrap() == token
    }

    /// Continue with a new token of the same account, so open work keeps its connection.
    pub fn adopt(&self, renewed: &Self) {
        if self.is_local() || renewed.is_local() {
            return;
        }
        let token = renewed.token();
        if let Some(cache) = &self.cache {
            cache.adopt(&token, crate::data::SNAPSHOT);
        }
        *self.token.write().unwrap() = token;
        self.reads.invalidate();
        *self.scopes.lock().unwrap() = renewed.scopes.lock().unwrap().clone();
        *self.synced.lock().unwrap() = renewed.synced.lock().unwrap().clone();
        self.projects.reset();
        if !renewed.projects.available() {
            self.projects.deny();
        }
    }

    pub fn client() -> Result<Client, &'static str> {
        // Requests share one HTTP/2 connection. The checks notice when it died, for example
        // while the computer slept, before every request on it runs into its own timeout.
        let shared = reqwest::Client::builder()
            .http2_keep_alive_interval(Duration::from_secs(8))
            .http2_keep_alive_timeout(Duration::from_secs(5));
        reqwest::blocking::ClientBuilder::from(shared)
            .user_agent("Diffy-Desktop")
            .https_only(true)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "The GitHub client could not start.")
    }

    pub fn new(token: String) -> Result<Self, &'static str> {
        let client = Self::client()?;
        let cache = Cache::open(&token);
        Ok(Self::assemble(token, Some(client), cache))
    }

    pub fn local() -> Self {
        Self::assemble(String::new(), None, None)
    }

    pub fn is_local(&self) -> bool {
        self.client.is_none()
    }

    fn assemble(token: String, client: Option<Client>, cache: Option<Cache>) -> Self {
        Self {
            reads: Default::default(),
            cache,
            client,
            token: RwLock::new(token),
            limits: Default::default(),
            scopes: Default::default(),
            projects: Default::default(),
            synced: Default::default(),
        }
    }

    pub fn avatar(&self, url: &str) -> Option<Vec<u8>> {
        if !url.starts_with("https://avatars.githubusercontent.com/") {
            return None;
        }
        if let Some(bytes) = self.cache.as_ref().and_then(|db| db.recent(url, 86400)) {
            return Some(bytes);
        }
        // Authentication is attached only by request(), never to avatar downloads.
        let bytes = self
            .client
            .as_ref()?
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()
            .ok()?
            .error_for_status()
            .ok()?
            .bytes()
            .ok()?;
        if let Some(db) = &self.cache {
            db.save(url, &bytes);
        }
        Some(bytes.to_vec())
    }

    fn request(&self, call: Call) -> Result<Reply, &'static str> {
        if call.path == "/diffy/ai" && call.method == "POST" {
            let body = crate::ai::handle(call.body.as_deref().unwrap_or_default())?;
            return Ok(Reply {
                status: 200,
                headers: Default::default(),
                body,
            });
        }
        let client = self.client.as_ref().ok_or(LOCAL_ONLY)?;
        // A read begun before a write must not be joined after that write.
        let _invalidate = (call.method != "GET"
            && (call.path != "/graphql"
                || call
                    .body
                    .as_deref()
                    .is_some_and(|body| body.contains("mutation"))))
        .then(|| self.reads.writing());
        let url = endpoint(&call.path)?;
        let method = match call.method.as_str() {
            "GET" => Method::GET,
            "POST" => Method::POST,
            "PUT" => Method::PUT,
            "DELETE" => Method::DELETE,
            "PATCH" => Method::PATCH,
            _ => return Err("Invalid method."),
        };
        if let Some((_, message)) = self.limits.blocked(&call.path, failures::now()) {
            return Err(message);
        }
        let token = self.token();
        let cache = if method == Method::GET && !url.path().ends_with("/logs") {
            self.cache.as_ref()
        } else {
            None
        };
        let mut req = client
            .request(method, url)
            .bearer_auth(&token)
            .header("Accept", "application/vnd.github+json");
        if let Some(body) = call.body {
            req = req.header("Content-Type", "application/json").body(body);
        }
        let cached = cache.and_then(|db| db.get(&call.path));
        if let Some(hit) = &cached {
            req = req.header("If-None-Match", &hit.etag);
        }
        let response = req.send().map_err(|e| failures::transport(&e))?;
        let mut headers = failures::Headers::new();
        for name in failures::HEADERS {
            if let Some(v) = response.headers().get(name).and_then(|v| v.to_str().ok()) {
                headers.insert(name.to_owned(), v.to_owned());
            }
        }
        let status = response.status().as_u16();
        if status == 304
            && let Some(hit) = cached
        {
            if let Some(interval) = hit.interval {
                headers.entry("x-poll-interval".into()).or_insert(interval);
            }
            let reply = Reply {
                status: 200,
                headers,
                body: hit.body,
            };
            self.limits
                .observe(&call.path, &reply, false, failures::now());
            return Ok(reply);
        }
        let body = response.text().map_err(|_| "Incomplete GitHub response.")?;
        if let Some(scopes) = headers.get("x-oauth-scopes")
            && self.uses_token(&token)
        {
            *self.scopes.lock().unwrap() = Some(scopes.clone());
        }
        // A renewed token may see other data, so late replies must not enter its cache.
        if status == 200
            && self.uses_token(&token)
            && let (Some(db), Some(tag)) = (cache, headers.get("etag"))
        {
            let _ = db.put(
                &call.path,
                tag,
                &body,
                headers.get("x-poll-interval").map(String::as_str),
            );
        }
        let reply = Reply {
            status,
            headers,
            body,
        };
        self.limits
            .observe(&call.path, &reply, false, failures::now());
        Ok(reply)
    }
}

/// A backend without a cache for tests that never reach the network.
#[cfg(test)]
pub(crate) fn test_backend(token: &str) -> Backend {
    Backend::assemble(token.into(), Some(Client::new()), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_profile_never_uses_github_credentials_or_network() {
        let local = Backend::local();
        let signed_in = test_backend("example");
        local.adopt(&signed_in);
        signed_in.adopt(&local);
        assert!(signed_in.uses_token("example"));
        assert!(local.is_local() && local.cache.is_none() && local.token().is_empty());
        assert!(!local.uses_token(""));
        assert_eq!(local.json("/user", None), Err(LOCAL_ONLY));
        assert_eq!(
            local.json("/graphql", Some(serde_json::json!({}))),
            Err(LOCAL_ONLY)
        );
        assert_eq!(local.mark_read(None), Err(LOCAL_ONLY));
        assert!(
            local
                .avatar("https://avatars.githubusercontent.com/u/1")
                .is_none()
        );
    }

    /// Run with `cargo test --release measure_connections -- --ignored --nocapture`.
    #[test]
    #[ignore = "uses the network"]
    fn measure_connections() {
        let get = |client: &Client| {
            let reply = client.get("https://api.github.com/zen").send().unwrap();
            let version = reply.version();
            reply.bytes().unwrap();
            version
        };
        let old = || {
            Client::builder()
                .http1_only()
                .user_agent("Diffy-Desktop")
                .build()
        };
        for (name, shared) in [("before", false), ("now", true)] {
            let mut times = vec![];
            let mut version = None;
            for _ in 0..3 {
                let client = if shared {
                    Backend::client().unwrap()
                } else {
                    old().unwrap()
                };
                version = Some(get(&client));
                let start = std::time::Instant::now();
                std::thread::scope(|s| {
                    for _ in 0..4 {
                        s.spawn(|| get(&client));
                    }
                });
                times.push(start.elapsed());
            }
            times.sort();
            println!("{name}: {version:?}, 4 parallel requests {:?}", times[1]);
        }
    }

    #[test]
    fn confines_requests_to_github() {
        for path in [
            "https://example.com",
            "//example.com",
            "/repos/../other",
            "/repos\\foo",
        ] {
            assert!(endpoint(path).is_err());
        }
        assert_eq!(
            endpoint("/repos/o/r/actions/runs?actor=me")
                .unwrap()
                .host_str(),
            Some("api.github.com")
        );
    }

    fn reply(body: serde_json::Value) -> Reply {
        Reply {
            status: 200,
            headers: Default::default(),
            body: body.to_string(),
        }
    }

    #[test]
    fn graphql_limits_stop_requests_until_the_deadline() {
        let api = test_backend("gho_test");
        let error = serde_json::json!({"errors":[{"type":"RATE_LIMITED"}]});
        assert!(failures::limited(api.graphql(reply(error)).unwrap_err()));
        assert!(api.paused_until().unwrap() > failures::now());
        // Blocked before anything is sent.
        assert!(failures::limited(api.json("/user", None).unwrap_err()));
        let partial =
            serde_json::json!({"data":{"nodes":[null,{"id":"A"}]},"errors":[{"type":"NOT_FOUND"}]});
        assert_eq!(api.graphql(reply(partial.clone())).unwrap(), partial);
    }

    #[test]
    fn only_tokens_that_report_scopes_can_lack_projects() {
        let api = test_backend("gho_test");
        assert!(!api.lacks_project_scope());
        let set = |api: &Backend, value: &str| *api.scopes.lock().unwrap() = Some(value.into());
        set(&api, "gist, read:org, repo");
        assert!(api.lacks_project_scope());
        api.projects.deny();
        let renewed = test_backend("gho_new");
        set(&renewed, "gist, project, repo");
        api.adopt(&renewed);
        assert!(api.uses_token("gho_new") && !api.lacks_project_scope());
        assert!(api.projects.available());
        let fine = test_backend("github_pat_x");
        set(&fine, "");
        assert!(!fine.lacks_project_scope());
    }
}
