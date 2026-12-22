//! File contents for expanding and comparing, and the diff since the viewer's last review.
use super::*;
use patch::Contents;

pub(crate) enum Load {
    Loading,
    Ready(Arc<Contents>),
    Failed(&'static str),
}

/// The full pull request while only newer changes are shown.
pub(crate) struct Since {
    pub files: Vec<V>,
    pub notices: Vec<&'static str>,
    commit: String,
}

#[cfg(test)]
impl Since {
    pub(super) fn sample(files: Vec<V>) -> Self {
        Self {
            files,
            notices: vec![],
            commit: "x".into(),
        }
    }
}

const LIMIT: u64 = 1_000_000;
const TOO_LARGE: &str = "This file is too large to load in full.";
const UNAVAILABLE: &str = "The full file is unavailable.";
const FORCED: &str =
    "The branch was force-pushed after your last review, so the new changes cannot be separated.";

fn merge_base(api: &api::Backend, item: &V) -> Result<String> {
    // The second page leaves out the files, only the merge base is needed.
    let compare = api.json(
        &format!(
            "/repos/{}/compare/{}...{}?per_page=1&page=2",
            repo(item),
            text(item, "baseRefOid"),
            text(item, "headRefOid")
        ),
        None,
    )?;
    let oid = text(&compare["merge_base_commit"], "sha");
    if oid.is_empty() {
        return Err("The merge base is unavailable.");
    }
    Ok(oid.into())
}

fn blob(object: &V) -> Result<String> {
    if object["isBinary"] == true {
        return Err("Binary files have no text to show.");
    }
    if object["isTruncated"] == true || object["byteSize"].as_u64().is_some_and(|n| n > LIMIT) {
        return Err(TOO_LARGE);
    }
    object["text"]
        .as_str()
        .map(str::to_owned)
        .ok_or(UNAVAILABLE)
}

fn contents(api: &api::Backend, repo: &str, old: &str, new: &str, patch: &str) -> Result<Contents> {
    let (owner, name) = repo.split_once('/').ok_or("Invalid repository.")?;
    let query = "query($owner:String!,$name:String!,$old:String!,$new:String!){repository(owner:$owner,name:$name){old:object(expression:$old){...on Blob{isBinary isTruncated byteSize text}} new:object(expression:$new){...on Blob{isBinary isTruncated byteSize text}}}}";
    let result = api.json(
        "/graphql",
        Some(json!({"query":query,"variables":{"owner":owner,"name":name,"old":old,"new":new}})),
    )?;
    let root = &result["data"]["repository"];
    let contents = Contents::new(blob(&root["old"])?, blob(&root["new"])?);
    if !contents.fits(patch) {
        return Err("The file on GitHub no longer matches this diff.");
    }
    Ok(contents)
}

/// Added and removed files are complete in the patch already.
pub(super) fn comparable(file: &V) -> bool {
    !matches!(text(file, "status"), "added" | "removed") && !text(file, "patch").is_empty()
}

fn latest(reviews: &V) -> Option<&str> {
    nodes(reviews)
        .iter()
        .filter(|r| r["state"] != "PENDING" && r["commit"]["oid"].is_string())
        .max_by_key(|r| text(r, "submittedAt"))
        .map(|r| text(&r["commit"], "oid"))
}

fn newer(compare: &V, pull: &[V]) -> Result<(Vec<V>, Vec<&'static str>)> {
    match text(compare, "status") {
        "ahead" => {}
        "identical" => return Err("Nothing has changed since your last review."),
        _ => return Err(FORCED),
    }
    let mut files = nodes(&compare["files"]).to_vec();
    let mut notices = vec![];
    if files.len() >= 300 {
        notices.push("GitHub compares at most 300 files. Some changes may be missing here.");
    }
    let commits = nodes(&compare["commits"]);
    if commits.iter().any(|c| nodes(&c["parents"]).len() > 1) {
        let count = files.len();
        files.retain(|f| pull.iter().any(|p| p["filename"] == f["filename"]));
        notices.push(if files.len() < count {
            "The base branch was merged since your last review. Files outside this pull request are hidden, other merged changes may appear."
        } else {
            "The base branch was merged since your last review, so its changes may appear here too."
        });
    } else if compare["total_commits"].as_u64().unwrap_or(0) > commits.len() as u64 {
        notices.push("Too many new commits to check for merges. Changes from the base branch may appear here.");
    }
    if files.is_empty() {
        return Err("No file of this pull request has changed since your last review.");
    }
    Ok((files, notices))
}

fn since(api: &api::Backend, item: &V, login: &str, pull: &[V]) -> Result<Since> {
    let query = "query($id:ID!,$login:String!){node(id:$id){...on PullRequest{reviews(last:50,author:$login){nodes{state submittedAt commit{oid}}}}}}";
    let result = api.json(
        "/graphql",
        Some(json!({"query":query,"variables":{"id":item["id"],"login":login}})),
    )?;
    let reviews = &result["data"]["node"]["reviews"]["nodes"];
    if !reviews.is_array() {
        return Err("Your earlier reviews could not be loaded.");
    }
    let Some(commit) = latest(reviews) else {
        return Err("You have not submitted a review for this pull request yet.");
    };
    let head = text(item, "headRefOid");
    if commit == head {
        return Err("Nothing has changed since your last review.");
    }
    let compare = api
        .json(
            &format!("/repos/{}/compare/{commit}...{head}", repo(item)),
            None,
        )
        .map_err(|e| {
            if e.starts_with("No connection") {
                e
            } else {
                "GitHub can no longer compare with your last review. The branch may have been force-pushed."
            }
        })?;
    let (files, notices) = newer(&compare, pull)?;
    Ok(Since {
        files,
        notices,
        commit: commit.into(),
    })
}

impl ReviewState {
    /// Forgets everything that belongs to the files currently listed.
    pub(crate) fn reset_view(&mut self) {
        self.epoch += 1;
        self.contents.clear();
        self.shown.clear();
        self.search.reset();
    }
    /// The complete pull request, also while only newer changes are listed.
    pub(super) fn pull_files(&self) -> &[V] {
        if self.since.is_some() {
            &self.full
        } else {
            &self.files
        }
    }
    pub(super) fn show_since(&mut self, mut since: Since) {
        let path = self.path().to_owned();
        self.full = std::mem::take(&mut self.files);
        self.files = arrange(std::mem::take(&mut since.files));
        self.since = Some(since);
        self.reopen(&path);
    }
    pub(super) fn show_all(&mut self) {
        if self.since.take().is_some() {
            let path = self.path().to_owned();
            self.files = std::mem::take(&mut self.full);
            self.reopen(&path);
        }
    }
    fn path(&self) -> &str {
        self.files
            .get(self.file)
            .map_or("", |f| text(f, "filename"))
    }
    fn reopen(&mut self, path: &str) {
        self.file = self
            .files
            .iter()
            .position(|f| text(f, "filename") == path)
            .unwrap_or(0);
        self.diff_scroll = Default::default();
        self.reset_view();
        self.reveal_file();
    }
}

impl Board {
    pub(crate) fn since_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.tabs.review();
        let (active, loading) = (state.since.is_some(), state.since_loading);
        button("Since my last review")
            .id("since-review")
            .when(active, |el| {
                el.bg(rgb(self.accent.dark))
                    .border_color(rgb(self.accent.light))
                    .text_color(rgb(self.accent.light))
            })
            .when(loading, |el| el.opacity(0.55).child(Refresh::loading(12.)))
            .side_tip("since-review", self, cx, || {
                tooltip_label(
                    if active {
                        "Show all changes again"
                    } else {
                        "Show only changes pushed after your last review"
                    },
                    FG,
                )
            })
            .on_click(cx.listener(|b, _, _, cx| b.toggle_since(cx)))
    }
    pub(crate) fn since_notices(&self) -> Option<Div> {
        let state = self.tabs.review();
        let notices = state.since.iter().flat_map(|s| s.notices.iter());
        let messages: Vec<_> = notices.chain(state.since_error.iter()).collect();
        (!messages.is_empty()).then(|| {
            col()
                .flex_none()
                .gap(px(4.))
                .mb(px(10.))
                .children(messages.into_iter().map(|m| {
                    label(*m, GOLD, 13.)
                        .whitespace_normal()
                        .line_height(px(19.))
                }))
        })
    }
    pub(super) fn toggle_since(&mut self, cx: &mut Context<Self>) {
        let login = text(&self.data.viewer, "login").to_owned();
        let Some(id) = self.tabs.current().map(|p| p.id) else {
            return;
        };
        let state = self.tabs.review_mut();
        if state.since_loading {
            return;
        }
        state.since_error = None;
        cx.notify();
        if !state.note.trim().is_empty() {
            state.since_error = Some("Add or cancel your comment before switching the diff.");
            return;
        }
        state.selected = None;
        if state.since.is_some() {
            state.show_all();
            return;
        }
        let pull = state.files.clone();
        let epoch = state.epoch;
        state.since_loading = true;
        let (Some(api), Some(item)) = (self.api.clone(), self.tabs.review_item().cloned()) else {
            self.tabs.review_mut().since_loading = false;
            return;
        };
        let owner = api.clone();
        let task = cx.background_spawn(async move { since(&api, &item, &login, &pull) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                let current = b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner));
                let Some(state) = b.tabs.review_by_id(id) else {
                    return;
                };
                state.since_loading = false;
                if !current || state.epoch != epoch {
                    return;
                }
                match result {
                    Ok(_) if state.selected.is_some() || !state.note.trim().is_empty() => {
                        state.since_error =
                            Some("Add or cancel your comment before switching the diff.")
                    }
                    Ok(since) => state.show_since(since),
                    Err(e) => state.since_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
    }

    /// Loads both versions of the open file once. Later calls are free.
    pub(super) fn load_contents(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let Some((item, state)) = self.tabs.review_page(id) else {
            return;
        };
        let Some(file) = state.files.get(state.file).filter(|f| comparable(f)) else {
            return;
        };
        let path = text(file, "filename").to_owned();
        if state.contents.contains_key(&path) {
            return;
        }
        let old_path = file["previous_filename"].as_str().unwrap_or(&path);
        let old_path = old_path.to_owned();
        let patch = text(file, "patch").to_owned();
        let base = state
            .since
            .as_ref()
            .map(|s| s.commit.clone())
            .or_else(|| state.merge_base.clone());
        let epoch = state.epoch;
        state.contents.insert(path.clone(), Load::Loading);
        cx.notify();
        let owner = api.clone();
        let name = path.clone();
        let task = cx.background_spawn(async move {
            let base = base.map_or_else(|| merge_base(&api, &item), Ok)?;
            let head = text(&item, "headRefOid");
            let (old, new) = (format!("{base}:{old_path}"), format!("{head}:{name}"));
            Ok((base, contents(&api, repo(&item), &old, &new, &patch)))
        });
        cx.spawn(async move |this, cx| {
            let result: Result<_> = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                let Some(state) = b.tabs.review_by_id(id) else {
                    return;
                };
                if state.epoch != epoch {
                    return;
                }
                let result = result.and_then(|(base, contents)| {
                    if state.since.is_none() {
                        state.merge_base = Some(base);
                    }
                    contents
                });
                state.contents.insert(
                    path,
                    match result {
                        Ok(c) => Load::Ready(Arc::new(c)),
                        Err(e) => Load::Failed(e),
                    },
                );
                cx.notify()
            });
        })
        .detach();
    }
}

#[test]
fn the_latest_submitted_review_counts() {
    let reviews = json!([
        {"state":"APPROVED","submittedAt":"2026-01-02T00:00:00Z","commit":{"oid":"b"}},
        {"state":"COMMENTED","submittedAt":"2026-01-01T00:00:00Z","commit":{"oid":"a"}},
        {"state":"PENDING","submittedAt":null,"commit":{"oid":"c"}},
        {"state":"COMMENTED","submittedAt":"2026-01-03T00:00:00Z","commit":null}
    ]);
    assert_eq!(latest(&reviews), Some("b"));
    assert_eq!(latest(&json!([])), None);
}

#[test]
fn newer_changes_explain_force_pushes_merges_and_limits() {
    let pull = [json!({"filename":"a"}), json!({"filename":"b"})];
    let compare = |status: &str, parents: usize, files: Vec<V>| {
        newer(
            &json!({"status":status,"total_commits":1,"commits":[{"parents":vec![json!({}); parents]}],"files":files}),
            &pull,
        )
    };
    let files = || vec![json!({"filename":"a"}), json!({"filename":"other"})];
    assert_eq!(compare("diverged", 1, files()).unwrap_err(), FORCED);
    assert!(compare("identical", 1, vec![]).is_err());
    // Without a merge, a file outside the diff was reverted and is worth seeing.
    let (list, notices) = compare("ahead", 1, files()).unwrap();
    assert_eq!((list.len(), notices.len()), (2, 0));
    let (list, notices) = compare("ahead", 2, files()).unwrap();
    assert_eq!((list.len(), notices.len()), (1, 1));
    assert!(compare("ahead", 2, vec![json!({"filename":"other"})]).is_err());
    let many = vec![json!({"filename":"a"}); 300];
    assert!(compare("ahead", 1, many).unwrap().1[0].contains("300"));
}

#[test]
fn switching_the_range_keeps_the_open_file() {
    let file = |name: &str| json!({"filename":name});
    let mut state = ReviewState::default();
    state.set_files(vec![file("a"), file("b"), file("c")]);
    state.file = 2;
    state.show_since(Since::sample(vec![file("c")]));
    assert_eq!((state.file, state.files.len()), (0, 1));
    assert_eq!(state.pull_files().len(), 3);
    state.show_all();
    assert_eq!((state.file, state.files.len()), (2, 3));
    state.show_since(Since::sample(vec![file("a")]));
    state.set_files(vec![file("d")]);
    assert!(state.since.is_none() && state.pull_files().len() == 1);
}

#[test]
fn large_and_binary_files_are_refused() {
    assert_eq!(blob(&json!({"text":"a","byteSize":1})), Ok("a".into()));
    assert_eq!(
        blob(&json!({"text":"a","byteSize":LIMIT + 1})),
        Err(TOO_LARGE)
    );
    assert_eq!(
        blob(&json!({"text":"a","isTruncated":true})),
        Err(TOO_LARGE)
    );
    assert_eq!(blob(&V::Null), Err(UNAVAILABLE));
    assert!(blob(&json!({"isBinary":true})).is_err());
}
