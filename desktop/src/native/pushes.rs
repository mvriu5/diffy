//! GitHub's "had recent pushes" banner: branches the viewer pushed in the last hour that
//! still have changes to propose and no open pull request.
use super::*;

const RECENT: &str = r#"query{viewer{login repositories(first:10,affiliations:[OWNER,COLLABORATOR,ORGANIZATION_MEMBER],orderBy:{field:PUSHED_AT,direction:DESC}){nodes{nameWithOwner pushedAt isArchived}} repositoriesContributedTo(first:25,includeUserRepositories:true,contributionTypes:[COMMIT,PULL_REQUEST,ISSUE,PULL_REQUEST_REVIEW,REPOSITORY],orderBy:{field:PUSHED_AT,direction:DESC}){nodes{nameWithOwner pushedAt isArchived}}}}"#;
const BRANCHES: &str = r#"query($o:String!,$n:String!,$cursor:String){repository(owner:$o,name:$n){defaultBranchRef{name target{oid}} refs(refPrefix:"refs/heads/",first:100,after:$cursor){pageInfo{hasNextPage endCursor} nodes{name target{... on Commit{oid committedDate author{user{login}} committer{user{login}}}}}}}}"#;
/// Pushes older than this are no longer suggested, like on GitHub.
const WINDOW: i64 = 60 * 60;

#[derive(Clone, PartialEq)]
pub(super) struct Push {
    pub repo: String,
    pub branch: String,
    pub head: String,
    pub pushed_at: String,
    pub base: String,
}
impl Push {
    pub fn key(&self) -> String {
        format!("{}#{}@{}", self.repo, self.branch, self.head)
    }
}

fn age(raw: &str) -> Option<i64> {
    let then = raw.parse::<jiff::Timestamp>().ok()?;
    Some(jiff::Timestamp::now().as_second() - then.as_second())
}

// A squash or rebase merge can leave the original branch tip outside the base history.
fn needs_pr(pulls: &V, head: &str) -> bool {
    pulls.as_array().is_some_and(|prs| {
        !prs.iter().any(|pr| {
            pr["state"] == "open" || (!pr["merged_at"].is_null() && pr["head"]["sha"] == head)
        })
    })
}

fn should_suggest(
    api: &api::Backend,
    repo: &str,
    owner: &str,
    branch: &str,
    base: &str,
    head: &str,
) -> Result<bool> {
    if head.is_empty() || base.is_empty() || head == base {
        return Ok(false);
    }
    let mut url = reqwest::Url::parse("https://api.github.com/").unwrap();
    url.query_pairs_mut()
        .append_pair("head", &format!("{owner}:{branch}"))
        .append_pair("state", "all")
        .append_pair("sort", "updated")
        .append_pair("direction", "desc")
        .append_pair("per_page", "100");
    let pulls = api.json(
        &format!("/repos/{repo}/pulls?{}", url.query().unwrap()),
        None,
    )?;
    if !needs_pr(&pulls, head) {
        return Ok(false);
    }
    // Also cover direct merges, branches pointing to an older base, and renamed branches.
    let comparison = api.json(
        &format!("/repos/{repo}/compare/{base}...{head}?per_page=1"),
        None,
    )?;
    Ok(comparison["ahead_by"].as_u64().is_some_and(|n| n > 0))
}

/// Recent branches by the viewer without an open pull request, newest first.
fn recent(api: &api::Backend, active: std::sync::Weak<()>) -> Result<Vec<Push>> {
    let data = editors::gql(api, RECENT, json!({}))?;
    let viewer = &data["viewer"];
    let login = text(viewer, "login").to_owned();
    let mut repos: Vec<String> = vec![];
    for r in nodes(&viewer["repositories"]["nodes"])
        .iter()
        .chain(nodes(&viewer["repositoriesContributedTo"]["nodes"]).iter())
    {
        let name = text(r, "nameWithOwner").to_owned();
        if r["isArchived"] != true
            && age(text(r, "pushedAt")).is_some_and(|s| s < WINDOW)
            && !repos.contains(&name)
        {
            repos.push(name)
        }
    }
    let mut found = vec![];
    for repo in repos.into_iter().take(8) {
        let Some((owner, name)) = repo.split_once('/') else {
            continue;
        };
        let load = |cursor: Option<&str>| {
            if active.upgrade().is_none() {
                return Err("Stopped.");
            }
            editors::gql(api, BRANCHES, json!({"o":owner,"n":name,"cursor":cursor}))
        };
        let Ok(data) = load(None) else {
            continue;
        };
        let r = &data["repository"];
        let base = text(&r["defaultBranchRef"], "name").to_owned();
        let Ok(branches) = pagination::connection(r["refs"].clone(), |cursor| {
            Ok(load(Some(cursor))?["repository"]["refs"].take())
        }) else {
            continue;
        };
        for b in nodes(&branches) {
            if active.upgrade().is_none() {
                return Err("Stopped.");
            }
            let t = &b["target"];
            let branch = text(b, "name");
            let mine = text(&t["author"]["user"], "login") == login
                || text(&t["committer"]["user"], "login") == login;
            let when = text(t, "committedDate");
            if branch == base || !mine || !age(when).is_some_and(|s| s < WINDOW) {
                continue;
            }
            let head = text(t, "oid");
            let base_oid = text(&r["defaultBranchRef"]["target"], "oid");
            if should_suggest(api, &repo, owner, branch, base_oid, head).unwrap_or(false) {
                found.push(Push {
                    repo: repo.clone(),
                    branch: branch.to_owned(),
                    head: head.to_owned(),
                    pushed_at: when.to_owned(),
                    base: base.clone(),
                })
            }
        }
    }
    found.sort_by(|a, b| b.pushed_at.cmp(&a.pushed_at));
    Ok(found)
}

/// The last part of a branch as a title: "fix/login-redirect" → "Login redirect".
fn title_of(branch: &str) -> String {
    let name = branch
        .rsplit('/')
        .next()
        .unwrap_or(branch)
        .replace(['-', '_'], " ");
    let mut chars = name.trim().chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn push_form(push: &Push, data: &Overview, chat: &chat::State) -> compose::Compose {
    let source = chat.pushed_issue(&push.repo, &push.branch);
    let known = source
        .map(|(n, _)| n)
        .or_else(|| branch_issue(&push.branch))
        .and_then(|n| data.issue(&push.repo, n));
    let (n, title) = known
        .map(|row| (number(row), text(row, "title")))
        .or(source)
        .unwrap_or_default();
    compose::Compose {
        repo: push.repo.clone(),
        issue: Some(n),
        issue_title: title.to_owned(),
        base: push.base.clone(),
        head: push.branch.clone(),
        title: if title.is_empty() {
            title_of(&push.branch)
        } else {
            title.into()
        },
        prefer_project: known
            .map(|row| text(&row["projectItems"]["nodes"][0]["project"], "id"))
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
        ..Default::default()
    }
}

impl Board {
    pub(super) fn load_pushes(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        self.push_generation += 1;
        let generation = self.push_generation;
        self.push_scan = Arc::new(());
        let active = Arc::downgrade(&self.push_scan);
        let task = cx.background_spawn(async move { recent(&api, active) });
        cx.spawn(async move |this, cx| {
            if let Ok(list) = task.await {
                let _ = this.update(cx, |b, cx| {
                    if generation == b.push_generation && b.pushes != list {
                        b.pushes = list;
                        cx.notify()
                    }
                });
            }
        })
        .detach();
    }
    fn pr_from_push(&mut self, push: &Push, cx: &mut Context<Self>) {
        self.form = push_form(push, &self.data, &self.chat);
        self.autofocus = Some(Field::Title);
        self.load_issue_meta(cx);
        self.panel = "pr".into();
        self.panel_error = None;
        self.options_open = false;
        self.request_id += 1;
        cx.notify()
    }
    /// Banners above the todo list, one per recent push.
    pub(super) fn push_banners(&self, cx: &mut Context<Self>) -> Option<Div> {
        let shown: Vec<&Push> = self
            .pushes
            .iter()
            .filter(|p| {
                !self.preferences.excludes(&p.repo)
                    && age(&p.pushed_at).is_some_and(|s| s < WINDOW)
                    && !self.dismissed_pushes.contains(&p.key())
            })
            .take(3)
            .collect();
        if shown.is_empty() {
            return None;
        }
        let mut list = col().gap(px(CONTROL_GAP));
        for (i, push) in shown.into_iter().enumerate() {
            let (create, dismiss) = (push.clone(), push.key());
            list = list.child(
                row()
                    .gap(px(10.))
                    .px(px(INSET))
                    .h(px(48.))
                    .bg(rgb(0x1a1608))
                    .border_1()
                    .border_color(rgb(0x4a3b12))
                    .rounded(px(CARD_RADIUS))
                    .child(icon("branch", GOLD))
                    .child(
                        label(push.branch.clone(), FG, 12.)
                            .font_family("Geist Mono")
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(SMALL_RADIUS))
                            .bg(rgb(0x2a2310)),
                    )
                    .child(label("in", MUTED, 13.))
                    .child(
                        self.repo_link(&push.repo, FG, 13., cx)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .min_w_0(),
                    )
                    .child(label(
                        format!("pushed {}", notifications::ago(&push.pushed_at)),
                        MUTED,
                        13.,
                    ))
                    .child(div().flex_1())
                    .child(
                        primary(
                            self.accent,
                            button("Create pull request").id(("push-pr", i)),
                        )
                        .border_color(rgb(self.accent.hover))
                        .on_click(cx.listener(move |b, _, _, cx| b.pr_from_push(&create, cx))),
                    )
                    .child(
                        row()
                            .id(("push-dismiss", i))
                            .size(px(26.))
                            .justify_center()
                            .rounded(px(BUTTON_RADIUS))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0x2a2310)))
                            .child(icon("close", MUTED))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.dismissed_pushes.insert(dismiss.clone());
                                cx.notify()
                            })),
                    ),
            )
        }
        Some(list)
    }
}

#[test]
fn branch_titles() {
    assert_eq!(title_of("fix/login-redirect"), "Login redirect");
    assert_eq!(title_of("add_hubspot"), "Add hubspot");
}

#[test]
fn merged_tip_is_not_a_new_push() {
    let merged =
        json!([{"state":"closed","merged_at":"2026-12-13T09:00:00Z","head":{"sha":"abc"}}]);
    assert!(!needs_pr(&merged, "abc"));
    assert!(needs_pr(&merged, "def"));
    assert!(!needs_pr(
        &json!([{"state":"open","head":{"sha":"abc"}}]),
        "def"
    ));
    assert!(needs_pr(
        &json!([{"state":"closed","merged_at":null,"head":{"sha":"abc"}}]),
        "abc"
    ));
    assert!(needs_pr(&json!([]), "abc"));
    assert!(!needs_pr(&V::Null, "abc"));
}

#[test]
fn push_prefills_only_the_matching_issue_and_keeps_its_label() {
    let chat = chat::State::default();
    let data = Overview {
        assigned: vec![
            Arc::new(
                json!({"repository":{"nameWithOwner":"other/repo"},"number":452,"title":"Wrong repo"}),
            ),
            Arc::new(
                json!({"repository":{"nameWithOwner":"org/repo"},"number":452,"title":"Test Login & Recovery","projectItems":{"nodes":[{"project":{"id":"Project"}}]}}),
            ),
        ],
        ..Default::default()
    };
    let mut push = Push {
        repo: "org/repo".into(),
        branch: "feature/452-test-login".into(),
        head: "abc".into(),
        base: "main".into(),
        pushed_at: String::new(),
    };
    let mut form = push_form(&push, &data, &chat);
    assert_eq!(form.issue, Some(452));
    assert_eq!(form.title, "Test Login & Recovery");
    assert_eq!(form.prefer_project.as_deref(), Some("Project"));
    form.title = "Edited title".into();
    assert_eq!(form.issue_title, "Test Login & Recovery");
    push.branch = "fix/453-something".into();
    assert_eq!(push_form(&push, &data, &chat).issue, Some(0));
    push.branch = "fix/login-redirect".into();
    assert_eq!(push_form(&push, &data, &chat).title, "Login redirect");
}
