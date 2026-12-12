use serde::{Deserialize, de::DeserializeOwned};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

type Result<T> = std::result::Result<T, &'static str>;

fn cli() -> Command {
    #[cfg(windows)]
    let mut gh = {
        let bundled = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("tools/gh.exe")));
        match bundled {
            Some(path) if path.is_file() => Command::new(path),
            _ => Command::new("gh"),
        }
    };
    #[cfg(not(windows))]
    let mut gh = Command::new("gh");
    #[cfg(target_os = "macos")]
    gh.env(
        "PATH",
        format!(
            "/opt/homebrew/bin:/usr/local/bin:{}",
            std::env::var("PATH").unwrap_or_default()
        ),
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        gh.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    gh.env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1");
    gh
}

// gh writes instructions and diagnostics to stderr. Only surface the device code.
fn device_code(line: &str) -> Option<&str> {
    let (_, code) = line.split_once("First copy your one-time code: ")?;
    let code = code.trim();
    let valid = code.len() == 9
        && code.bytes().enumerate().all(|(i, b)| {
            if i == 4 {
                b == b'-'
            } else {
                b.is_ascii_uppercase() || b.is_ascii_digit()
            }
        });
    valid.then_some(code)
}

pub fn login(codes: async_channel::Sender<String>) -> Result<()> {
    let mut child = cli()
        .args([
            "auth",
            "login",
            "--hostname",
            "github.com",
            "--web",
            "--clipboard=false",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "GitHub CLI konnte nicht gestartet werden.")?;
    let stderr = child.stderr.take().expect("piped stderr");
    for line in BufReader::new(stderr)
        .lines()
        .map_while(std::result::Result::ok)
    {
        if let Some(code) = device_code(&line) {
            let _ = codes.try_send(code.to_owned());
        }
    }
    if child.wait().is_ok_and(|status| status.success()) {
        Ok(())
    } else {
        Err("Anmeldung fehlgeschlagen oder Code abgelaufen. Bitte erneut versuchen.")
    }
}

fn api<T: DeserializeOwned>(args: &[&str]) -> Result<T> {
    let output = cli()
        .args(["api", "--hostname", "github.com"])
        .args(args)
        .output()
        .map_err(|_| "GitHub CLI fehlt. Installiere gh und führe gh auth login aus.")?;
    if !output.status.success() {
        return Err("GitHub-Daten nicht verfügbar. Bitte Anmeldung und Verbindung prüfen.");
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Unerwartete Antwort von GitHub.")
}

#[derive(Deserialize)]
struct Response {
    data: Overview,
}

#[derive(Deserialize)]
pub struct Overview {
    pub viewer: Viewer,
    pub assigned: Search,
    pub reviews: Search,
}

#[derive(Deserialize)]
pub struct Viewer {
    pub login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    pub issue_count: usize,
    pub nodes: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub number: u64,
    pub title: String,
    pub url: String,
    repository: Repository,
    comments: Comments,
    is_draft: Option<bool>,
    mergeable: Option<String>,
    review_decision: Option<String>,
    commits: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Repository {
    #[serde(rename = "nameWithOwner")]
    name: String,
}

#[derive(Deserialize)]
struct Comments {
    #[serde(rename = "totalCount")]
    count: usize,
}

impl Item {
    pub fn repo(&self) -> &str {
        &self.repository.name
    }

    pub fn kind(&self) -> &'static str {
        match self.is_draft {
            None => "Issue",
            Some(true) => "Entwurf",
            Some(false) => "PR",
        }
    }

    pub fn details(&self) -> String {
        let mut parts = vec![format!("{} #{}", self.kind(), self.number)];
        if self.comments.count > 0 {
            parts.push(format!("{} Komm.", self.comments.count));
        }
        match self.review_decision.as_deref() {
            Some("APPROVED") => parts.push("Freigegeben".into()),
            Some("CHANGES_REQUESTED") => parts.push("Änderungen angefordert".into()),
            Some("REVIEW_REQUIRED") => parts.push("Review nötig".into()),
            _ => {}
        }
        parts.join("   ·   ")
    }

    pub fn status(&self) -> &str {
        if self.mergeable.as_deref() == Some("CONFLICTING") {
            return "conflict";
        }
        self.commits
            .as_ref()
            .and_then(|c| c.pointer("/nodes/0/commit/statusCheckRollup/state"))
            .and_then(|s| s.as_str())
            .unwrap_or("open")
    }
}

pub fn overview() -> Result<Overview> {
    let mut data = api::<Response>(&[
        "graphql",
        "-f",
        &format!("query={}", include_str!("overview.graphql")),
    ])?
    .data;
    for search in [&mut data.assigned, &mut data.reviews] {
        search.nodes.sort_by(|a, b| a.repo().cmp(b.repo()));
    }
    Ok(data)
}

#[derive(Deserialize)]
struct Repo {
    full_name: String,
    archived: bool,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}

#[derive(Deserialize)]
pub struct Run {
    pub display_title: String,
    pub html_url: String,
    pub name: Option<String>,
    pub head_branch: Option<String>,
    pub status: String,
    pub conclusion: Option<String>,
    pub created_at: String,
    #[serde(skip)]
    pub repo: String,
}

#[derive(Default)]
pub struct Activity {
    pub runs: Vec<Run>,
    pub failed_repos: usize,
}

pub fn activity(login: &str) -> Result<Activity> {
    let repos: Vec<Repo> = api(&[
        "user/repos?sort=pushed&per_page=12&affiliation=owner,collaborator,organization_member",
    ])?;
    let mut result = Activity::default();
    for group in repos.chunks(4) {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = group
                .iter()
                .filter(|r| !r.archived)
                .map(|r| {
                    let repo = &r.full_name;
                    (
                        repo,
                        scope.spawn(move || {
                            api::<Runs>(&[&format!(
                                "repos/{repo}/actions/runs?actor={login}&per_page=10"
                            )])
                        }),
                    )
                })
                .collect();
            for (repo, job) in jobs {
                match job.join() {
                    Ok(Ok(list)) => {
                        for mut run in list.workflow_runs {
                            run.repo = repo.clone();
                            result.runs.push(run);
                        }
                    }
                    _ => result.failed_repos += 1,
                }
            }
        });
    }
    result.runs.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_displays_device_codes() {
        assert_eq!(
            device_code("! First copy your one-time code: AB12-CD34"),
            Some("AB12-CD34")
        );
        assert_eq!(device_code("diagnostic: AB12-CD34"), None);
        assert_eq!(
            device_code("! First copy your one-time code: invalid"),
            None
        );
    }

    #[test]
    fn distinguishes_issues_and_pr_checks() {
        let mut value = json!({"title":"Test","url":"https://github.com/a/b/issues/1","number":1,
            "repository":{"nameWithOwner":"a/b"},"comments":{"totalCount":0}});
        let issue: Item = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(issue.kind(), "Issue");
        assert_eq!(issue.status(), "open");
        value["isDraft"] = json!(false);
        value["commits"] = json!({"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]});
        let mut pr: Item = serde_json::from_value(value).unwrap();
        assert_eq!(pr.kind(), "PR");
        assert_eq!(pr.status(), "SUCCESS");
        pr.mergeable = Some("CONFLICTING".into());
        assert_eq!(pr.status(), "conflict");
    }
}
