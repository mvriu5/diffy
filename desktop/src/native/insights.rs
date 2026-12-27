use super::*;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_only_opens_changed_files() {
        let files = vec![json!({"filename":"src/a.rs"}), json!({"filename":"b.rs"})];
        let report=parse_summary("```json\n{\"body\":\"Summary\",\"focus\":[\"b.rs\",\"outside.rs\",\"src/a.rs\",\"b.rs\"]}\n```",&files).unwrap();
        assert_eq!(report.focus, ["b.rs", "src/a.rs"]);
        assert!(parse_summary("not JSON", &files).is_err());
        assert!(parse_summary(r#"{"body":""}"#, &files).is_err());
    }
    #[test]
    fn cache_key_changes_on_push() {
        let mut p = json!({"repository":{"nameWithOwner":"org/repo"},"number":23,"headRefOid":"a"});
        let old = key(&p);
        p["headRefOid"] = json!("b");
        assert_ne!(key(&p), old);
        let previous = key(&p);
        p["baseRefOid"] = json!("c");
        assert_ne!(key(&p), previous);
    }
    #[test]
    fn log_context_preserves_errors_and_removes_credentials() {
        let raw = format!(
            "Authorization: Bearer abc123\n-----BEGIN PRIVATE KEY-----\nabc123\n-----END PRIVATE KEY-----\nerror at src/lib.rs:34\n{}\n##[error] failed\nsecret=abc123",
            "ok\n".repeat(3000)
        );
        let log = excerpt(&raw);
        assert!(log.contains("src/lib.rs:34") && log.contains("##[error]"));
        assert!(!log.contains("abc123"));
        assert!(excerpt(&"error 🧪\n".repeat(3000)).chars().count() <= 6500);
    }
}
use serde::{Deserialize, Serialize};

#[derive(Default)]
pub(super) struct State {
    results: HashMap<String, Result<Report>>,
    pending: HashSet<String>,
    drawer: Option<(String, Request, bool)>,
}
#[derive(Serialize, Deserialize)]
struct Report {
    body: String,
    #[serde(default)]
    focus: Vec<String>,
}
#[derive(Clone)]
pub(super) enum Failure {
    Job {
        repo: String,
        id: u64,
        name: String,
        run: V,
    },
    Pull {
        item: V,
        runs: Vec<u64>,
        updated: String,
    },
}
mod diagnosis;
#[derive(Clone)]
enum Request {
    Local(Failure),
    Summary(V),
    Failure(Failure),
}
fn key(item: &V) -> String {
    format!(
        "summary-v2-{}-{}-{}-{}",
        repo(item),
        number(item),
        text(item, "baseRefOid"),
        text(item, "headRefOid")
    )
}

fn parse_summary(raw: &str, files: &[V]) -> Result<Report> {
    let json = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let mut report: Report =
        serde_json::from_str(json).map_err(|_| "Invalid summary. Please retry.")?;
    if report.body.trim().is_empty() {
        return Err("Empty summary. Please retry.");
    }
    let mut seen = HashSet::new();
    report.focus.retain(|name| {
        files.iter().any(|f| text(f, "filename") == name) && seen.insert(name.clone())
    });
    report.focus.truncate(5);
    Ok(report)
}

fn summary(api: &api::Backend, item: &V, refresh: bool) -> Result<Report> {
    let cache_key = key(item);
    let sha = text(item, "headRefOid");
    if sha.is_empty() {
        return Err("Refresh the pull request first.");
    }
    if !refresh
        && let Some(bytes) = api
            .cache
            .as_ref()
            .and_then(|db| db.recent(&cache_key, 86400))
        && let Ok(report) = serde_json::from_slice(&bytes)
    {
        return Ok(report);
    }
    let files = V::Array(pull_files(api, item)?);
    let pr = api.json(
        &format!("/repos/{}/pulls/{}", repo(item), number(item)),
        None,
    )?;
    let base = text(item, "baseRefOid");
    if pr["head"]["sha"] != sha || (!base.is_empty() && pr["base"]["sha"] != base) {
        return Err("New commits available. Refresh the pull request.");
    }
    let diff = compose::context(&files);
    let files = nodes(&files);
    if diff.is_empty() {
        return Err("No suitable changes to summarize.");
    }
    let description = filtered(text(&pr, "body"))
        .chars()
        .take(4000)
        .collect::<String>();
    let linked = nodes(&item["closingIssuesReferences"]["nodes"])
        .iter()
        .filter_map(|v| v["number"].as_u64())
        .map(|n| format!("#{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let context = format!(
        "Linked issues: {linked}\nTitle: {}\nDescription: {description}\nFiles: {}. Additions: {}. Deletions: {}. CI: {}\nFiltered diff excerpts:\n{diff}",
        text(&pr, "title"),
        files.len(),
        pr["additions"],
        pr["deletions"],
        item["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"]
    );
    let raw = ai::suggest(ai::Task::Summary, context)?;
    let mut report = parse_summary(&raw, files)?;
    report.body = format!(
        "**{} files · +{} / −{}**\n\n{}",
        files.len(),
        pr["additions"],
        pr["deletions"],
        report.body
    );
    if let Some(db) = &api.cache
        && let Ok(bytes) = serde_json::to_vec(&report)
    {
        db.save(&cache_key, &bytes);
    }
    Ok(report)
}

pub(super) fn filtered(raw: &str) -> String {
    filter_lines(raw, false)
}

/// Only for research reports after URL credentials and query strings were removed.
pub(super) fn filtered_citations(raw: &str) -> String {
    filter_lines(raw, true)
}

fn filter_lines(raw: &str, citations: bool) -> String {
    let mut private = false;
    raw.lines()
        .map(|line| {
            let lower = line.to_ascii_lowercase();
            if lower.contains("-----begin ") {
                private = true;
            }
            if private {
                if lower.contains("-----end ") {
                    private = false;
                }
                return "[hidden]";
            }
            if [
                "token",
                "password",
                "secret",
                "passwd",
                "authorization",
                "cookie",
                "api_key",
                "api-key",
                "apikey",
                "private key",
                "ghp_",
                "gho_",
                "ghs_",
                "ghu_",
                "ghr_",
                "github_pat_",
                "sk-",
                "bearer ",
                "credential",
                "access_key",
                "connection_string",
            ]
            .iter()
            .any(|key| lower.contains(key))
                || (lower.contains("://")
                    && (!citations || line.replace("https://", "").contains("://")))
            {
                "[hidden]"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
pub(super) fn excerpt(raw: &str) -> String {
    let clean = filtered(raw);
    let lines: Vec<_> = clean.lines().collect();
    let mut selected = std::collections::BTreeSet::new();
    for (i, line) in lines.iter().enumerate().rev() {
        let lower = line.to_ascii_lowercase();
        if [
            "error",
            "failed",
            "exception",
            "panic",
            "timeout",
            "assertion",
        ]
        .iter()
        .any(|k| lower.contains(k))
        {
            selected.extend(i.saturating_sub(6)..(i + 5).min(lines.len()));
            if selected.len() >= 60 {
                break;
            }
        }
    }
    selected.extend(lines.len().saturating_sub(18)..lines.len());
    selected
        .into_iter()
        .map(|i| lines[i].chars().take(400).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(6500)
        .collect()
}
fn job_diff(api: &api::Backend, repo: &str, run: &V) -> Option<String> {
    let head = text(run, "head_sha");
    if head.is_empty() {
        return None;
    }
    let branch = text(run, "head_branch");
    if let Some(wf) = run["workflow_id"].as_u64()
        && !branch.is_empty()
    {
        let path = format!("/repos/{repo}/actions/workflows/{wf}/runs?status=success&per_page=50");
        if let Ok(data) = api.json(&path, None)
            && let Some(previous) = nodes(&data["workflow_runs"]).iter().find(|r| {
                r["head_branch"] == branch
                    && r["event"] == run["event"]
                    && r["head_repository"]["id"] == run["head_repository"]["id"]
                    && text(r, "created_at") < text(run, "created_at")
            })
        {
            let base = text(previous, "head_sha");
            if base == head {
                return Some("Previous successful run used the same commit.".into());
            }
            if !base.is_empty()
                && let Ok(v) = api.json(&format!("/repos/{repo}/compare/{base}...{head}"), None)
            {
                return Some(format!(
                    "Changes since successful run {}:\n{}",
                    previous["id"],
                    compose::context(&v["files"])
                ));
            }
        }
    }
    let v = api
        .json(&format!("/repos/{repo}/commits/{head}"), None)
        .ok()?;
    Some(format!(
        "Last commit only:\n{}",
        compose::context(&v["files"])
    ))
}
fn failure_logs(api: &api::Backend, request: &Failure) -> Result<String> {
    let mut logs = Vec::new();
    match request {
        Failure::Job { repo, id, name, .. } => {
            let log = api.job_log(repo, *id)?;
            if log.trim().is_empty() {
                return Err("Job log is empty.");
            }
            logs.push(format!("Job {}\n{}", filtered(name), excerpt(&log)));
        }
        Failure::Pull { item, runs, .. } => {
            for run in runs.iter().copied().take(5) {
                let Ok(jobs) = workflows::fetch_jobs(api, repo(item), run) else {
                    continue;
                };
                for job in jobs.iter().filter(|j| workflows::color(j) == RED) {
                    if let Some(id) = job["id"].as_u64()
                        && let Ok(log) = api.job_log(repo(item), id)
                        && !log.trim().is_empty()
                    {
                        logs.push(format!(
                            "Job {}\n{}",
                            filtered(text(job, "name")),
                            excerpt(&log)
                        ));
                    }
                    if logs.len() >= 3 {
                        break;
                    }
                }
                if logs.len() >= 3 {
                    break;
                }
            }
        }
    }
    if logs.is_empty() {
        return Err("No failed job logs available.");
    }
    Ok(logs.join("\n\n"))
}

fn analyze(api: &api::Backend, request: Failure) -> Result<Report> {
    let logs = failure_logs(api, &request)?;
    let diff = match request {
        Failure::Job { repo, run, .. } => job_diff(api, &repo, &run).unwrap_or_default(),
        Failure::Pull { item, .. } => {
            let pr = api.json(
                &format!("/repos/{}/pulls/{}", repo(&item), number(&item)),
                None,
            )?;
            if pr["head"]["sha"] != item["headRefOid"] {
                return Err("New commits available. Refresh the pull request.");
            }
            api.json(
                &format!(
                    "/repos/{}/compare/{}...{}",
                    repo(&item),
                    text(&pr["base"], "sha"),
                    text(&item, "headRefOid")
                ),
                None,
            )
            .map(|v| compose::context(&v["files"]))
            .unwrap_or_default()
        }
    };
    let context = format!("Failed job excerpts:\n{logs}\nFiltered changes:\n{diff}");
    let body = ai::suggest(ai::Task::Failure, context)?;
    Ok(Report {
        body,
        focus: vec![],
    })
}
impl Board {
    fn start_insight(&mut self, id: String, request: Request, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if !self.insights.pending.insert(id.clone()) {
            return;
        }

        let refresh = matches!(self.insights.results.get(&id), Some(Ok(_)));
        let backend = api.clone();
        let task = cx.background_spawn(async move {
            match request {
                Request::Summary(item) => summary(&backend, &item, refresh),
                Request::Local(f) => failure_logs(&backend, &f).map(|logs| Report {
                    body: diagnosis::report(&logs),
                    focus: vec![],
                }),
                Request::Failure(f) => analyze(&backend, f),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    b.insights.pending.remove(&id);
                    b.insights.results.insert(id, result);
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn summary_panel(&self, item: &V, workspace: bool, cx: &mut Context<Self>) -> Div {
        let id = key(item);
        self.insight_button(id, Request::Summary(item.clone()), workspace, cx)
    }
    fn insight_button(
        &self,
        id: String,
        request: Request,
        workspace: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let title = match &request {
            Request::Summary(_) => "✧  Show summary",
            Request::Local(_) => "Diagnose locally",
            Request::Failure(_) => "✧  Analyze failure",
        };
        let show_hint = matches!(request, Request::Failure(_))
            && !self.insights.results.contains_key(&id)
            && !self.insights.pending.contains(&id);
        row()
            .flex_none()
            .gap(px(10.))
            .child(
                button(title)
                    .id(gpui::SharedString::from(format!("show-{id}")))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.insights.drawer = Some((id.clone(), request.clone(), workspace));
                        b.panel = "insight".into();
                        if !b.insights.results.contains_key(&id)
                            && !b.insights.pending.contains(&id)
                        {
                            b.start_insight(id.clone(), request.clone(), cx);
                        }
                        cx.notify()
                    })),
            )
            .when(show_hint, |el| {
                el.child(
                    label("Sends filtered logs and changes to AI", MUTED, 12.)
                        .min_w_0()
                        .truncate(),
                )
            })
    }
    pub(super) fn insight_drawer(&self, cx: &mut Context<Self>) -> Div {
        let Some((id, request, workspace)) = &self.insights.drawer else {
            return div();
        };
        let (heading_text, caption, title) = match request {
            Request::Local(Failure::Job {
                repo, name, run, ..
            })
            | Request::Failure(Failure::Job {
                repo, name, run, ..
            }) => (
                "Failure analysis",
                format!("{} · {}", repo, text(run, "name")),
                name.as_str(),
            ),
            Request::Local(Failure::Pull { item, .. })
            | Request::Summary(item)
            | Request::Failure(Failure::Pull { item, .. }) => (
                if matches!(request, Request::Summary(_)) {
                    "PR summary"
                } else {
                    "Failure analysis"
                },
                format!("{} #{}", repo(item), number(item)),
                text(item, "title"),
            ),
        };
        let head = row()
            .flex_none()
            .h(px(61.))
            .border_b_1()
            .border_color(rgb(LINE))
            .pl(px(22.))
            .pr(px(16.))
            .justify_between()
            .child(heading(heading_text))
            .child(
                dismiss()
                    .id("close-summary")
                    .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
            );
        let body = col()
            .id(gpui::SharedString::from(format!("scroll-{id}")))
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .p(px(22.))
            .child(
                col()
                    .flex_none()
                    .gap(px(8.))
                    .child(label(caption, MUTED, 12.).truncate())
                    .child(
                        label(title.to_owned(), FG, 16.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .mb(px(10.)),
                    )
                    .child(self.insight_panel(id.clone(), request.clone(), *workspace, cx)),
            );
        let panel = col()
            .w(px(460.))
            .max_w_full()
            .flex_none()
            .h_full()
            .bg(rgb(BG))
            .border_l_1()
            .border_color(rgb(LINE))
            .child(head)
            .child(body);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .id("outside-summary")
                    .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
            )
            .child(motion::summary_drawer(panel))
    }
    pub(super) fn failure_panel(&self, f: Failure, cx: &mut Context<Self>) -> Div {
        let id = match &f {
            Failure::Job { repo, id, .. } => format!("failure-{repo}-{id}"),
            Failure::Pull {
                item,
                runs,
                updated,
            } => format!("failure-{}-{runs:?}-{updated}", key(item)),
        };
        let local =
            self.insight_button(format!("local-{id}"), Request::Local(f.clone()), false, cx);
        let Failure::Pull { item, .. } = &f else {
            return col().gap(px(6.)).child(local).child(self.insight_button(
                id,
                Request::Failure(f),
                false,
                cx,
            ));
        };
        let url = text(item, "url").to_owned();
        let name = format!("{} #{}", repo(item), number(item));
        let key = format!("chat-{id}");
        let loading = self.insights.pending.contains(&key);
        row()
            .gap(px(8.))
            .flex_wrap()
            .child(local)
            .child(self.insight_button(id, Request::Failure(f.clone()), false, cx))
            .child(
                pending_button("Open in chat", loading)
                    .id(gpui::SharedString::from(key.clone()))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let Some(api) = b.api.clone() else { return };
                        if !b.insights.pending.insert(key.clone()) {
                            return;
                        }
                        let (url, name) = (url.clone(), name.clone());
                        let backend = api.clone();
                        let request = f.clone();
                        let key = key.clone();
                        let task =
                            cx.background_spawn(async move { failure_logs(&backend, &request) });
                        cx.spawn(async move |this, cx| {
                            let result = task.await;
                            let _ = this.update(cx, |b, cx| {
                                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                                    return;
                                }
                                b.insights.pending.remove(&key);
                                match result {
                                    Ok(logs) => b.open_log_chat(url, name, logs),
                                    Err(e) => b.error = Some(e),
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                        cx.notify();
                    })),
            )
    }
    fn insight_panel(
        &self,
        id: String,
        request: Request,
        workspace: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let report = self.insights.results.get(&id);
        let busy = self.insights.pending.contains(&id);
        let summary = matches!(request, Request::Summary(_));
        if busy {
            return row().gap(px(10.)).child(Refresh::loading(16.)).child(label(
                if summary {
                    "Generating summary …"
                } else {
                    "Analyzing failure …"
                },
                MUTED,
                13.,
            ));
        }
        let run = id.clone();
        let action = std::rc::Rc::new(request);
        let display = action.clone();
        let refresh = ghost()
            .id("refresh-insight")
            .w(px(BUTTON_HEIGHT))
            .px_0()
            .justify_center()
            .child(icon("refresh", MUTED))
            .side_tip("refresh-insight", self, cx, || {
                tooltip_label("Regenerate", FG)
            })
            .on_click(
                cx.listener(move |b, _, _, cx| b.start_insight(run.clone(), (*action).clone(), cx)),
            );
        let panel = col()
            .flex_none()
            .gap(px(8.))
            .child(row().justify_end().child(refresh));
        match report {
            None => panel,
            Some(Err(e)) => panel.child(error_notice(*e)),
            Some(Ok(report)) => {
                let mut content = col().flex_none().gap(px(6.)).child(self.markdown_box(
                    &id,
                    &report.body,
                    None,
                    usize::MAX,
                    cx,
                ));
                if summary {
                    if !report.focus.is_empty() {
                        content = content.child(label(
                            if workspace {
                                "Guided review · Select a file"
                            } else {
                                "Start guided review · Select a file"
                            },
                            MUTED,
                            12.,
                        ));
                    }
                    for (i, path) in report.focus.iter().enumerate() {
                        let target = path.clone();
                        let pull = display.clone();
                        content = content.child(
                            label(format!("{}  ·  {}", i + 1, path), self.accent.light, 13.)
                                .truncate()
                                .id(gpui::SharedString::from(format!("focus-{id}-{i}")))
                                .when(!workspace, |el| {
                                    let pull = pull.clone();
                                    let target = target.clone();
                                    el.on_middle(cx, move |b, cx| {
                                        if let Request::Summary(item) = pull.as_ref() {
                                            b.open_review_at(
                                                item.clone(),
                                                TabMode::Background,
                                                Some(target.clone()),
                                                cx,
                                            )
                                        }
                                    })
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.panel.clear();
                                    if !workspace && let Request::Summary(item) = pull.as_ref() {
                                        b.open_review(item.clone(), TabMode::Foreground, cx);
                                    }
                                    let state = b.tabs.review_mut();
                                    if !state.note.trim().is_empty() {
                                        state.warning = Some("Finish your inline comment first.");
                                    } else if state.loaded {
                                        state.focus_file(&target);
                                    } else {
                                        state.jump = Some(target.clone());
                                    }
                                    cx.notify()
                                })),
                        );
                    }
                }
                panel.child(content)
            }
        }
    }
}
