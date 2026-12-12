use serde::{Deserialize, de::DeserializeOwned};
use std::process::Command;

type Result<T> = std::result::Result<T, &'static str>;

fn api<T: DeserializeOwned>(args: &[&str]) -> Result<T> {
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
    let output = gh
        .args(["api", "--hostname", "github.com"])
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(|_| "GitHub CLI fehlt. Installiere gh und führe gh auth login aus.")?;
    if !output.status.success() {
        return Err(
            "GitHub nicht erreichbar. Verbindung, Berechtigungen und gh auth status prüfen.",
        );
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
