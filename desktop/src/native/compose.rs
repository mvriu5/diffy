use super::*;

// Assign the authenticated creator, independently of any requested reviewers.
pub(super) fn assign_created_pr(
    repo: &str,
    created: &V,
    viewer: &str,
    post: impl FnOnce(&str, V) -> Result<V>,
) -> bool {
    let Some(number) = created["number"].as_u64() else {
        return false;
    };
    let author = text(&created["user"], "login");
    let login = if author.is_empty() { viewer } else { author };
    if login.is_empty() {
        return false;
    }
    let assigned = |issue: &V| {
        nodes(&issue["assignees"])
            .iter()
            .any(|user| text(user, "login").eq_ignore_ascii_case(login))
    };
    assigned(created)
        || post(
            &format!("/repos/{repo}/issues/{number}/assignees"),
            json!({"assignees":[login]}),
        )
        .is_ok_and(|issue| assigned(&issue))
}

#[test]
fn draft_assignment_checks_returned_assignees() {
    let pr = json!({"number":42,"draft":true,"user":{"login":"Me"}});
    assert!(assign_created_pr("org/repo", &pr, "", |path, body| {
        assert_eq!(path, "/repos/org/repo/issues/42/assignees");
        assert_eq!(body, json!({"assignees":["Me"]}));
        Ok(json!({"assignees":[{"login":"me"}]}))
    }));
    assert!(!assign_created_pr("org/repo", &pr, "Me", |_, _| Ok(
        json!({"assignees":[]})
    )));
    assert!(!assign_created_pr("org/repo", &pr, "Me", |_, _| Err(
        "Denied"
    )));
}

pub(super) fn pull_body(body: &str, n: u64) -> String {
    if n == 0 {
        return body.to_owned();
    }
    let closing = format!("Closes #{n}");
    if body
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case(&closing))
    {
        return body.to_owned();
    }
    if body.trim().is_empty() {
        closing
    } else {
        format!("{}\n\n{closing}", body.trim_end())
    }
}

#[test]
fn push_link_survives_description_edits_without_duplicate_references() {
    assert_eq!(pull_body("Summary", 452), "Summary\n\nCloses #452");
    assert_eq!(pull_body("Summary", 0), "Summary");
    assert_eq!(pull_body("closes #452", 452), "closes #452");
    assert_eq!(pull_body("", 452), "Closes #452");
}

#[derive(Default)]
pub(super) struct Compose {
    pub repo: String,
    pub issue: Option<u64>,
    pub issue_title: String,
    pub base: String,
    pub head: String,
    pub title: String,
    pub body: String,
    pub generating: bool,
    pub field: usize,
    pub busy: bool,
    pub draft: bool,
    pub draft_changed: Option<std::time::Instant>,
    pub created_issue: Option<u64>,
    pub labels: Vec<String>,
    pub milestone: Option<u64>,
    /// New issue: what the chosen repository offers, and what was picked.
    pub meta: Meta,
    pub assignee: String,
    pub project: Option<usize>,
    pub status: Option<usize>,
    pub sprint: Option<usize>,
    pub blocked: Vec<V>,
    /// Pull requests: requested reviewers, and the board of the issue it closes.
    pub reviewers: Vec<String>,
    pub prefer_project: Option<String>,
    /// Search for "blocked by" issues in any repository.
    pub blocked_query: String,
    pub blocked_results: Option<Result<Vec<V>>>,
    pub blocked_generation: usize,
    /// Which picker is open: 1 assignee, 2 project, 3 status, 4 sprint, 5 blockers, 6 reviewers, 7 labels, 8 milestone.
    pub menu: u8,
}

#[derive(Default)]
pub(super) struct Meta {
    planning: Option<Result<V>>,
    people: Option<Result<Vec<V>>>,
    projects: Option<Result<Vec<editors::Project>>>,
    issues: Option<Result<Vec<V>>>,
}
fn load_planning(api: &api::Backend, repo: &str) -> Result<V> {
    let (owner, name) = repo.split_once('/').ok_or("Invalid repository.")?;
    let data = editors::gql(
        api,
        r#"
        query($owner: String!, $name: String!) {
            repository(owner: $owner, name: $name) {
                labels(first: 100) { nodes { name color } }
                milestones(first: 100, states: [OPEN]) { nodes { number title } }
            }
        }
    "#,
        json!({"owner":owner, "name":name}),
    )?;
    data.get("repository")
        .filter(|item| item.is_object())
        .cloned()
        .ok_or("Repository unavailable.")
}

fn issue_payload(form: &Compose, assignee: String) -> V {
    let mut body = json!({"title": form.title.trim(), "body": form.body, "assignees": [assignee]});
    if !form.labels.is_empty() {
        body["labels"] = json!(form.labels);
    }
    if let Some(number) = form.milestone {
        body["milestone"] = json!(number);
    }
    body
}

// Creating an issue can succeed even if GitHub ignores optional fields.
fn issue_metadata_applied(created: &V, labels: &[String], milestone: Option<u64>) -> bool {
    milestone.is_none_or(|number| created["milestone"]["number"].as_u64() == Some(number))
        && labels.iter().all(|requested| {
            nodes(&created["labels"])
                .iter()
                .any(|label| text(label, "name").eq_ignore_ascii_case(requested))
        })
}

#[test]
fn detects_missing_optional_fields_on_creation() {
    let labels = vec!["UI".into()];
    let created = json!({"labels":[{"name":"ui"}],"milestone":{"number":4}});
    assert!(issue_metadata_applied(&created, &labels, Some(4)));
    assert!(!issue_metadata_applied(&created, &labels, Some(5)));
    assert!(!issue_metadata_applied(&V::Null, &labels, None));
    assert!(issue_metadata_applied(&V::Null, &[], None));
}

#[test]
fn issue_metadata_is_opt_in() {
    let mut form = Compose::default();
    let plain = issue_payload(&form, "me".into());
    assert!(plain.get("labels").is_none());
    assert!(plain.get("milestone").is_none());
    form.labels = vec!["bug".into(), "ui".into()];
    form.milestone = Some(42);
    let rich = issue_payload(&form, "me".into());
    assert_eq!(rich["labels"], json!(["bug", "ui"]));
    assert_eq!(rich["milestone"], 42);
}

fn loaded_options<T>(value: &Option<Result<Vec<T>>>) -> &[T] {
    value
        .as_ref()
        .and_then(|r| r.as_deref().ok())
        .unwrap_or_default()
}
fn placeholder<T>(value: &Option<Result<Vec<T>>>, empty: &'static str) -> &'static str {
    match value {
        None => "Loading …",
        Some(Err(_)) => "Loading failed",
        Some(Ok(_)) => empty,
    }
}

type Pick = std::rc::Rc<dyn Fn(&mut Board) + 'static>;

pub(super) fn context(files: &V) -> String {
    let mut remaining = 24000;
    let mut chunks = vec![];
    for file in nodes(files) {
        if remaining < 300 {
            break;
        }
        let path = text(file, "filename");
        let name = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
        let patch = text(file, "patch");
        if patch.is_empty()
            || patch.contains("PRIVATE KEY")
            || [
                ".env",
                "credentials",
                "secret",
                "id_rsa",
                "id_ed25519",
                ".npmrc",
                ".pypirc",
                ".netrc",
            ]
            .iter()
            .any(|key| name.starts_with(key))
            || [
                ".pem",
                ".key",
                ".pfx",
                ".p12",
                ".jks",
                ".min.js",
                ".map",
                "package-lock.json",
                "pnpm-lock.yaml",
                "yarn.lock",
                "cargo.lock",
            ]
            .iter()
            .any(|suffix| name.ends_with(suffix))
        {
            continue;
        }
        let lines = patch
            .lines()
            .map(|line| {
                let lower = line.to_ascii_lowercase();
                if [
                    "password",
                    "passwd",
                    "secret",
                    "api_key",
                    "api-key",
                    "apikey",
                    "access_token",
                    "access-token",
                    "accesstoken",
                    "authorization",
                    "github_pat_",
                    "ghp_",
                    "gho_",
                    "ghr_",
                    "ghu_",
                    "ghs_",
                    "sk-",
                ]
                .iter()
                .any(|key| lower.contains(key))
                {
                    "[hidden]"
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let part = format!("--- {path}\n{lines}")
            .chars()
            .take(remaining.min(6000))
            .collect::<String>();
        remaining = remaining.saturating_sub(part.chars().count() + 2);
        chunks.push(part)
    }
    chunks.join("\n\n")
}

impl Board {
    pub(super) fn start_pr(&mut self, issue: &V, cx: &mut Context<Self>) {
        let repo = repo(issue).to_owned();
        self.form = Compose {
            repo: repo.clone(),
            issue: Some(number(issue)),
            issue_title: text(issue, "title").into(),
            title: text(issue, "title").into(),
            base: text(&issue["repository"]["defaultBranchRef"], "name").into(),
            prefer_project: Some(text(&issue["projectItems"]["nodes"][0]["project"], "id"))
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
            ..Default::default()
        };
        self.autofocus = None;
        self.load_issue_meta(cx);
        self.load_panel(
            "pr",
            format!("/repos/{repo}/branches?per_page=100"),
            None,
            cx,
        );
        cx.notify()
    }
    pub(super) fn compose_key(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) {
        if self.form.busy || (self.form.issue.is_some() && self.form.head.is_empty()) {
            return;
        }
        if k.key == "tab" {
            self.form.field = (self.form.field + 1) % 2;
            cx.notify();
            return;
        }
        let input = if self.form.field == 0 {
            &mut self.form.title
        } else {
            &mut self.form.body
        };
        match k.key.as_str() {
            "backspace" => {
                input.pop();
            }
            "space" => input.push(' '),
            "enter" if self.form.field == 1 => input.push('\n'),
            "enter" => self.form.field = 1,
            "v" if k.modifiers.control => {
                if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                    if self.form.field == 0 {
                        input.push_str(&t.replace(['\r', '\n'], " "))
                    } else {
                        input.push_str(&t)
                    }
                }
            }
            _ => {
                if let Some(c) = &k.key_char {
                    input.push_str(c)
                } else if k.key.len() == 1 {
                    input.push_str(&k.key)
                }
            }
        }
        cx.notify()
    }
    fn generate(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let pr = self.form.issue.is_some();
        if !pr && self.form.title.trim().is_empty() && self.form.body.trim().is_empty() {
            self.panel_error = Some("Enter a title or a few notes first.");
            cx.notify();
            return;
        }
        if self.form.busy || (pr && (self.form.head.is_empty() || self.form.base.is_empty())) {
            return;
        }
        self.form.generating = true;
        self.form.busy = true;
        self.panel_error = None;
        let title = self.form.title.clone();
        let path = format!(
            "/repos/{}/compare/{}...{}",
            self.form.repo, self.form.base, self.form.head
        );
        let notes = self.form.body.clone();
        let task = cx.background_spawn(async move {
            if !pr {
                return ai::suggest(ai::Task::Issue, format!("Title: {title}\nNotes: {notes}"));
            }
            let diff = context(&api.json(&path, None)?["files"]);
            if diff.is_empty() {
                return Err("No suitable changes.");
            }
            ai::suggest(ai::Task::Pull, format!("Title: {title}\n\n{diff}"))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.form.generating = false;
                b.form.busy = false;
                match result {
                    Ok(v) => {
                        b.form.body = v;
                        b.form.field = 1
                    }
                    Err(e) => b.panel_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let f = &self.form;
        if f.busy || f.repo.is_empty() || f.title.trim().is_empty() {
            return;
        }
        let (endpoint, payload) = if let Some(n) = f.issue {
            if f.head.is_empty() || f.base.is_empty() {
                return;
            }
            let body = pull_body(&f.body, n);
            (
                "pulls",
                json!({"title":f.title.trim(),"body":body,"head":f.head,"base":f.base,"draft":f.draft}),
            )
        } else {
            let assignee = if f.assignee.is_empty() {
                text(&self.data.viewer, "login").to_owned()
            } else {
                f.assignee.clone()
            };
            ("issues", issue_payload(f, assignee))
        };
        // Project, status, sprint and blockers are set once the issue exists.
        let is_pr = f.issue.is_some();
        let reviewers = f.reviewers.clone();
        let labels = f.labels.clone();
        let milestone = f.milestone;
        let me = text(&self.data.viewer, "login").to_owned();
        let repo_name = f.repo.clone();
        let head = f.head.clone();
        let linked_issue = f.issue.unwrap_or_default();
        let project = f
            .project
            .and_then(|i| loaded_options(&f.meta.projects).get(i))
            .cloned();
        let status = project
            .as_ref()
            .and_then(|p| p.statuses.get(f.status?))
            .map(|s| s.0.clone());
        let sprint = project
            .as_ref()
            .and_then(|p| p.sprints.get(f.sprint?))
            .map(|s| s.0.clone());
        let blocked: Vec<String> = if f.issue.is_none() {
            f.blocked.iter().map(|b| text(b, "id").to_owned()).collect()
        } else {
            vec![]
        };
        let path = format!("/repos/{}/{endpoint}", f.repo);
        // The recent-push banner can publish an issue build without going through Tree::create_pr.
        let comparison = (is_pr && self.chat.pushed_issue(&f.repo, &f.head).is_some()).then(|| {
            format!(
                "/repos/{}/compare/{}...{}?per_page=1",
                f.repo, f.base, f.head
            )
        });
        self.form.busy = true;
        self.form.created_issue = None;
        self.form.menu = 0;
        self.options_open = false;
        self.panel_error = None;
        let body = text(&payload, "body").to_owned();
        let create_api = api.clone();
        let task = cx.background_spawn(async move {
            if let Some(compare) = comparison
                && create_api.json(&compare, None)?["behind_by"].as_u64() != Some(0)
            {
                return Err("Update the issue branch with the latest target branch, rerun checks and push before opening the pull request.");
            }
            create_api.json(&path, Some(payload))
        });
        cx.spawn(async move |this, cx| {
            let created = match task.await {
                Ok(created) => created,
                Err(e) => {
                    let _ = this.update(cx, |b, cx| {
                        b.form.busy = false;
                        b.panel_error = Some(e);
                        cx.notify();
                    });
                    return;
                }
            };
            let created_number = created["number"].as_u64();
            if !is_pr {
                let _ = this.update(cx, |b, cx| {
                    if b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                        b.pending_pulls.insert_issue(Arc::make_mut(&mut b.data), &created, &repo_name);
                        let group = if nodes(&created["assignees"]).iter().any(|a| text(a, "login").eq_ignore_ascii_case(&me)) {
                            repo_name.as_str()
                        } else {
                            OTHER_ISSUES
                        };
                        b.collapsed.remove(group);
                        if matches!(b.filter, 2 | 3) {
                            b.filter = 0;
                        }
                        b.lookups.issues.invalidate(&repo_name);
                        cx.notify();
                    }
                });
            } else {
                let _ = this.update(cx, |b, cx| {
                    b.pending_pulls.insert(
                        Arc::make_mut(&mut b.data),
                        &created,
                        &repo_name,
                        &body,
                        &reviewers,
                    );
                    if b.chat.record_pull(
                        &repo_name,
                        &head,
                        linked_issue,
                        text(&created, "html_url"),
                    ) {
                        b.save_chat();
                    }
                    b.push_generation += 1;
                    b.pushes.retain(|p| p.repo != repo_name || p.branch != head);
                    b.panel.clear();
                    b.form = Default::default();
                    cx.notify();
                });
            }
            let warning = cx
                .background_spawn(async move {
                    let node = text(&created, "node_id").to_owned();
                    let mut warning = (!is_pr && !issue_metadata_applied(&created, &labels, milestone))
                        .then_some("Issue created, but GitHub did not apply all selected labels or the milestone.");
                    if is_pr && let Some(n) = created["number"].as_u64() {
                        // PR creation does not accept issue metadata. Add labels without
                        // replacing labels that repository automation might already have set.
                        if !labels.is_empty() && api.json(
                            &format!("/repos/{repo_name}/issues/{n}/labels"),
                            Some(json!({"labels":labels})),
                        ).is_err() {
                            warning = Some("Pull request created, but labels are missing.");
                        }
                        if let Some(milestone) = milestone
                            && api.set_pull_milestone(&repo_name, n, milestone).is_err() {
                            warning = Some("Pull request created, but the milestone is missing.");
                        }
                        if !assign_created_pr(&repo_name, &created, &me, |path, body| {
                            api.json(path, Some(body))
                        }) {
                            warning = Some("Pull request created, but assigning it failed.")
                        }
                        if !reviewers.is_empty()
                            && api
                                .json(
                                    &format!("/repos/{repo_name}/pulls/{n}/requested_reviewers"),
                                    Some(json!({ "reviewers": reviewers })),
                                )
                                .is_err()
                        {
                            warning = Some("Pull request created, but reviewers are missing.")
                        }
                    }
                    let mut placed_in = None;
                    if let Some(p) = &project {
                        match editors::place(&api, p, &node, status.as_deref(), sprint.as_deref()) {
                            Ok(()) => placed_in = Some(p.id.as_str()),
                            Err(_) => warning = Some("Created, but project, status or sprint is missing."),
                        }
                    }
                    if linked_issue > 0
                        && editors::workflow::created(&api, &repo_name, linked_issue, &node, placed_in).is_err()
                    {
                        warning = Some("Pull request created, but Gitboard could not set In Review. Check the issue project, status options and permissions.");
                    }
                    for blocking in &blocked {
                        if editors::set_blocked(&api, &node, blocking, true).is_err() {
                            warning = Some("Issue created, but “Blocked by” could not be set.")
                        }
                    }
                    warning
                })
                .await;
            let _ = this.update(cx, |b, cx| {
                if !is_pr {
                    if b.create_more && b.panel == "issue" {
                        // Next issue: same repo, board and assignee, empty text.
                        b.form.busy = false;
                        b.form.created_issue = created_number;
                        b.panel_error = warning;
                        b.form.labels.clear();
                        b.form.milestone = None;
                        b.form.title.clear();
                        b.form.body.clear();
                        b.form.blocked.clear();
                        b.form.blocked_query.clear();
                        b.form.blocked_results = None;
                        b.autofocus = Some(Field::Title);
                    } else {
                        b.panel.clear();
                        b.form = Default::default();
                    }
                }
                if warning.is_none() && (is_pr || b.panel != "issue") {
                    b.pulse.confirm(if is_pr { "Pull request created" } else { "Issue created" });
                }
                b.refresh(cx);
                if warning.is_some() && (is_pr || b.panel != "issue") {
                    b.error = warning;
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    /// "Blocked by" search over every account the viewer works in, a moment after typing stops.
    pub(super) fn search_blockers(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        self.form.blocked_generation += 1;
        let generation = self.form.blocked_generation;
        let query = self.form.blocked_query.clone();
        let repo = self.form.repo.clone();
        if query.trim().is_empty() {
            self.form.blocked_results = None;
            return;
        }
        self.form.blocked_results = None;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            executor.timer(std::time::Duration::from_millis(250)).await;
            let current = this
                .update(cx, |b, _| b.form.blocked_generation == generation)
                .unwrap_or(false);
            if !current {
                return;
            }
            let result = executor
                .spawn(async move { editors::search_issues(&api, &repo, &query) })
                .await;
            let _ = this.update(cx, |b, cx| {
                if b.form.blocked_generation == generation {
                    b.form.blocked_results = Some(result);
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn load_options<T: Clone + Send + 'static>(
        &mut self,
        cache: impl FnOnce(&mut lookups::Lookups) -> &mut lookups::Cache<T>,
        fetch: impl FnOnce(&api::Backend, &str) -> Result<T> + Send + 'static,
        apply: impl FnOnce(&mut Board, Result<T>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        let repo = self.form.repo.clone();
        let cache = cache(&mut self.lookups);
        if let Some(value) = cache.get(&repo) {
            apply(self, Ok(value), cx);
            return;
        }
        let generation = self.meta_generation;
        let load = cache.loader(&repo.clone(), move || fetch(&api, &repo));
        let task = cx.background_spawn(async move { load() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if generation == b.meta_generation && !b.form.repo.is_empty() {
                    apply(b, result, cx);
                    cx.notify()
                }
            });
        })
        .detach();
    }
    pub(super) fn load_issue_meta(&mut self, cx: &mut Context<Self>) {
        self.meta_generation += 1;
        self.form.meta = Default::default();
        self.form.labels.clear();
        self.form.milestone = None;
        self.form.created_issue = None;
        if let Some(api) = self.api.clone() {
            let repo = self.form.repo.clone();
            let generation = self.meta_generation;
            let task = cx.background_spawn(async move { load_planning(&api, &repo) });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |b, cx| {
                    if generation == b.meta_generation && !b.form.repo.is_empty() {
                        b.form.meta.planning = Some(result);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        self.form.project = None;
        self.form.status = None;
        self.form.sprint = None;
        self.form.blocked.clear();
        self.form.blocked_generation += 1;
        self.form.blocked_query.clear();
        self.form.blocked_results = None;
        self.form.reviewers.clear();
        self.form.menu = 0;
        self.form.assignee = text(&self.data.viewer, "login").to_owned();
        self.load_options(
            |c| &mut c.people,
            editors::repository_people,
            |b, result, cx| {
                b.form.meta.people = Some(result);
                b.load_user_avatars(loaded_options(&b.form.meta.people).iter(), cx);
            },
            cx,
        );
        self.load_options(
            |c| &mut c.projects,
            editors::projects,
            |b, result, _| {
                if let Ok(projects) = &result {
                    for p in projects {
                        if b.lookups.fields.get(&p.id).is_none() {
                            b.lookups.fields.put(p.id.clone(), p.clone());
                        }
                    }
                    if let Some(id) = &b.form.prefer_project {
                        b.form.project = projects.iter().position(|p| &p.id == id);
                        if b.form.issue.is_some_and(|n| n > 0) {
                            b.form.status = b
                                .form
                                .project
                                .and_then(|i| editors::workflow::review_index(&projects[i]));
                        }
                    }
                }
                b.form.meta.projects = Some(result);
            },
            cx,
        );
        if self.form.issue.is_none() {
            self.load_options(
                |c| &mut c.issues,
                |api, repo| editors::search_issues(api, repo, ""),
                |b, result, _| b.form.meta.issues = Some(result),
                cx,
            );
        }
    }
    pub(super) fn load_user_avatars<'a>(
        &self,
        users: impl Iterator<Item = &'a V>,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        let urls: Vec<_> = users
            .map(avatar_url)
            .filter(|url| !url.is_empty() && !self.avatars.contains_key(*url))
            .map(str::to_owned)
            .collect();
        if urls.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for chunk in urls.chunks(8) {
                let batch = chunk.to_vec();
                let owner = api.clone();
                let images = cx
                    .background_spawn(async move {
                        load_avatars(&owner, batch.iter().map(String::as_str))
                    })
                    .await;
                if !this
                    .update(cx, |b, cx| {
                        if !b
                            .api
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &api))
                        {
                            return false;
                        }
                        b.avatars.extend(images);
                        cx.notify();
                        matches!(b.panel.as_str(), "issue" | "pr")
                            || b.edits
                                .open
                                .as_ref()
                                .is_some_and(|e| e.kind == editors::Kind::AddReviewer)
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }
    /// One labelled select of the new-issue dialog; its list floats over the dialog.
    #[allow(clippy::too_many_arguments)]
    fn picker(
        &self,
        caption: &'static str,
        menu: u8,
        value: Option<String>,
        placeholder: &'static str,
        disabled: bool,
        options: Vec<(String, bool, Option<u32>, Pick)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let disabled = disabled || self.form.busy;
        let open = self.form.menu == menu && !disabled;
        let avatar = |title: &str| {
            if !matches!(menu, 1 | 6) {
                return None;
            }
            let login = title.strip_prefix('@')?;
            let user = loaded_options(&self.form.meta.people)
                .iter()
                .find(|u| text(u, "login") == login)
                .or_else(|| {
                    (text(&self.data.viewer, "login") == login).then_some(&self.data.viewer)
                })?;
            Some(self.avatar(user))
        };
        let selector = select_box(("picker", menu as usize), open, disabled)
            .when_some(value.as_deref().and_then(avatar), |el, a| el.child(a))
            .child(match &value {
                Some(v) => label(v.clone(), FG, 13.).truncate().flex_1().min_w_0(),
                None if placeholder == "Loading …" => div()
                    .flex_1()
                    .min_w_0()
                    .child(motion::loading(bone(70., 9.).max_w_full())),
                None => label(placeholder, DIM, 13.).truncate().min_w_0(),
            })
            .child(motion::dropdown(open))
            .when(!disabled, |el| {
                el.on_click(cx.listener(move |b, _, _, cx| {
                    let key = format!("menu{menu}");
                    if b.form.menu == menu {
                        b.form.menu = 0
                    } else if !b.just_closed(&key) {
                        b.form.menu = menu;
                        if menu == 5 {
                            b.autofocus = Some(Field::IssueBlocker)
                        }
                    }
                    b.options_open = false;
                    cx.notify()
                }))
            });
        let mut field = col()
            .flex_1()
            .min_w_0()
            .gap(px(ICON_GAP))
            .child(label(caption, MUTED, 13.))
            .child(selector);
        if open {
            let mut list = col();
            if options.is_empty() {
                list = list.child(label("Nothing to choose from.", MUTED, 12.).p(px(8.)));
            }
            for (i, (title, chosen, color, pick)) in options.into_iter().enumerate() {
                let keyed = pick.clone();
                let lit = self.nav_pick(std::rc::Rc::new(move |b: &mut Board, cx| {
                    keyed(b);
                    cx.notify()
                }));
                list = list.child(
                    select_option(("pick", i), chosen)
                        .when(lit, |el| el.bg(rgb(ACTIVE)))
                        .when_some(avatar(&title), |el, a| el.child(a))
                        .when_some(color, |el, c| el.child(dot(c).size(px(7.))))
                        .child(label(title, FG, 13.).truncate().flex_1().min_w_0())
                        .when(chosen, |el| el.child(motion::tick(FG)))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            pick(b);
                            cx.notify()
                        })),
                )
            }
            let search = (menu == 5).then(|| self.input(Field::IssueBlocker));
            let menu_list = select_list(("picker-list", menu as usize), 300.)
                .when_some(search, |el, input| {
                    el.child(div().p(px(4.)).text_size(px(13.)).child(input))
                })
                .child(
                    div()
                        .id(("picker-scroll", menu as usize))
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .child(list),
                )
                .on_mouse_down_out(cx.listener(move |b, _, _, cx| {
                    if b.form.menu == menu {
                        b.form.menu = 0;
                        b.note_closed(format!("menu{menu}"));
                        cx.notify()
                    }
                }));
            field = field.child(floating(menu_list))
        }
        field
    }
    fn issue_fields(&self, pr: bool, cx: &mut Context<Self>) -> Div {
        let f = &self.form;
        let meta = &f.meta;
        let project = f
            .project
            .and_then(|i| loaded_options(&meta.projects).get(i));
        let people_disabled = !matches!(meta.people, Some(Ok(_)));
        let issues_disabled = !matches!(meta.issues, Some(Ok(_)));
        let mut assignees: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        for user in loaded_options(&meta.people) {
            let login = text(user, "login").to_owned();
            let chosen = login == f.assignee;
            let value = login.clone();
            assignees.push((
                format!("@{login}"),
                chosen,
                None,
                std::rc::Rc::new(move |b: &mut Board| {
                    b.form.assignee = value.clone();
                    b.form.menu = 0
                }),
            ))
        }
        let mut projects: Vec<(String, bool, Option<u32>, Pick)> = vec![(
            "No project".into(),
            f.project.is_none(),
            None,
            std::rc::Rc::new(|b: &mut Board| {
                b.form.project = None;
                b.form.status = None;
                b.form.sprint = None;
                b.form.menu = 0
            }),
        )];
        for (i, p) in loaded_options(&meta.projects).iter().enumerate() {
            projects.push((
                p.title.clone(),
                f.project == Some(i),
                None,
                std::rc::Rc::new(move |b: &mut Board| {
                    if b.form.project != Some(i) {
                        b.form.project = Some(i);
                        b.form.status = if b.form.issue.is_some_and(|n| n > 0) {
                            loaded_options(&b.form.meta.projects)
                                .get(i)
                                .and_then(editors::workflow::review_index)
                        } else {
                            Some(0)
                        };
                        b.form.sprint = None;
                    }
                    b.form.menu = 0
                }),
            ))
        }
        let mut statuses: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        let mut sprints: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        if let Some(p) = project {
            statuses.push((
                "No status".into(),
                f.status.is_none(),
                None,
                std::rc::Rc::new(|b: &mut Board| {
                    b.form.status = None;
                    b.form.menu = 0
                }),
            ));
            for (i, (_, name, color)) in p.statuses.iter().enumerate() {
                statuses.push((
                    name.clone(),
                    f.status == Some(i),
                    Some(editors::status_color(color)),
                    std::rc::Rc::new(move |b: &mut Board| {
                        b.form.status = Some(i);
                        b.form.menu = 0
                    }),
                ))
            }
            sprints.push((
                "No sprint".into(),
                f.sprint.is_none(),
                None,
                std::rc::Rc::new(|b: &mut Board| {
                    b.form.sprint = None;
                    b.form.menu = 0
                }),
            ));
            for (i, (_, title, current)) in p.sprints.iter().enumerate() {
                sprints.push((
                    if *current {
                        format!("{title} (current)")
                    } else {
                        title.clone()
                    },
                    f.sprint == Some(i),
                    None,
                    std::rc::Rc::new(move |b: &mut Board| {
                        b.form.sprint = Some(i);
                        b.form.menu = 0
                    }),
                ))
            }
        }
        let mut blockers: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        let found: Vec<V> = if f.blocked_query.trim().is_empty() {
            loaded_options(&meta.issues).to_vec()
        } else {
            match &f.blocked_results {
                Some(Ok(list)) => list.clone(),
                _ => vec![],
            }
        };
        let mut candidates = f.blocked.clone();
        for issue in found {
            if !candidates.iter().any(|c| c["id"] == issue["id"]) {
                candidates.push(issue)
            }
        }
        for issue in candidates {
            let chosen = f.blocked.iter().any(|b| b["id"] == issue["id"]);
            let title = editors::issue_label(&issue, &f.repo);
            blockers.push((
                title,
                chosen,
                None,
                // Several blockers: the list stays open.
                std::rc::Rc::new(move |b: &mut Board| {
                    let list = &mut b.form.blocked;
                    if let Some(at) = list.iter().position(|x| x["id"] == issue["id"]) {
                        list.remove(at);
                    } else {
                        list.push(issue.clone())
                    }
                }),
            ))
        }
        let status_value = project
            .zip(f.status)
            .and_then(|(p, i)| p.statuses.get(i))
            .map(|s| s.1.clone());
        let sprint_value = project
            .zip(f.sprint)
            .and_then(|(p, i)| p.sprints.get(i))
            .map(|s| s.1.clone());
        let me = text(&self.data.viewer, "login");
        let mut reviewers: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        for user in loaded_options(&meta.people) {
            let login = text(user, "login").to_owned();
            if login == me {
                continue;
            }
            let chosen = f.reviewers.contains(&login);
            reviewers.push((
                format!("@{login}"),
                chosen,
                None,
                // Several reviewers: the list stays open.
                std::rc::Rc::new(move |b: &mut Board| {
                    let list = &mut b.form.reviewers;
                    if let Some(at) = list.iter().position(|x| *x == login) {
                        list.remove(at);
                    } else {
                        list.push(login.clone())
                    }
                }),
            ))
        }
        let reviewer_value = match f.reviewers.len() {
            0 => None,
            1 => Some(format!("@{}", f.reviewers[0])),
            n => Some(format!("{n} reviewers")),
        };
        let blocked_value = match f.blocked.len() {
            0 => None,
            1 => Some(editors::issue_label(&f.blocked[0], &f.repo)),
            n => Some(format!("{n} Issues")),
        };
        let planning = meta
            .planning
            .as_ref()
            .and_then(|result| result.as_ref().ok());
        let mut labels: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        let mut milestones: Vec<(String, bool, Option<u32>, Pick)> = vec![(
            "No milestone".into(),
            f.milestone.is_none(),
            None,
            std::rc::Rc::new(|b| {
                b.form.milestone = None;
                b.form.menu = 0;
            }),
        )];
        let mut milestone = None;
        if let Some(values) = planning {
            for l in nodes(&values["labels"]["nodes"]) {
                let name = text(l, "name").to_owned();
                let color = u32::from_str_radix(text(l, "color"), 16).ok();
                labels.push((
                    name.clone(),
                    f.labels.contains(&name),
                    color,
                    std::rc::Rc::new(move |b| {
                        if let Some(at) = b.form.labels.iter().position(|v| v == &name) {
                            b.form.labels.remove(at);
                        } else {
                            b.form.labels.push(name.clone());
                        }
                    }),
                ));
            }
            labels.sort_by_cached_key(|(name, ..)| name.to_lowercase());
            for m in nodes(&values["milestones"]["nodes"]) {
                let Some(number) = m["number"].as_u64() else {
                    continue;
                };
                let title = text(m, "title").to_owned();
                let chosen = Some(number) == f.milestone;
                if chosen {
                    milestone = Some(title.clone());
                }
                milestones.push((
                    title,
                    chosen,
                    None,
                    std::rc::Rc::new(move |b| {
                        b.form.milestone = Some(number);
                        b.form.menu = 0;
                    }),
                ));
            }
        }
        let state = |empty| match &meta.planning {
            None => "Loading …",
            Some(Err(_)) => "Unavailable",
            Some(Ok(_)) => empty,
        };
        let label_names = (!f.labels.is_empty()).then(|| f.labels.join(", "));
        col()
            .flex_none()
            .gap(px(10.))
            .child(
                row()
                    .gap(px(GROUP_GAP))
                    .items_start()
                    .child(self.picker(
                        "Labels",
                        7,
                        label_names,
                        state(if labels.is_empty() {
                            "No labels"
                        } else {
                            "None"
                        }),
                        labels.is_empty(),
                        labels,
                        cx,
                    ))
                    .child(self.picker(
                        "Milestone",
                        8,
                        milestone,
                        state(if milestones.len() == 1 {
                            "No open milestones"
                        } else {
                            "None"
                        }),
                        milestones.len() == 1,
                        milestones,
                        cx,
                    )),
            )
            .child(
                row()
                    .gap(px(GROUP_GAP))
                    .items_start()
                    .child(self.picker(
                        "Project",
                        2,
                        project.map(|p| p.title.clone()),
                        placeholder(&meta.projects, "None"),
                        !matches!(meta.projects, Some(Ok(_))),
                        projects,
                        cx,
                    ))
                    .child(self.picker(
                        "Status",
                        3,
                        status_value,
                        "No status",
                        project.is_none_or(|p| p.statuses.is_empty()),
                        statuses,
                        cx,
                    ))
                    .child(self.picker(
                        "Sprint",
                        4,
                        sprint_value,
                        if project.is_some_and(|p| p.sprint_field.is_none()) {
                            "No sprint field"
                        } else {
                            "No sprint"
                        },
                        project.is_none_or(|p| p.sprints.is_empty()),
                        sprints,
                        cx,
                    )),
            )
            .when(pr, |el| {
                el.child(row().gap(px(GROUP_GAP)).items_start().child(self.picker(
                    "Reviewer",
                    6,
                    reviewer_value,
                    placeholder(&meta.people, "None"),
                    people_disabled,
                    reviewers,
                    cx,
                )))
            })
            .when(!pr, |el| {
                el.child(
                    row()
                        .gap(px(GROUP_GAP))
                        .items_start()
                        .child(self.picker(
                            "Assignee",
                            1,
                            (!f.assignee.is_empty()).then(|| format!("@{}", f.assignee)),
                            placeholder(&meta.people, "None"),
                            people_disabled,
                            assignees,
                            cx,
                        ))
                        .child(self.picker(
                            "Blocked by",
                            5,
                            blocked_value,
                            placeholder(&meta.issues, "Not blocked"),
                            issues_disabled,
                            blockers,
                            cx,
                        )),
                )
            })
    }
    fn compose_target(&self, cx: &mut Context<Self>) -> Div {
        let f = &self.form;
        let pr = f.issue.is_some();
        let choosing = pr && f.head.is_empty();
        let mut target = col().flex_none().gap(px(8.));
        if pr {
            target = target.child(
                row().gap(px(7.)).child(icon("repo", MUTED)).child(
                    label(f.repo.clone(), FG, 13.)
                        .font_weight(FontWeight::SEMIBOLD)
                        .min_w_0()
                        .truncate(),
                ),
            );
        }
        let branch = |name: &str, source: bool| {
            row()
                .min_w_0()
                .flex_1()
                .gap(px(7.))
                .h(px(INPUT_HEIGHT))
                .px(px(10.))
                .rounded(px(CARD_RADIUS))
                .border_1()
                .border_color(rgb(if source {
                    self.accent.base
                } else {
                    CONTROL_LINE
                }))
                .bg(rgb(if source { self.accent.dark } else { BG }))
                .child(icon(
                    "branch",
                    if source { self.accent.light } else { MUTED },
                ))
                .child(
                    label(name.to_owned(), FG, 13.)
                        .font_family("Geist Mono")
                        .min_w_0()
                        .truncate(),
                )
        };
        let mut route = row().gap(px(8.));
        if pr {
            route = route
                .child(branch(&f.base, false))
                .child(icon("arrow-left", self.accent.light));
        }
        if choosing || !pr {
            let value = if pr { &f.head } else { &f.repo };
            let loading = self.panel_data.is_null() && self.panel_error.is_none();
            let selector = select_box("selector", self.options_open, f.busy)
                .child(icon(if pr { "branch" } else { "repo" }, MUTED))
                .child(if loading && !cx.reduce_motion() {
                    div().child(motion::loading(bone(130., 10.)))
                } else if value.is_empty() {
                    label(
                        if pr {
                            "Choose branch …"
                        } else {
                            "Choose repository …"
                        },
                        DIM,
                        13.,
                    )
                } else {
                    label(value.clone(), FG, 13.).min_w_0().truncate()
                })
                .child(div().flex_1())
                .child(motion::dropdown(self.options_open))
                .on_click(cx.listener(|b, _, _, cx| {
                    if b.options_open {
                        b.options_open = false
                    } else if !b.form.busy && !b.just_closed("repo") {
                        b.options_open = true;
                        b.form.menu = 0
                    }
                    cx.notify()
                }));
            let mut field = col().flex_1().min_w_0().child(selector);
            if self.options_open {
                // A select: its list floats right under the field instead of pushing the fields down.
                let mut options = col().id("repositories").max_h(px(260.)).overflow_y_scroll();
                let mut count = 0;
                for (idx, item) in nodes(&self.panel_data).iter().enumerate() {
                    let name = text(item, if pr { "name" } else { "full_name" }).to_owned();
                    if name == f.base || item["archived"] == true {
                        continue;
                    }
                    count += 1;
                    let chosen = &name == value;
                    let label_text = name.clone();
                    let act: Act = std::rc::Rc::new(move |b: &mut Board, cx| {
                        if pr && b.form.head.is_empty() {
                            b.form.head = name.clone();
                            b.autofocus = Some(Field::Title)
                        } else if !pr && b.form.repo != name {
                            b.form.repo = name.clone();
                            b.load_issue_meta(cx)
                        }
                        b.options_open = false;
                        cx.notify()
                    });
                    let lit = self.nav_pick(act.clone());
                    options = options.child(
                        select_option(("choice", idx), chosen)
                            .when(lit, |el| el.bg(rgb(ACTIVE)))
                            .child(label(label_text, FG, 13.).truncate().flex_1().min_w_0())
                            .when(chosen, |el| el.child(motion::tick(FG)))
                            .on_click(cx.listener(move |b, _, _, cx| act(b, cx))),
                    );
                }
                if count == 0 {
                    options = options.child(if loading {
                        col()
                            .p(px(12.))
                            .gap(px(12.))
                            .child(bone(136., 10.))
                            .child(bone(98., 10.))
                    } else {
                        label(
                            if pr {
                                "No other branches available."
                            } else {
                                "No repositories available."
                            },
                            MUTED,
                            13.,
                        )
                        .p(px(10.))
                    });
                }
                field = field.child(floating(
                    select_list("repo-list", if pr { 300. } else { 460. })
                        .child(options)
                        .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                            if b.options_open {
                                b.options_open = false;
                                b.note_closed("repo".into());
                                cx.notify()
                            }
                        })),
                ))
            }
            route = route.child(field);
        } else {
            route = route.child(branch(&f.head, true));
        }
        target = target.child(route);
        if let Some(n) = f.issue.filter(|n| *n != 0) {
            target = target.child(
                row()
                    .gap(px(6.))
                    .child(icon("issue", MUTED))
                    .child(label(
                        format!("Closes #{n} on merge"),
                        self.accent.light,
                        12.,
                    ))
                    .child(
                        label(f.issue_title.clone(), MUTED, 12.)
                            .min_w_0()
                            .truncate(),
                    ),
            );
        }
        target
    }

    fn compose_editor(&self, cx: &mut Context<Self>) -> Div {
        use gpui::{Animation, AnimationExt, linear_color_stop, linear_gradient};
        let f = &self.form;
        let accent = self.accent;
        let animate = f.generating && !cx.reduce_motion();
        let sparkle = icon("spark", accent.light);
        let sparkle = if animate {
            sparkle
                .with_animation(
                    "generate-spark",
                    Animation::new(std::time::Duration::from_millis(1200))
                        .repeat_synced()
                        .with_max_fps(30.),
                    |el, t| {
                        el.with_transformation(gpui::Transformation::rotate(gpui::radians(
                            t * std::f32::consts::TAU,
                        )))
                    },
                )
                .into_any_element()
        } else {
            sparkle.into_any_element()
        };
        let generate = row()
            .id("generate")
            .relative()
            .gap(px(6.))
            .h(px(BUTTON_HEIGHT))
            .rounded(px(BUTTON_RADIUS))
            .px(px(9.))
            .overflow_hidden()
            .bg(rgb(accent.dark))
            .when(animate, |el| {
                el.child(
                    div().absolute().h_full().w(px(90.)).with_animation(
                        "generate-glint",
                        Animation::new(std::time::Duration::from_millis(1450))
                            .repeat_synced()
                            .with_max_fps(30.),
                        move |el, t| {
                            el.left(px(-90. + t * 270.)).bg(linear_gradient(
                                100.,
                                linear_color_stop(tinted(accent.light, 0), 0.),
                                linear_color_stop(tinted(accent.light, 40), 1.),
                            ))
                        },
                    ),
                )
            })
            .child(sparkle)
            .child(
                label(
                    if f.generating {
                        "Generating…"
                    } else {
                        "Generate description"
                    },
                    accent.light,
                    12.,
                )
                .font_weight(FontWeight::MEDIUM),
            )
            .when(!f.busy, |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(motion::blend(accent.dark, accent.light, 0.12)))
                    .on_click(cx.listener(|b, _, _, cx| b.generate(cx)))
            })
            .when(f.busy && !f.generating, |el| el.opacity(0.5));
        col()
            .flex_none()
            .gap(px(8.))
            .child(div().text_size(px(16.)).child(self.input(Field::Title)))
            .child(
                row()
                    .justify_between()
                    .child(label("Description", FG, 13.).font_weight(FontWeight::SEMIBOLD))
                    .child(generate),
            )
            .child(div().text_size(px(TITLE)).child(self.input(Field::Body)))
    }

    fn compose_footer(&self, title: &'static str, cx: &mut Context<Self>) -> Div {
        let f = &self.form;
        let pr = f.issue.is_some();
        let disabled =
            f.busy || f.repo.is_empty() || (pr && f.base.is_empty()) || f.title.trim().is_empty();
        let (active, changed) = if pr {
            (f.draft, f.draft_changed)
        } else {
            (self.create_more, self.create_more_changed)
        };
        let toggle = row()
            .id(if pr { "draft" } else { "create-more" })
            .gap(px(8.))
            .child(motion::toggle(
                active,
                if cx.reduce_motion() { None } else { changed },
                self.accent,
            ))
            .child(label(if pr { "As draft" } else { "Create more" }, FG, 13.))
            .when(!f.busy, |el| {
                el.cursor_pointer()
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let now = Some(std::time::Instant::now());
                        if pr {
                            b.form.draft = !b.form.draft;
                            b.form.draft_changed = now;
                        } else {
                            b.create_more = !b.create_more;
                            b.create_more_changed = now;
                        }
                        cx.notify()
                    }))
            });
        let submit_label = if f.busy && !f.generating {
            "Creating…"
        } else if pr && f.draft {
            "Create draft pull request"
        } else {
            title
        };
        let action = submit(submit_label, self.accent, disabled)
            .id("submit")
            .when(!disabled, |el| {
                el.on_click(cx.listener(|b, _, _, cx| b.submit(cx)))
            });
        dialog_footer()
            .px(px(20.))
            .py(px(14.))
            .justify_between()
            .child(toggle)
            .child(action)
    }

    pub(super) fn compose(&self, cx: &mut Context<Self>) -> Div {
        let f = &self.form;
        let pr = f.issue.is_some();
        let choosing = pr && f.head.is_empty();
        let title = if choosing {
            "Choose branch"
        } else if pr {
            "Create pull request"
        } else {
            "Create issue"
        };
        let header = row()
            .flex_none()
            .px(px(20.))
            .h(px(54.))
            .gap(px(9.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(icon(if pr { "pr" } else { "issue" }, self.accent.light))
            .child(heading(title))
            .child(div().flex_1())
            .child(
                dismiss()
                    .id("dismiss")
                    .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
            );
        let mut body = col()
            .flex_none()
            .p(px(20.))
            .gap(px(16.))
            .child(self.compose_target(cx));
        if !choosing {
            body = body.child(self.compose_editor(cx));
            if !f.repo.is_empty() {
                let meta = col()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt(px(12.))
                    .gap(px(8.))
                    .child(label("Details", FG, 13.).font_weight(FontWeight::SEMIBOLD))
                    .child(self.issue_fields(pr, cx));
                body = body.child(if cx.reduce_motion() {
                    meta.into_any_element()
                } else {
                    motion::reveal(meta).into_any_element()
                });
            }
        }
        let panel = dialog_card()
            .p_0()
            .gap_0()
            .w(px(640.))
            .max_h_full()
            .child(header)
            .child(
                col()
                    .min_h_0()
                    .id("compose-fields")
                    .overflow_y_scroll()
                    .child(body),
            )
            .when_some(self.panel_error, |el, e| {
                el.child(
                    div()
                        .flex_none()
                        .px(px(20.))
                        .pb(px(10.))
                        .child(error_notice(e)),
                )
            })
            .when_some(
                f.created_issue.filter(|_| {
                    self.panel_error.is_none() && f.title.is_empty() && f.body.is_empty()
                }),
                |el, n| {
                    el.child(
                        div()
                            .flex_none()
                            .px(px(20.))
                            .pb(px(10.))
                            .child(success_notice(format!("Created issue #{n}"))),
                    )
                },
            )
            .when(!choosing, |el| el.child(self.compose_footer(title, cx)));
        centered_dialog(panel, cx)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_files_and_lines() {
        let input = json!([{"filename":"dir/.env.local","patch":"private"},{"filename":"a.rs","patch":"+password = abc\n+ok"}]);
        assert_eq!(context(&input), "--- a.rs\n[hidden]\n+ok");
    }
}
