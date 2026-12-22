#[path = "native/conflicts.rs"]
mod conflicts;
pub use conflicts::local_conflicts;
#[path = "native/media_fetch.rs"]
pub mod media_fetch;
use crate::cache::Cache;
use reqwest::{Method, Url, blocking::Client};
use std::{collections::BTreeMap, time::Duration};

struct Call {
    method: String,
    path: String,
    body: Option<String>,
}

struct Reply {
    status: u16,
    body: String,
}

pub struct Backend {
    token: String,
    client: Client,
    pub(crate) cache: Option<Cache>,
}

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
        let reply = self.request(Call {
            method: method.into(),
            path,
            body,
        })?;
        if (200..300).contains(&reply.status) {
            Ok(())
        } else {
            Err("Could not mark notifications as read.")
        }
    }

    pub fn set_pull_milestone(
        &self,
        repo: &str,
        number: u64,
        milestone: u64,
    ) -> Result<(), &'static str> {
        let reply = self.request(Call {
            method: "PATCH".into(),
            path: format!("/repos/{repo}/issues/{number}"),
            body: Some(serde_json::json!({"milestone": milestone}).to_string()),
        })?;
        if (200..300).contains(&reply.status) {
            Ok(())
        } else {
            Err("Could not set the pull request milestone.")
        }
    }

    pub fn job_log(&self, repo: &str, job: u64) -> Result<String, &'static str> {
        let reply = self.request(Call {
            method: "GET".into(),
            path: format!("/repos/{repo}/actions/jobs/{job}/logs"),
            body: None,
        })?;
        if reply.status == 200 {
            Ok(reply.body)
        } else {
            Err("Log not available.")
        }
    }

    pub fn json(
        &self,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, &'static str> {
        let response = self.request(Call {
            method: if body.is_some() { "POST" } else { "GET" }.into(),
            path: path.into(),
            body: body.map(|v| v.to_string()),
        })?;
        if !(200..300).contains(&response.status) {
            return Err("GitHub rejected the request.");
        }
        if response.body.trim().is_empty()
            && ["/rerun", "/cancel", "/approve", "/pending_deployments"]
                .iter()
                .any(|suffix| path.ends_with(suffix))
        {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&response.body).map_err(|_| "Invalid GitHub response.")
    }

    /// Any method. Successful replies without a body, such as 204, return null.
    pub fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, &'static str> {
        let response = self.request(Call {
            method: method.into(),
            path: path.into(),
            body: body.map(|v| v.to_string()),
        })?;
        if !(200..300).contains(&response.status) {
            return Err("GitHub rejected the request.");
        }
        if response.body.trim().is_empty() {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&response.body).map_err(|_| "Invalid GitHub response.")
    }

    pub fn uses_token(&self, token: &str) -> bool {
        self.token == token
    }

    pub fn new(token: String) -> Result<Self, &'static str> {
        let client = Client::builder()
            .user_agent("Diffy-Desktop")
            .https_only(true)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "The GitHub client could not start.")?;
        Ok(Self {
            cache: Cache::open(&token),
            token,
            client,
        })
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
            return Ok(Reply { status: 200, body });
        }
        let url = endpoint(&call.path)?;
        let method = match call.method.as_str() {
            "GET" => Method::GET,
            "POST" => Method::POST,
            "PUT" => Method::PUT,
            "DELETE" => Method::DELETE,
            "PATCH" => Method::PATCH,
            _ => return Err("Invalid method."),
        };
        let cache = if method == Method::GET && !url.path().ends_with("/logs") {
            self.cache.as_ref()
        } else {
            None
        };
        let mut req = self
            .client
            .request(method, url)
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json");
        if let Some(body) = call.body {
            req = req.header("Content-Type", "application/json").body(body);
        }
        let cached = cache.and_then(|db| db.get(&call.path));
        if let Some(hit) = &cached {
            req = req.header("If-None-Match", &hit.etag);
        }
        let response = req.send().map_err(|_| "No connection to GitHub.")?;
        let mut headers = BTreeMap::new();
        for name in ["x-poll-interval", "etag"] {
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
            return Ok(Reply {
                status: 200,
                body: hit.body,
            });
        }
        let body = response.text().map_err(|_| "Incomplete GitHub response.")?;
        if status == 200
            && let (Some(db), Some(tag)) = (cache, headers.get("etag"))
        {
            let _ = db.put(
                &call.path,
                tag,
                &body,
                headers.get("x-poll-interval").map(String::as_str),
            );
        }
        Ok(Reply { status, body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
