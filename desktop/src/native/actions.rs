//! Progressive Actions feed. Bound concurrency and retain previous results on partial failures.
use super::*;
use std::time::Instant;

const PAGE: usize = 20;
#[derive(Default)]
pub(super) struct Feed {
    reload: bool,
    pub loading: bool,
    pub menu: bool,
    pub error: Option<&'static str>,
    failed: Vec<String>,
    pages: usize,
    requested: usize,
    more: bool,
    last: Option<Instant>,
    checked: Option<Instant>,
    repos: HashSet<String>,
    read_only: HashSet<String>,
}
impl Feed {
    pub fn read_only(&self, repo: &str) -> bool {
        self.read_only.contains(repo)
    }
    pub fn writable(&self) -> Vec<String> {
        let mut names: Vec<_> = self.repos.difference(&self.read_only).cloned().collect();
        names.sort_by_cached_key(|n| n.to_lowercase());
        names
    }
    pub fn show_loading(&self) -> bool {
        self.checked
            .is_some_and(|t| t.elapsed() >= sync::LOADING_DELAY)
    }
    pub fn complete(&self) -> bool {
        !self.loading && self.error.is_none() && self.failed.is_empty()
    }
    pub fn due(&self) -> bool {
        self.last.is_none_or(|t| {
            t.elapsed().as_secs()
                >= if self.complete() {
                    60 * self.pages.max(1) as u64
                } else {
                    180 * self.pages.max(1) as u64
                }
        })
    }
}
enum Update {
    Catalog(HashSet<String>, HashSet<String>, usize, bool),
    Runs(String, Result<Vec<V>>),
    Error(&'static str),
}
type Catalog = (Vec<String>, HashSet<String>, bool);
fn catalog(api: &api::Backend, pages: usize) -> Result<Catalog> {
    let mut repos = Vec::new();
    let mut read_only = HashSet::new();
    let mut seen = HashSet::new();
    let mut more = false;
    for page in 1..=pages {
        let path = format!(
            "/user/repos?sort=pushed&per_page={PAGE}&page={page}&affiliation=owner,collaborator,organization_member"
        );
        let data = api.json(&path, None)?;
        let rows = data.as_array().ok_or("Missing repository list.")?;
        more = rows.len() == PAGE;
        for r in rows {
            let name = text(r, "full_name");
            if r["archived"] != true && !name.is_empty() && seen.insert(name.to_owned()) {
                repos.push(name.to_owned());
                if r["permissions"]["push"] == false {
                    read_only.insert(name.to_owned());
                }
            }
        }
        if !more {
            break;
        }
    }
    Ok((repos, read_only, more))
}
type Heads = HashMap<String, HashSet<String>>;

fn heads(data: &Overview) -> Heads {
    let mut heads = Heads::new();
    for item in data.assigned.iter().chain(&data.reviews).filter(|v| pr(v)) {
        let sha = text(item, "headRefOid");
        if !sha.is_empty() && !repo(item).is_empty() {
            heads
                .entry(repo(item).to_owned())
                .or_default()
                .insert(sha.to_owned());
        }
    }
    heads
}

fn repository_runs(
    api: &api::Backend,
    name: &str,
    login: &str,
    heads: Option<&HashSet<String>>,
) -> Result<Vec<V>> {
    let path = format!("/repos/{name}/actions/runs");
    let list = |query: &str| {
        api.json(&format!("{path}?{query}"), None)?["workflow_runs"]
            .as_array()
            .cloned()
            .ok_or("Missing workflow runs.")
    };
    let mut runs = list(&format!("actor={login}&per_page=10"))?;
    // Fork runs and deployments can be triggered by someone other than the viewer.
    for sha in heads.into_iter().flatten() {
        for run in list(&format!("head_sha={sha}&per_page=100"))? {
            if workflows::candidate(&run) && !runs.iter().any(|r| r["id"] == run["id"]) {
                runs.push(run);
            }
        }
    }
    for run in &mut runs {
        if run["status"] == "waiting"
            && let Some(id) = run["id"].as_u64()
        {
            run["pending_deployments"] = api
                .json(&format!("{path}/{id}/pending_deployments"), None)
                .unwrap_or(V::Null);
        }
    }
    Ok(runs)
}

fn fetch(
    api: &api::Backend,
    login: &str,
    pages: usize,
    subset: Option<Vec<String>>,
    known: HashSet<String>,
    heads: Heads,
    tx: async_channel::Sender<Update>,
) {
    let repos = if let Some(names) = subset {
        names
    } else {
        let (names, read_only, more) = match catalog(api, pages) {
            Ok(reply) => reply,
            Err(e) => {
                let _ = tx.send_blocking(Update::Error(e));
                return;
            }
        };
        let mut names = names;
        for name in heads.keys() {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        let all = names.iter().cloned().collect();
        let pending: Vec<_> = names.into_iter().filter(|n| !known.contains(n)).collect();
        let _ = tx.send_blocking(Update::Catalog(all, read_only, pages, more));
        pending
    };
    let queue = std::sync::Mutex::new(repos.into_iter());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let Some(name) = queue.lock().unwrap().next() else {
                        break;
                    };
                    if tx.is_closed() {
                        break;
                    }
                    let result = repository_runs(api, &name, login, heads.get(&name));
                    if tx.send_blocking(Update::Runs(name, result)).is_err() {
                        break;
                    }
                }
            });
        }
    });
}
fn replace(runs: &mut Vec<V>, name: &str, items: Vec<V>) {
    runs.retain(|r| text(&r["repository"], "full_name") != name);
    runs.extend(items);
    runs.sort_by(|a, b| text(b, "created_at").cmp(text(a, "created_at")));
}
impl Board {
    pub(super) fn check_approvals(&mut self, cx: &mut Context<Self>) {
        let repos: Vec<_> = heads(&self.data).into_keys().collect();
        if !repos.is_empty() && !self.feed.loading {
            self.fetch_runs(0, Some(repos), cx);
        }
    }
    pub(super) fn load_runs(&mut self, cx: &mut Context<Self>) {
        if self.feed.loading {
            self.feed.reload = true;
            return;
        }
        self.fetch_runs(self.feed.pages.max(1), None, cx)
    }
    pub(super) fn poll_runs(&mut self, cx: &mut Context<Self>) {
        if self.feed.due() {
            return self.load_runs(cx);
        }
        if self.feed.error.is_some()
            || self.feed.loading
            || self
                .feed
                .checked
                .is_some_and(|t| t.elapsed().as_secs() < 15)
        {
            return;
        }
        let active: HashSet<_> = self
            .runs
            .iter()
            .filter(|r| r["status"] != "completed" || workflows::needs_approval(r))
            .map(|r| text(&r["repository"], "full_name").to_owned())
            .filter(|n| !self.feed.failed.contains(n))
            .collect();
        if !active.is_empty() {
            self.fetch_runs(0, Some(active.into_iter().collect()), cx)
        }
    }
    fn fetch_runs(&mut self, pages: usize, subset: Option<Vec<String>>, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if self.feed.loading {
            return;
        }
        let login = text(&self.data.viewer, "login").to_owned();
        self.feed.menu = false;
        self.feed.loading = true;
        self.feed.checked = Some(Self::loading_started_if(cx, |b, start| {
            b.feed.loading && b.feed.checked == Some(start)
        }));
        if subset.is_none() {
            self.feed.last = Some(Instant::now());
            self.feed.error = None;
        }
        cx.notify();
        let (tx, rx) = async_channel::unbounded();
        let owner = api.clone();
        let known = if pages > self.feed.pages {
            self.feed
                .repos
                .iter()
                .filter(|n| !self.feed.failed.contains(n))
                .cloned()
                .collect()
        } else {
            HashSet::new()
        };
        if subset.is_none() {
            self.feed.requested = pages;
        }
        let heads = heads(&self.data);
        cx.background_spawn(async move { fetch(&api, &login, pages, subset, known, heads, tx) })
            .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(update) = rx.recv().await {
                if this
                    .update(cx, |b, cx| {
                        if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                            return false;
                        }
                        let feed = &mut b.feed;
                        match update {
                            Update::Error(e) => feed.error = Some(e),
                            Update::Catalog(names, read_only, pages, more) => {
                                feed.pages = pages;
                                feed.more = more;
                                feed.failed.clear();
                                b.runs.retain(|r| {
                                    names.contains(text(&r["repository"], "full_name"))
                                });
                                feed.repos = names;
                                feed.read_only = read_only;
                            }
                            Update::Runs(name, reply) => {
                                feed.failed.retain(|r| r != &name);
                                match reply {
                                    Ok(items) => {
                                        b.pulse.builds(&b.runs, &items, &b.preferences.sounds);
                                        replace(&mut b.runs, &name, items)
                                    }
                                    Err(_) => feed.failed.push(name),
                                }
                            }
                        }
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    return;
                }
            }
            let _ = this.update(cx, |b, cx| {
                if b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    b.feed.loading = false;
                    b.sync_jobs(cx);
                    if std::mem::take(&mut b.feed.reload) {
                        b.load_runs(cx);
                    } else {
                        b.jobs.approved.clear();
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn feed_header(&self, cx: &mut Context<Self>) -> Div {
        let feed = &self.feed;
        let mut head = row()
            .flex_wrap()
            .gap(px(8.))
            .child(heading("Workflow runs"))
            .child(
                ghost()
                    .id("refresh-workflows")
                    .size(px(BUTTON_HEIGHT))
                    .px_0()
                    .child(Refresh::new(feed.loading && feed.show_loading()))
                    .side_tip("refresh-workflows", self, cx, || {
                        tooltip_label("Refresh workflows", FG)
                    })
                    .on_click(cx.listener(|b, _, _, cx| {
                        if !b.feed.loading {
                            b.load_runs(cx)
                        }
                    })),
            );
        let trigger = ghost()
            .id("workflow-options")
            .w(px(BUTTON_HEIGHT))
            .px_0()
            .child("•••")
            .when(feed.menu, |el| el.bg(rgb(ACTIVE)))
            .when(feed.loading, |el| el.opacity(0.5).cursor_default())
            .on_click(cx.listener(|b, _, _, cx| {
                if !b.feed.loading && !b.just_closed("workflow-options") {
                    b.feed.menu = !b.feed.menu;
                    cx.notify()
                }
            }));
        let mut field = div().flex_none().relative().child(trigger);
        if feed.menu {
            let menu = select_list("workflow-menu", 224.)
                .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                    if b.feed.menu {
                        b.feed.menu = false;
                        b.note_closed("workflow-options".into());
                        cx.notify()
                    }
                }))
                .child(
                    select_option("refresh-runs", false)
                        .child(icon("refresh", MUTED))
                        .child("Refresh")
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.feed.menu = false;
                            b.load_runs(cx)
                        })),
                )
                .child(
                    select_option("more-repos", false)
                        .child(icon("folder", MUTED))
                        .child("Load more repositories")
                        .when(!feed.more, |el| el.opacity(0.45).cursor_default())
                        .when(feed.more, |el| {
                            el.on_click(cx.listener(|b, _, _, cx| {
                                b.feed.menu = false;
                                b.fetch_runs(b.feed.pages + 1, None, cx)
                            }))
                        }),
                );
            field = dropdown_right(field, menu);
        }
        head = head
            .child(div().flex_1())
            .when(!feed.writable().is_empty(), |el| {
                el.child(
                    button("Run workflow")
                        .id("run-workflow")
                        .on_click(cx.listener(|b, _, _, cx| b.dispatch_from_feed(cx))),
                )
            })
            .child(field);
        let mut view = col().gap(px(8.)).child(head);
        if let Some(e) = feed.error {
            view = view.child(retry_row("retry-feed", e, cx, |b, cx| {
                b.fetch_runs(b.feed.requested, None, cx)
            }));
        } else if !feed.failed.is_empty() {
            view = view.child(retry_row(
                "retry-runs",
                format!(
                    "Could not refresh {}. Results may be outdated.",
                    feed.failed.join(", ")
                ),
                cx,
                |b, cx| b.fetch_runs(0, Some(b.feed.failed.clone()), cx),
            ));
        }
        view
    }
}

#[test]
fn partial_refresh_replaces_only_the_successful_repository() {
    let run = |repo: &str, id: usize| json!({"repository":{"full_name":repo},"id":id,"created_at":format!("2026-01-0{id}")});
    let mut runs = vec![run("a/x", 1), run("b/y", 2)];
    replace(&mut runs, "a/x", vec![run("a/x", 3)]);
    assert_eq!(runs, vec![run("a/x", 3), run("b/y", 2)]);
    replace(&mut runs, "a/x", Vec::new());
    assert_eq!(runs, vec![run("b/y", 2)]);
    let mut feed = Feed::default();
    feed.failed.push("b/y".into());
    assert!(!feed.complete());
}
