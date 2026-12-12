use crate::cache::Cache;
use reqwest::{Method, Url, blocking::Client};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc, time::Duration};

#[derive(Deserialize)]
pub struct Call {
    pub id: u32,
    method: String,
    path: String,
    body: Option<String>,
}

#[derive(Serialize)]
struct Reply {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

pub struct Backend {
    token: String,
    client: Client,
    cache: Option<Cache>,
}

fn endpoint(path: &str) -> Result<Url, &'static str> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['\\', '#'])
        || path.split('/').any(|p| p == "..")
    {
        return Err("Ungültiger GitHub-Pfad.");
    }
    let url =
        Url::parse(&format!("https://api.github.com{path}")).map_err(|_| "Ungültige Adresse.")?;
    match url.path().split('/').nth(1) {
        Some(
            "graphql" | "user" | "repos" | "notifications" | "search" | "users" | "orgs" | "issues"
            | "organizations" | "events",
        ) => Ok(url),
        _ => Err("Unbekannter GitHub-Endpunkt."),
    }
}

impl Backend {
    pub fn new(token: String) -> Result<Self, &'static str> {
        let client = Client::builder()
            .user_agent("Gitboard-Desktop")
            .https_only(true)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "GitHub-Client konnte nicht starten.")?;
        Ok(Self {
            cache: Cache::open(&token),
            token,
            client,
        })
    }

    fn request(&self, call: Call) -> Result<Reply, &'static str> {
        let url = endpoint(&call.path)?;
        let method = match call.method.as_str() {
            "GET" => Method::GET,
            "POST" => Method::POST,
            "PUT" => Method::PUT,
            "DELETE" => Method::DELETE,
            "PATCH" => Method::PATCH,
            _ => return Err("Ungültige Methode."),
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
        let response = req.send().map_err(|_| "Keine Verbindung zu GitHub.")?;
        let mut headers = BTreeMap::new();
        for name in [
            "x-ratelimit-remaining",
            "x-ratelimit-reset",
            "x-ratelimit-limit",
            "x-oauth-scopes",
            "x-poll-interval",
            "etag",
        ] {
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
                headers,
            });
        }
        let body = response
            .text()
            .map_err(|_| "GitHub-Antwort unvollständig.")?;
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
        Ok(Reply {
            status,
            body,
            headers,
        })
    }

    // Keep blocking HTTP and SQLite away from the GPUI thread.
    pub fn workers(self, results: async_channel::Sender<String>) -> async_channel::Sender<Call> {
        let (tx, rx) = async_channel::unbounded::<Call>();
        let backend = Arc::new(self);
        for _ in 0..6 {
            let rx = rx.clone();
            let results = results.clone();
            let backend = backend.clone();
            std::thread::spawn(move || {
                while let Ok(call) = rx.recv_blocking() {
                    let id = call.id;
                    let result = backend.request(call);
                    let Ok(json) = serde_json::to_string(&result) else {
                        continue;
                    };
                    if results
                        .send_blocking(format!("window.gitboardReply?.({id},{json})"))
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        tx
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
