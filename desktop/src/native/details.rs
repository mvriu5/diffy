mod conversation;
mod loading;
mod overview;
mod threads;
use super::*;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Default)]
pub(super) struct Detail {
    tab: usize,
    visits: usize,
    full_description: bool,
    long_description: std::rc::Rc<std::cell::Cell<bool>>,
    files_started: Option<std::time::Instant>,
    refresh_error: Option<&'static str>,
    extra: Option<V>,
    requested: Option<std::time::Instant>,
    loading: bool,
    pipeline_waiting: bool,
    version: String,
    state: String,
    comments: Option<Result<Vec<V>>>,
    outgoing: Option<Comment>,
    resolving: HashSet<String>,
    thread_errors: HashMap<String, &'static str>,
    only_open: bool,
    files: Option<Result<Vec<V>>>,
    loading_files: bool,
    sha: String,
    open: HashSet<usize>,
    previews: std::cell::RefCell<HashMap<usize, review::PatchCache>>,
    generation: usize,
    rerunning: bool,
    message: Option<&'static str>,
}

const PIPELINE: &str = r#"fragment Pipeline on PullRequest {headRefOid
 commits(last:1){nodes{commit{statusCheckRollup{state contexts(first:100,after:$cursor){pageInfo{hasNextPage endCursor} nodes{
 ... on CheckRun{name status conclusion detailsUrl startedAt completedAt checkSuite{workflowRun{databaseId workflow{name}}}}
 ... on StatusContext{context state targetUrl}
 }}}}}}
}"#;

const CONVERSATION: &str = r#"
fragment C on IssueComment { id url body createdAt author {login avatarUrl(size:40)} }
query Comments($id:ID!,$cursor:String){
 node(id:$id) {
 ... on Issue {body comments(last:100){nodes{...C}}}
 ... on PullRequest {
 body headRefName baseRefName additions deletions
 ...Pipeline
 reviewThreads(first:50){pageInfo{hasNextPage endCursor} nodes{...Thread}}
 timelineItems(last:100,itemTypes:[ISSUE_COMMENT,PULL_REQUEST_REVIEW,PULL_REQUEST_COMMIT]){nodes{
 ... on IssueComment{...C}
 ... on PullRequestCommit{id url commit{abbreviatedOid messageHeadline committedDate author{name user{login avatarUrl(size:40)}}}}
 ... on PullRequestReview{id url state body createdAt:submittedAt author{login avatarUrl(size:40)}
 }
 }}
 }
 }
}"#;

fn review_requested(item: &V, review: bool, data: &Overview) -> bool {
    review
        || data
            .reviews
            .iter()
            .any(|r| item["id"].is_string() && r["id"] == item["id"])
        || nodes(&item["reviewRequests"]["nodes"]).iter().any(|r| {
            r["requestedReviewer"]["login"].is_string()
                && r["requestedReviewer"]["login"] == data.viewer["login"]
        })
}

#[test]
fn agent_review_matches_personal_requests_and_the_review_queue() {
    let mut data = Overview {
        viewer: json!({"login":"me"}),
        ..Default::default()
    };
    let mut item =
        json!({"id":"P","reviewRequests":{"nodes":[{"requestedReviewer":{"login":"other"}}]}});
    assert!(!review_requested(&item, false, &data));
    assert!(review_requested(&item, true, &data));
    data.reviews.push(Arc::new(item.clone()));
    assert!(review_requested(&item, false, &data));
    data.reviews.clear();
    item["reviewRequests"]["nodes"][0]["requestedReviewer"]["login"] = json!("me");
    assert!(review_requested(&item, false, &data));
}

fn sort_history(rows: &mut [V]) {
    rows.sort_by_cached_key(|row| {
        let date = if row["commit"].is_object() {
            text(&row["commit"], "committedDate")
        } else {
            text(row, "createdAt")
        };
        std::cmp::Reverse(OffsetDateTime::parse(date, &Rfc3339).ok())
    });
}

#[test]
fn history_interleaves_commits_and_reviews_newest_first() {
    let mut rows = vec![
        json!({"createdAt":"2026-03-01T10:00:00Z"}),
        json!({"state":"CHANGES_REQUESTED","createdAt":"2026-03-01T12:00:00Z"}),
        json!({"commit":{"committedDate":"2026-03-01T13:00:00+02:00"}}),
    ];
    sort_history(&mut rows);
    assert_eq!(rows[0]["state"], "CHANGES_REQUESTED");
    assert!(rows[1]["commit"].is_object());
    assert_eq!(rows[2]["createdAt"], "2026-03-01T10:00:00Z");
}

fn conversation(api: &api::Backend, item: &V) -> Result<(V, Vec<V>)> {
    let mut result = api.json(
        "/graphql",
        Some(json!({"query":format!("{PIPELINE}\n{CONVERSATION}\n{}", threads::FRAGMENTS),"variables":{"id":item["id"]}})),
    )?;
    let key = if pr(item) {
        "timelineItems"
    } else {
        "comments"
    };
    let mut extra = result["data"]["node"].take();
    if pr(item) && extra["headRefOid"] != item["headRefOid"] {
        return Err("The pull request was updated.");
    }
    if pr(item) && checks(&extra)["contexts"]["pageInfo"]["hasNextPage"] == true {
        let query = format!(
            "{PIPELINE}\nquery More($id:ID!,$cursor:String){{node(id:$id){{...Pipeline}}}}"
        );
        let mut page = checks(&extra)["contexts"]["pageInfo"].clone();
        while page["hasNextPage"] == true {
            let cursor = page["endCursor"]
                .as_str()
                .ok_or("Invalid pipeline response.")?;
            let reply = api.json(
                "/graphql",
                Some(json!({"query":query,"variables":{"id":item["id"],"cursor":cursor}})),
            )?;
            let next = &reply["data"]["node"];
            if next["headRefOid"] != item["headRefOid"] || runs(next).is_empty() {
                return Err("The pipeline was updated.");
            }
            let more = &checks(next)["contexts"]["pageInfo"];
            if more["endCursor"] == cursor {
                return Err("Invalid pipeline response.");
            }
            extra["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"]
                .as_array_mut()
                .ok_or("Pipeline not available.")?
                .extend_from_slice(runs(next));
            page = more.clone();
        }
    }
    let timeline = extra[key].take();
    let rows = timeline["nodes"]
        .as_array()
        .ok_or("Could not load comments.")?;
    let mut history: Vec<_> = rows
        .iter()
        .filter(|v| {
            v["id"].is_string()
                && (v["state"].is_null()
                    || !text(v, "body").trim().is_empty()
                    || v["state"] == "COMMENTED"
                    || matches!(text(v, "state"), "APPROVED" | "CHANGES_REQUESTED"))
        })
        .cloned()
        .collect();
    if pr(item) {
        let threads = threads::load(api, item, extra["reviewThreads"].take())?;
        threads::attach(&mut history, threads);
    }
    sort_history(&mut history);
    Ok((extra, history))
}
pub(super) fn checks(item: &V) -> &V {
    &item["commits"]["nodes"][0]["commit"]["statusCheckRollup"]
}
fn runs(item: &V) -> &[V] {
    nodes(&checks(item)["contexts"]["nodes"])
}
fn has_runs(item: &V) -> bool {
    checks(item)["contexts"]["totalCount"]
        .as_u64()
        .unwrap_or_default()
        > 0
        || !runs(item).is_empty()
}
#[test]
fn empty_description_uses_history_unless_another_tab_is_selected() {
    assert_eq!(visible_tab(0, false, "  "), 1);
    assert_eq!(visible_tab(0, true, "body"), 0);
    assert_eq!(visible_tab(3, false, ""), 1);
    assert_eq!(visible_tab(3, true, ""), 3);
    assert_eq!(visible_tab(2, true, ""), 2);
}
fn visible_tab(tab: usize, runs: bool, description: &str) -> usize {
    let tab = if tab == 3 && !runs { 0 } else { tab };
    if tab == 0 && description.trim().is_empty() {
        1
    } else {
        tab
    }
}
#[test]
fn build_changes_uses_review_decision_or_individual_review() {
    assert!(changes_requested(
        &json!({"reviewDecision":"CHANGES_REQUESTED"})
    ));
    assert!(changes_requested(
        &json!({"latestOpinionatedReviews":{"nodes":[{"state":"CHANGES_REQUESTED"}]}})
    ));
    assert!(!changes_requested(&json!({"reviewDecision":"APPROVED"})));
    assert!(!changes_requested(
        &json!({"reviewDecision":"REVIEW_REQUIRED"})
    ));
}

fn changes_requested(item: &V) -> bool {
    item["reviewDecision"] == "CHANGES_REQUESTED"
        || nodes(&item["latestOpinionatedReviews"]["nodes"])
            .iter()
            .any(|review| review["state"] == "CHANGES_REQUESTED")
}

pub(super) fn initial_tab(item: &V) -> usize {
    if has_runs(item) && matches!(text(checks(item), "state"), "FAILURE" | "ERROR") {
        3
    } else {
        0
    }
}
pub(super) fn color(s: &str) -> u32 {
    match s {
        "SUCCESS" => GREEN,
        "FAILURE" | "ERROR" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => RED,
        "SKIPPED" | "CANCELLED" | "NEUTRAL" | "STALE" => DIM,
        _ => GOLD,
    }
}

fn check_color(v: &V) -> u32 {
    color(v["conclusion"].as_str().unwrap_or_else(|| text(v, "state")))
}
fn check_name(v: &V) -> &str {
    v["name"].as_str().unwrap_or_else(|| text(v, "context"))
}
fn sorted_checks(item: &V) -> Vec<&V> {
    let mut list: Vec<_> = runs(item).iter().filter(|v| !v.is_null()).collect();
    list.sort_by_cached_key(|v| {
        (
            pipeline::order(check_color(v)),
            check_name(v).to_lowercase(),
        )
    });
    list
}

fn preview_entries(checks: &[V], jobs: &HashMap<u64, Vec<V>>) -> Vec<pipeline::Entry> {
    let mut entries = Vec::new();
    for check in checks {
        let run = &check["checkSuite"]["workflowRun"];
        let workflow = text(&run["workflow"], "name");
        let name = check_name(check);
        let title = if workflow.is_empty() || workflow == name {
            name.to_owned()
        } else {
            format!("{workflow} / {name}")
        };
        entries.push(pipeline::Entry::new(title, check_color(check), false));
        let Some(batch) = run["databaseId"].as_u64().and_then(|id| jobs.get(&id)) else {
            continue;
        };
        let url = text(check, "detailsUrl");
        let job = batch
            .iter()
            .find(|job| !url.is_empty() && text(job, "html_url") == url)
            .or_else(|| {
                let mut matching = batch.iter().filter(|j| text(j, "name") == name);
                let first = matching.next()?;
                matching.next().is_none().then_some(first)
            });
        if let Some(job) = job {
            for step in nodes(&job["steps"]) {
                entries.push(pipeline::Entry::new(
                    text(step, "name").to_owned(),
                    workflows::color(step),
                    true,
                ));
            }
        }
    }
    entries
}

impl pipeline::Tip {
    fn read_checks(
        &mut self,
        board: &gpui::Entity<Board>,
        key: &str,
        sha: &str,
        repo: &str,
        cx: &mut Context<Self>,
    ) {
        let board = board.read(cx);
        if self.entries.is_some() {
            return;
        }
        let Some(detail) = board.details.get(key).filter(|d| d.sha == sha) else {
            self.entries = Some(Err("The pull request was updated."));
            return;
        };
        if detail.loading {
            return;
        }
        let Some(extra) = detail
            .extra
            .as_ref()
            .filter(|_| !matches!(detail.comments, Some(Err(_))))
        else {
            self.entries = Some(Err("Could not load checks."));
            return;
        };
        let checks: Vec<_> = sorted_checks(extra).into_iter().cloned().collect();
        let mut jobs = HashMap::new();
        self.entries = Some(Ok(preview_entries(&checks, &jobs)));
        let Some(api) = board.api.clone() else { return };
        let repo = repo.to_owned();
        // Keep external checks visible even when Actions permissions are unavailable.
        // Query each workflow once, failures first, and stop when the tooltip is gone.
        cx.spawn(async move |this, cx| {
            let mut seen = HashSet::new();
            for check in &checks {
                let Some(run) = check["checkSuite"]["workflowRun"]["databaseId"].as_u64() else {
                    continue;
                };
                if !seen.insert(run) {
                    continue;
                }
                let api = api.clone();
                let repo = repo.clone();
                let result = cx
                    .background_spawn(async move { workflows::fetch_jobs(&api, &repo, run) })
                    .await;
                if this
                    .update(cx, |tip, cx| {
                        if let Ok(rows) = result {
                            jobs.insert(run, rows);
                            tip.entries = Some(Ok(preview_entries(&checks, &jobs)));
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Board {
    pub(super) fn pipeline_dot(
        &self,
        item: &V,
        row_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let board = cx.weak_entity();
        let key = text(item, "id").to_owned();
        let sha = text(item, "headRefOid").to_owned();
        let source = repo(item).to_owned();
        let tint = color(text(checks(item), "state"));
        let id = if row_id.is_some() {
            "row-pipeline"
        } else {
            "tab-pipeline"
        };
        let trigger = format!("{id}-{}-{sha}", row_id.unwrap_or(&key));
        pipeline::indicator(tint, id).side_view(trigger, self, cx, move |cx| {
            let key = key.clone();
            let sha = sha.clone();
            let source = source.clone();
            let Some(board) = board.upgrade() else {
                return pipeline::unavailable(cx);
            };
            let ok = board.update(cx, |b, cx| {
                let item = b
                    .data
                    .assigned
                    .iter()
                    .chain(&b.data.reviews)
                    .chain(b.tabs.items())
                    .find(|v| text(v, "id") == key && text(v, "headRefOid") == sha)
                    .cloned();
                let Some(item) = item else { return false };
                b.refresh_detail(&item, cx);
                // The tooltip observes Board even when the row itself is collapsed.
                if let Some(detail) = b.details.get_mut(&key) {
                    detail.pipeline_waiting = detail.loading;
                }
                true
            });
            if !ok {
                return pipeline::unavailable(cx);
            }
            cx.new(|cx| {
                let mut tip = pipeline::Tip::default();
                let update = move |tip: &mut pipeline::Tip,
                                   board: gpui::Entity<Board>,
                                   cx: &mut Context<pipeline::Tip>| {
                    if tip.entries.is_some() {
                        return;
                    }
                    tip.read_checks(&board, &key, &sha, &source, cx);
                    if tip.entries.is_some() {
                        cx.notify();
                    }
                };
                update(&mut tip, board.clone(), cx);
                tip.subscription = Some(cx.observe(&board, update));
                tip
            })
            .into()
        })
    }
}

impl Board {
    pub(super) fn markdown_box(
        &self,
        id: &str,
        source: &str,
        item: Option<&V>,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = id.to_owned();
        let body = source.to_owned();
        div()
            .relative()
            .flex_none()
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(BUTTON_RADIUS))
            .bg(rgb(BG))
            .pl(px(16.))
            .pr(px(40.))
            .py(px(14.))
            .child(markdown::selectable(self, &key, source, item, cx))
            .child(
                self.copy_button(
                    key,
                    body,
                    gpui::SharedString::from(format!("copy-description-{id}-{index}")),
                    cx,
                )
                .absolute()
                .right(px(6.))
                .top(px(6.)),
            )
    }
    /// Copies `body`; shows a check for a moment afterwards.
    pub(super) fn copy_button(
        &self,
        key: String,
        body: String,
        id: impl Into<gpui::ElementId>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let copied = self.copied.as_ref().is_some_and(|(k, _)| *k == key);
        row()
            .size(px(26.))
            .flex_none()
            .justify_center()
            .rounded(px(SMALL_RADIUS))
            .id(id)
            .cursor_pointer()
            .hover(|s| s.bg(rgb(ACTIVE)))
            .when(copied, |el| el.child(motion::copied(self.copy_seq)))
            .when(!copied, |el| el.child(icon("copy", DIM)))
            .on_click(cx.listener(move |b, _, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(body.clone()));
                b.copy_seq += 1;
                let seq = b.copy_seq;
                b.copied = Some((key.clone(), seq));
                cx.notify();
                let timer = cx
                    .background_executor()
                    .timer(std::time::Duration::from_millis(1500));
                cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |b, cx| {
                        if b.copy_seq == seq {
                            b.copied = None;
                            cx.notify()
                        }
                    });
                })
                .detach();
            }))
    }
}
/// A small icon button that opens `url` in the browser.
pub(super) fn open_button(url: &str, id: impl Into<gpui::ElementId>) -> gpui::Stateful<Div> {
    let url = url.to_owned();
    row()
        .size(px(26.))
        .flex_none()
        .justify_center()
        .rounded(px(SMALL_RADIUS))
        .id(id)
        .cursor_pointer()
        .hover(|s| s.bg(rgb(ACTIVE)))
        .child(icon("open", DIM))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            cx.open_url(&url)
        })
}
fn waiting() -> Div {
    div().child(motion::loading(
        col()
            .gap(px(10.))
            .children([310., 230., 270.].map(|w| bone(w, 13.))),
    ))
}

#[test]
fn warmup_skips_current_rows_and_prioritizes_distinct_visited_items() {
    let mut board = Board::default();
    let row = |id| Arc::new(json!({"id":id, "updatedAt":"now"}));
    let current = row("current");
    let visited = row("visited");
    let first = row("first");
    let last = row("last");
    board.details.insert(
        "current".into(),
        Detail {
            visits: 9,
            version: "now".into(),
            ..Default::default()
        },
    );
    board.details.insert(
        "visited".into(),
        Detail {
            visits: 3,
            version: "now".into(),
            state: "PENDING".into(),
            ..Default::default()
        },
    );
    let selected = board.warm_candidates([&current, &first, &last, &visited, &visited].into_iter());
    assert_eq!(selected, vec![visited, first]);
}

impl Board {
    pub(super) fn request_reviewer(
        &mut self,
        item: &V,
        user: &V,
        new: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        let id = text(item, "id").to_owned();
        let login = text(user, "login").to_owned();
        let key = format!("{id}:{login}");
        if !self.rerequested.insert(key.clone()) {
            return;
        }
        if new {
            self.edits.add_reviewer(&id, user.clone());
            self.load_user_avatars(std::iter::once(user), cx);
        }
        let path = format!(
            "/repos/{}/pulls/{}/requested_reviewers",
            repo(item),
            number(item)
        );
        let body = json!({ "reviewers": [login] });
        let owner = api.clone();
        let task = cx.background_spawn(async move { api.json(&path, Some(body)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|api| Arc::ptr_eq(api, &owner)) {
                    return;
                }
                b.rerequested.remove(&key);
                match result {
                    Ok(response) => {
                        b.edits.seq += 1;
                        b.edits.requested.insert(key, b.edits.seq);
                        if new
                            && let Some(person) = nodes(&response["requested_reviewers"])
                                .iter()
                                .find(|person| text(person, "login").eq_ignore_ascii_case(&login))
                        {
                            let user =
                                json!({"login":person["login"],"avatarUrl":person["avatar_url"]});
                            b.load_user_avatars(std::iter::once(&user), cx);
                            b.edits.add_reviewer(&id, user);
                        }
                        b.refresh(cx)
                    }
                    Err(e) => {
                        b.edits.forget_reviewer(&id, &login);
                        b.error = Some(e);
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn changed_files(&self, id: &str, d: &Detail, files: &[V], cx: &mut Context<Self>) -> Div {
        let total = |k: &str| files.iter().filter_map(|f| f[k].as_u64()).sum::<u64>();
        let mut list = col().gap(px(CONTROL_GAP)).child(
            row()
                .gap(px(CONTROL_GAP))
                .mb(px(4.))
                .child(label(format!("{} files changed", files.len()), MUTED, 13.))
                .child(label(format!("+{}", total("additions")), GREEN, 13.))
                .child(label(format!("−{}", total("deletions")), RED, 13.)),
        );
        for (i, f) in files.iter().enumerate() {
            let key = id.to_owned();
            let open = d.open.contains(&i);
            let mut file = card().child(
                row()
                    .bg(rgb(SURFACE))
                    .px(px(10.))
                    .h(px(30.))
                    .gap(px(CONTROL_GAP))
                    .child(
                        row()
                            .flex_1()
                            .min_w_0()
                            .id(("diff-head", i))
                            .cursor_pointer()
                            .gap(px(ICON_GAP))
                            .child(motion::chevron(open, MUTED))
                            .child(file_mark(text(f, "status")))
                            .child(
                                label(text(f, "filename").to_owned(), FG, 12.)
                                    .font_family("Geist Mono")
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .on_click(cx.listener(move |b, _, _, cx| {
                                if let Some(detail) = b.details.get_mut(&key) {
                                    if !detail.open.remove(&i) {
                                        detail.open.insert(i);
                                    } else {
                                        detail.previews.get_mut().remove(&i);
                                    }
                                    cx.notify()
                                }
                            })),
                    )
                    .child(
                        label(format!("+{}", f["additions"]), GREEN, 12.).font_family("Geist Mono"),
                    )
                    .child(
                        label(format!("−{}", f["deletions"]), RED, 12.).font_family("Geist Mono"),
                    )
                    .child(open_button(text(f, "blob_url"), ("open-file", i))),
            );
            if open {
                file = file.child(review::preview(
                    f,
                    i,
                    d.previews.borrow_mut().entry(i).or_default(),
                ));
            }
            list = list.child(file);
        }
        list
    }
    fn pipeline(&self, item: &V, d: &Detail, cx: &mut Context<Self>) -> Div {
        let steps = sorted_checks(d.extra.as_ref().unwrap_or(item));
        let mut ids = Vec::new();
        let mut failed_runs = Vec::new();
        let mut list = card();
        for (i, step) in steps.iter().enumerate() {
            let run = &step["checkSuite"]["workflowRun"];
            if let Some(id) = run["databaseId"].as_u64()
                && !ids.contains(&id)
            {
                ids.push(id)
            }
            if check_color(step) == RED
                && let Some(run_id) = run["databaseId"].as_u64()
                && !failed_runs.contains(&run_id)
            {
                failed_runs.push(run_id);
            }
            let title = step["name"]
                .as_str()
                .unwrap_or_else(|| text(step, "context"));
            let url = step["detailsUrl"]
                .as_str()
                .unwrap_or_else(|| text(step, "targetUrl"));
            let parse = |k: &str| OffsetDateTime::parse(text(step, k), &Rfc3339).ok();
            let elapsed = parse("startedAt")
                .zip(parse("completedAt"))
                .map(|(a, b)| {
                    let s = (b - a).whole_seconds().max(0);
                    format!("{}:{:02} min", s / 60, s % 60)
                })
                .unwrap_or_default();
            list = list.child(
                row()
                    .h(px(if i == 0 { 34. } else { 35. }))
                    .pl(px(30.))
                    .pr(px(10.))
                    .gap(px(CONTROL_GAP))
                    .when(i != 0, |el| el.border_t_1().border_color(rgb(LINE)))
                    .child(dot(check_color(step)))
                    .child(
                        label(
                            title.to_owned(),
                            if check_color(step) == RED { RED } else { FG },
                            13.,
                        )
                        .truncate(),
                    )
                    .child(label(text(&run["workflow"], "name").to_owned(), DIM, 12.).truncate())
                    .child(div().flex_1())
                    .child(label(elapsed, MUTED, 12.))
                    .when(url.starts_with("https://"), |el| {
                        el.child(self.link("Log", url, i))
                    }),
            );
        }
        let key = text(item, "id").to_owned();
        let repo = repo(item).to_owned();
        let status = text(checks(item), "state");
        let summary = d.message.unwrap_or(match status {
            "SUCCESS" => "All steps succeeded",
            "FAILURE" | "ERROR" => "Pipeline failed",
            _ => "Pipeline running …",
        });
        let failures = steps.iter().filter(|s| check_color(s) == RED).count();
        let head = row()
            .h(px(BUTTON_HEIGHT))
            .justify_between()
            .child(if failures > 0 && d.message.is_none() {
                label(
                    if failures == 1 {
                        "1 failed check".to_owned()
                    } else {
                        format!("{failures} failed checks")
                    },
                    RED,
                    13.,
                )
                .font_weight(FontWeight::SEMIBOLD)
            } else {
                label(summary, MUTED, 12.)
            })
            .when(
                !ids.is_empty() && matches!(status, "SUCCESS" | "FAILURE" | "ERROR"),
                |el| {
                    el.child(
                        pending_button("Restart all", d.rerunning)
                            .id("rerun-all")
                            .when(!d.rerunning, |el| {
                                el.on_click(cx.listener(move |b, _, _, cx| {
                                    let Some(api) = b.api.clone() else { return };
                                    let Some(detail) = b.details.get_mut(&key) else {
                                        return;
                                    };
                                    if detail.rerunning {
                                        return;
                                    }
                                    detail.rerunning = true;
                                    detail.message = None;
                                    cx.notify();
                                    let ids = ids.clone();
                                    let key = key.clone();
                                    let repo = repo.clone();
                                    let task = cx.background_spawn(async move {
                                        ids.iter()
                                            .map(|run| {
                                                api.json(
                                                    &format!(
                                                        "/repos/{repo}/actions/runs/{run}/rerun"
                                                    ),
                                                    Some(json!({})),
                                                )
                                                .is_err()
                                            })
                                            .filter(|failed| *failed)
                                            .count()
                                    });
                                    cx.spawn(async move |this, cx| {
                                        let errors = task.await;
                                        let _ = this.update(cx, |b, cx| {
                                            if let Some(detail) = b.details.get_mut(&key) {
                                                detail.rerunning = false;
                                                detail.message = Some(if errors == 0 {
                                                    "Restart requested."
                                                } else {
                                                    "Not all workflows could be started."
                                                });
                                            }
                                            b.refresh(cx);
                                            cx.notify()
                                        });
                                    })
                                    .detach()
                                }))
                            }),
                    )
                },
            );
        col()
            .gap(px(10.))
            .child(head)
            .when(!failed_runs.is_empty(), |el| {
                el.child(
                    self.failure_panel(
                        insights::Failure::Pull {
                            item: item.clone(),
                            runs: failed_runs,
                            updated: steps
                                .iter()
                                .map(|s| text(s, "completedAt"))
                                .collect::<String>(),
                        },
                        cx,
                    ),
                )
            })
            .child(list)
    }
}

#[derive(Default)]
pub(super) struct Comment {
    subject: String,
    thread: Option<String>,
    pub body: String,
    /// Only top-level replies need a Markdown quote on send.
    quote: String,
    pub posting: bool,
    error: Option<&'static str>,
}
impl Comment {
    fn message(&self) -> String {
        if self.thread.is_some() || self.quote.is_empty() {
            self.body.trim().to_owned()
        } else {
            format!(
                "> {}\n\n{}",
                self.quote.replace('\n', "\n> "),
                self.body.trim()
            )
        }
    }
}
impl Board {
    fn start_comment(&mut self, subject: &str, quote: &str, cx: &mut Context<Self>) {
        self.compose_comment(subject, quote, None, cx)
    }
    fn compose_comment(
        &mut self,
        subject: &str,
        quote: &str,
        thread: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let detail = self.details.entry(subject.to_owned()).or_default();
        if detail.outgoing.as_ref().is_some_and(|c| c.posting) {
            return;
        }
        self.comment = detail.outgoing.take().unwrap_or_else(|| Comment {
            subject: subject.into(),
            thread,
            quote: quote.trim().to_owned(),
            ..Default::default()
        });
        self.panel = "comment".into();
        self.autofocus = Some(Field::Comment);
        cx.notify()
    }
    pub(super) fn comment_key(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) {
        if self.comment.posting {
            return;
        }
        let draft = &mut self.comment.body;
        match k.key.as_str() {
            "escape" => self.panel.clear(),
            "backspace" => {
                draft.pop();
            }
            "space" => draft.push(' '),
            "enter" => draft.push('\n'),
            "v" if k.modifiers.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|v| v.text()) {
                    draft.push_str(&text)
                }
            }
            _ => {
                if let Some(c) = &k.key_char {
                    draft.push_str(c)
                } else if k.key.len() == 1 {
                    draft.push_str(&k.key)
                }
            }
        }
        cx.notify()
    }
    pub(super) fn comment_panel(&self, cx: &mut Context<Self>) -> Div {
        let sending = self.comment.posting;
        // A drawer that slides up from the bottom edge instead of a centred dialog.
        let quote = &self.comment.quote;
        let panel = col()
            .occlude()
            .w_full()
            .bg(rgb(BG))
            .border_t_1()
            .border_color(rgb(CONTROL_LINE))
            .rounded_t(px(DIALOG_RADIUS))
            .shadow_lg()
            .px(px(32.))
            .pt(px(10.))
            .pb(px(24.))
            .gap(px(GROUP_GAP))
            .child(
                div()
                    .self_center()
                    .w(px(36.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgb(CONTROL_LINE)),
            )
            .child(
                label(
                    if self.comment.thread.is_some() {
                        "Reply to review thread"
                    } else if quote.is_empty() {
                        "Write a comment"
                    } else {
                        "Reply"
                    },
                    FG,
                    HEADING,
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            // The answered comment sits above the input, dimmed; it is quoted when sent.
            .when(!quote.is_empty(), |el| {
                el.child(
                    div()
                        .id("comment-quote")
                        .max_h(px(110.))
                        .overflow_y_scroll()
                        .pl(px(12.))
                        .border_l_2()
                        .border_color(rgb(CONTROL_LINE))
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .opacity(0.55)
                        .child(markdown::body(quote)),
                )
            })
            .child(self.input(Field::Comment))
            .when_some(self.comment.error, |el, e| el.child(error_notice(e)))
            .child(
                dialog_footer()
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel-comment")
                            .when(!sending, |el| {
                                el.on_click(cx.listener(|b, _, _, cx| {
                                    b.panel.clear();
                                    cx.notify()
                                }))
                            }),
                    )
                    .child(
                        submit(
                            if sending { "Sending …" } else { "Comment" },
                            self.accent,
                            sending || self.comment.body.trim().is_empty(),
                        )
                        .id("post-comment")
                        .when(!sending && !self.comment.body.trim().is_empty(), |el| {
                            el.on_click(cx.listener(|b, _, _, cx| b.post_comment(cx)))
                        }),
                    ),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |b, _, _, cx| {
                    if !sending {
                        b.panel.clear();
                        cx.notify()
                    }
                }),
            )
            .child(motion::sheet(panel))
    }
    fn post_comment(&mut self, cx: &mut Context<Self>) {
        if self.comment.posting || self.comment.body.trim().is_empty() {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        self.comment.posting = true;
        self.comment.error = None;
        cx.notify();
        let subject = self.comment.subject.clone();
        let text = self.comment.message();
        let thread = self.comment.thread.clone();
        let owner = api.clone();
        let detail = self.details.entry(subject.clone()).or_default();
        detail.outgoing = Some(std::mem::take(&mut self.comment));
        self.panel.clear();
        let (body, path) = if let Some(id) = thread {
            (
                json!({"query":"mutation($input:AddPullRequestReviewThreadReplyInput!){addPullRequestReviewThreadReply(input:$input){comment{id body url createdAt author{login avatarUrl(size:40)}}}}","variables":{"input":{"pullRequestReviewThreadId":id,"body":text}}}),
                "/data/addPullRequestReviewThreadReply/comment",
            )
        } else {
            (
                json!({"query":"mutation($input:AddCommentInput!){addComment(input:$input){commentEdge{node{id body url createdAt author{login avatarUrl(size:40)}}}}}","variables":{"input":{"subjectId":subject,"body":text}}}),
                "/data/addComment/commentEdge/node",
            )
        };
        let task = cx.background_spawn(async move {
            api.json("/graphql", Some(body)).and_then(|v| {
                v.pointer(path)
                    .filter(|c| c["id"].is_string())
                    .cloned()
                    .ok_or("The comment was not created.")
            })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                let Some(detail) = b.details.get_mut(&subject) else {
                    return;
                };
                detail.finish_comment(result);
                cx.notify()
            });
        })
        .detach();
    }
}

#[test]
fn pipeline_only_opens_for_failed_checks() {
    assert_eq!(initial_tab(&json!({})), 0);
    for (state, n) in [("FAILURE", 3), ("ERROR", 3), ("PENDING", 0), ("SUCCESS", 0)] {
        let item = json!({"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":state,"contexts":{"nodes":[{}]}}}}]}});
        assert_eq!(initial_tab(&item), n);
        let summary = json!({"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":state,"contexts":{"totalCount":2}}}}]}});
        assert_eq!(initial_tab(&summary), n)
    }
}

#[test]
fn preview_sorts_failed_checks_first_and_handles_status_contexts() {
    let item = json!({"commits":{"nodes":[{"commit":{"statusCheckRollup":{"contexts":{"nodes":[
        {"name":"Skipped","conclusion":"SKIPPED"},{"name":"Build","conclusion":"SUCCESS"},
        {"context":"External","state":"ERROR"},{"name":"Wait","conclusion":null,"status":"IN_PROGRESS"},
        {"name":"Lint","conclusion":"FAILURE"},null
    ]}}}}]}});
    let checks = sorted_checks(&item);
    assert_eq!(
        checks.iter().map(|v| check_name(v)).collect::<Vec<_>>(),
        ["External", "Lint", "Wait", "Build", "Skipped"]
    );
    assert_eq!(
        checks.iter().map(|v| check_color(v)).collect::<Vec<_>>(),
        [RED, RED, GOLD, GREEN, DIM]
    );
}

#[test]
fn preview_matches_workflow_jobs_and_keeps_external_checks() {
    let checks = vec![
        json!({"name":"pipeline","conclusion":"FAILURE","detailsUrl":"url2","checkSuite":{"workflowRun":{"databaseId":42}}}),
        json!({"context":"external","state":"SUCCESS"}),
    ];
    let jobs = HashMap::from([(
        42,
        vec![
            json!({"name":"pipeline","html_url":"url1","steps":[{"name":"unrelated"}]}),
            json!({"name":"pipeline","html_url":"url2","steps":[{"name":"Build","conclusion":"success"},{"name":"Lint","conclusion":"failure"}]}),
        ],
    )]);
    assert_eq!(preview_entries(&checks, &HashMap::new()).len(), 2);
    assert_eq!(preview_entries(&checks, &jobs).len(), 4);
}

impl Detail {
    fn finish_comment(&mut self, result: Result<V>) {
        match result {
            Ok(c) => {
                let thread = self.outgoing.take().and_then(|draft| draft.thread);
                // A conversation fetched before the mutation must not erase the new comment.
                self.generation += 1;
                self.loading = false;
                self.requested = None;
                if let Some(Ok(rows)) = &mut self.comments {
                    if let Some(id) = thread {
                        if let Some(t) = threads::find(rows, &id)
                            && let Some(messages) = t["comments"]["nodes"].as_array_mut()
                            && !messages.iter().any(|m| m["id"] == c["id"])
                        {
                            messages.push(c);
                        }
                        return;
                    }
                    rows.retain(|row| row["id"] != c["id"]);
                    rows.insert(0, c);
                    sort_history(rows);
                }
            }
            Err(e) => {
                if let Some(draft) = self.outgoing.as_mut() {
                    draft.posting = false;
                    draft.error = Some(e);
                }
            }
        }
    }
}

#[test]
fn comment_completion_keeps_failed_drafts_and_deduplicates_server_echoes() {
    let c = json!({"id":"comment","body":"hello"});
    let mut d = Detail {
        outgoing: Some(Comment {
            body: "hello".into(),
            posting: true,
            ..Default::default()
        }),
        comments: Some(Ok(vec![c.clone()])),
        ..Default::default()
    };
    d.finish_comment(Err("offline"));
    let draft = d.outgoing.as_ref().unwrap();
    assert_eq!(draft.body, "hello");
    assert_eq!(draft.error, Some("offline"));
    assert!(!draft.posting);
    let before = d.generation;
    d.finish_comment(Ok(c));
    assert!(d.outgoing.is_none());
    assert!(d.generation > before);
    assert_eq!(d.comments.unwrap().unwrap().len(), 1);
}
