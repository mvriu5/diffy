mod diff;
pub(super) use diff::{context, diff_excerpt};
mod view;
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
        self.load_panel("pr", format!("/repos/{repo}/branches"), None, cx);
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
                        b.save_chat_now();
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
                        warning = Some("Pull request created, but Diffy could not set In Review. Check the issue project, status options and permissions.");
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
        self.load_options(
            |c| &mut c.planning,
            load_planning,
            |b, result, _| b.form.meta.planning = Some(result),
            cx,
        );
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
                if !avatar_batch(&this, cx, &api, chunk).await
                    || !this
                        .update(cx, |b, _| {
                            matches!(b.panel.as_str(), "issue" | "pr")
                                || b.edits.open.as_ref().is_some_and(|e| {
                                    matches!(
                                        e.kind,
                                        editors::Kind::AddReviewer | editors::Kind::Assignees
                                    )
                                })
                        })
                        .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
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
