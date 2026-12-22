mod control;
mod dispatch;
use super::*;
pub(super) use control::{Cancel, job_id, pull_blocker, run_states};
pub(super) use dispatch::Dispatch;
use jiff::{Timestamp, Zoned, civil::Date};

// A timeline in display order. GitHub's jobs endpoint doesn't expose dependencies.
fn job_connector(id: u64, running: bool, reduce: bool) -> Div {
    use gpui::{Animation, AnimationExt, relative};
    div()
        .absolute()
        .left(px(16.))
        .top(px(26.))
        .bottom_0()
        .w(px(2.))
        .overflow_hidden()
        .bg(if running {
            tinted(GOLD, 0x55)
        } else {
            rgb(CONTROL_LINE)
        })
        .when(running && !reduce, |rail| {
            rail.child(
                div()
                    .absolute()
                    .w_full()
                    .h(relative(0.42))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(tinted(GOLD, 0), 0.),
                        gpui::linear_color_stop(rgb(GOLD), 1.),
                    ))
                    .with_animation(
                        ("job-flow", id as usize),
                        Animation::new(std::time::Duration::from_millis(1300))
                            .repeat()
                            .with_max_fps(24.),
                        |el, t| el.top(relative(1.42 * t - 0.42)),
                    ),
            )
        })
}

fn workflow_approval(run: &V) -> bool {
    run["status"] == "action_required" || run["conclusion"] == "action_required"
}

pub(super) fn candidate(run: &V) -> bool {
    workflow_approval(run) || run["status"] == "waiting"
}

fn deployments(run: &V) -> impl Iterator<Item = &V> {
    nodes(&run["pending_deployments"])
        .iter()
        .filter(|d| d["current_user_can_approve"] == true || !nodes(&d["reviewers"]).is_empty())
}

pub(super) fn needs_approval(run: &V) -> bool {
    workflow_approval(run) || deployments(run).next().is_some()
}

pub(super) fn matches_pull(run: &V, item: &V) -> bool {
    pr(item)
        && !text(item, "headRefOid").is_empty()
        && run["head_sha"] == item["headRefOid"]
        && text(&run["repository"], "full_name").eq_ignore_ascii_case(repo(item))
        && needs_approval(run)
}

pub(super) fn warning() -> Div {
    label("!", 0x201500, 12.)
        .font_weight(FontWeight::BOLD)
        .size(px(16.))
        .line_height(px(16.))
        .text_center()
        .rounded_full()
        .bg(rgb(GOLD))
}

fn approval_request(repo: &str, id: u64, environment: Option<u64>) -> (String, V) {
    let path = format!("/repos/{repo}/actions/runs/{id}");
    match environment {
        Some(env) => (
            format!("{path}/pending_deployments"),
            json!({"environment_ids":[env],"state":"approved","comment":"Approved via Diffy"}),
        ),
        None => (format!("{path}/approve"), json!({})),
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum RunStatus {
    Running,
    Failed,
    Successful,
    Waiting,
}

fn run_status(run: &V) -> Option<RunStatus> {
    if needs_approval(run) {
        return Some(RunStatus::Waiting);
    }
    match text(run, "status") {
        "in_progress" => Some(RunStatus::Running),
        "completed" if color(run) == RED => Some(RunStatus::Failed),
        "completed" if run["conclusion"] == "success" => Some(RunStatus::Successful),
        "queued" | "requested" | "waiting" | "pending" => Some(RunStatus::Waiting),
        // Cancelled, skipped and neutral runs belong only under All.
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Jobs {
    pub(super) filter: Option<RunStatus>,
    pub(super) run: Option<u64>,
    generation: usize,
    version: String,
    list: Option<Result<Vec<V>>>,
    expanded: HashSet<u64>,
    logs: HashMap<u64, Result<String>>,
    pending: HashSet<u64>,
    busy: HashSet<u64>,
    /// Accepted commands by run; true for a cancellation.
    sent: HashMap<(u64, bool), std::time::Instant>,
    pub(super) approved: HashSet<u64>,
}

pub(super) fn color(v: &V) -> u32 {
    match text(v, "conclusion") {
        "success" => GREEN,
        "failure" | "timed_out" | "startup_failure" | "action_required" => RED,
        "" if v["status"] != "completed" => GOLD,
        _ => DIM,
    }
}
pub(super) fn fetch_jobs(api: &api::Backend, source: &str, id: u64) -> Result<Vec<V>> {
    let mut jobs = vec![];
    for page in 1..=30 {
        let data = api.json(
            &format!("/repos/{source}/actions/runs/{id}/jobs?per_page=100&page={page}"),
            None,
        )?;
        let batch = data["jobs"].as_array().ok_or("Could not load jobs.")?;
        jobs.extend_from_slice(batch);
        if batch.len() < 100 {
            break;
        }
    }
    Ok::<_, &'static str>(jobs)
}
fn job_entries(jobs: &[V]) -> Vec<pipeline::Entry> {
    let mut sorted: Vec<_> = jobs.iter().collect();
    sorted.sort_by_key(|job| pipeline::order(color(job)));
    let mut rows = vec![];
    for job in sorted {
        rows.push(pipeline::Entry::new(
            text(job, "name").to_owned(),
            color(job),
            false,
        ));
        for step in nodes(&job["steps"]) {
            rows.push(pipeline::Entry::new(
                text(step, "name").to_owned(),
                color(step),
                true,
            ));
        }
    }
    rows
}
impl Board {
    fn run_dot(
        &self,
        repo: &str,
        id: u64,
        tint: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let weak = cx.weak_entity();
        let repo = repo.to_owned();
        pipeline::indicator(tint, "run-pipeline").hoverable_tooltip(move |_, cx| {
            let Some(board) = weak.upgrade() else {
                return pipeline::unavailable(cx);
            };
            let b = board.read(cx);
            let Some(api) = b.api.clone() else {
                return pipeline::unavailable(cx);
            };
            let cached = if b.jobs.run == Some(id) {
                b.jobs
                    .list
                    .as_ref()
                    .and_then(|res| res.as_ref().ok())
                    .map(|jobs| job_entries(jobs))
            } else {
                None
            };
            let repo = repo.clone();
            cx.new(|cx: &mut Context<pipeline::Tip>| {
                if let Some(rows) = cached {
                    return pipeline::Tip {
                        entries: Some(Ok(rows)),
                        ..Default::default()
                    };
                }
                let task = cx.background_spawn(async move {
                    fetch_jobs(&api, &repo, id).map(|jobs| job_entries(&jobs))
                });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |tip, cx| {
                        tip.entries = Some(result);
                        cx.notify()
                    });
                })
                .detach();
                pipeline::Tip::default()
            })
            .into()
        })
    }
}
fn duration(seconds: i64) -> String {
    let s = seconds.max(0);
    if s < 60 {
        format!("{s} s")
    } else {
        format!("{}:{:02} min", s / 60, s % 60)
    }
}
fn elapsed(v: &V, run: bool) -> String {
    let start = text(v, if run { "run_started_at" } else { "started_at" }).parse::<Timestamp>();
    let Ok(start) = start else {
        return String::new();
    };
    let end = if v["status"] == "completed" {
        let Ok(t) = text(v, if run { "updated_at" } else { "completed_at" }).parse::<Timestamp>()
        else {
            return String::new();
        };
        t
    } else {
        Timestamp::now()
    };
    duration(end.as_second() - start.as_second())
}
fn run_seconds(v: &V) -> Option<i64> {
    let start = text(v, "run_started_at").parse::<Timestamp>().ok()?;
    let end = if v["status"] == "completed" {
        text(v, "updated_at").parse::<Timestamp>().ok()?
    } else {
        Timestamp::now()
    };
    Some(end.as_second() - start.as_second())
}
/// Median duration of the earlier successful runs of the same workflow in the same repository.
fn estimate(runs: &[V], run: &V) -> Option<i64> {
    let mut done: Vec<i64> = runs
        .iter()
        .filter(|r| {
            r["conclusion"] == "success"
                && r["workflow_id"] == run["workflow_id"]
                && r["repository"]["full_name"] == run["repository"]["full_name"]
        })
        .filter_map(run_seconds)
        .filter(|s| *s > 0)
        .collect();
    if done.is_empty() {
        return None;
    }
    done.sort_unstable();
    Some(done[done.len() / 2])
}
/// "~1:40 min left" until the estimate is reached, then how far past it the run is.
fn remaining(elapsed: i64, estimate: i64) -> (String, bool) {
    let left = estimate - elapsed;
    if left >= 1 {
        (format!("~{} left", duration(left)), false)
    } else {
        (
            format!("{} over ~{}", duration(-left), duration(estimate)),
            true,
        )
    }
}
/// Yellow bar along the bottom edge that fills up over the estimated duration.
/// Past the estimate it stays full and pulses; without an estimate a segment slides.
fn estimate_bar(
    id: u64,
    start: Option<Timestamp>,
    estimate: Option<i64>,
    reduce: bool,
) -> impl IntoElement {
    use gpui::{Animation, AnimationExt, relative};
    let fill = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .rounded_full()
        .bg(rgb(GOLD));
    let fill = match (start, estimate) {
        (Some(start), Some(total)) if reduce && total > 0 => {
            let ratio = (Timestamp::now().as_second() - start.as_second()) as f32 / total as f32;
            fill.w(relative(ratio.clamp(0., 1.))).into_any_element()
        }
        _ if reduce => fill.w_full().opacity(0.35).into_any_element(),
        (Some(start), Some(total)) if total > 0 => fill
            .with_animation(
                ("estimate", id as usize),
                Animation::new(std::time::Duration::from_millis(1600))
                    .repeat()
                    .with_max_fps(24.),
                move |el, t| {
                    let ratio = (Timestamp::now().as_millisecond() - start.as_millisecond()) as f32
                        / (total as f32 * 1000.);
                    if ratio >= 1. {
                        el.w_full()
                            .opacity(0.65 + 0.35 * (t * std::f32::consts::TAU).cos())
                    } else {
                        el.w(relative(ratio.max(0.))).overflow_hidden().child(
                            div()
                                .absolute()
                                .h_full()
                                .w(relative(0.35))
                                .left(relative(1.35 * t - 0.35))
                                .rounded_full()
                                .bg(gpui::rgba(0xffffff55)),
                        )
                    }
                },
            )
            .into_any_element(),
        _ => fill
            .w(relative(0.3))
            .with_animation(
                ("estimate", id as usize),
                Animation::new(std::time::Duration::from_millis(1400))
                    .repeat()
                    .with_max_fps(30.),
                |el, t| {
                    let eased = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
                    el.left(relative(-0.3 + 1.3 * eased))
                },
            )
            .into_any_element(),
    };
    // Inset from the sides and rounded, so it stays inside the card's rounded corners.
    div()
        .absolute()
        .left(px(CARD_RADIUS))
        .right(px(CARD_RADIUS))
        .bottom_0()
        .h(px(3.))
        .rounded_full()
        .overflow_hidden()
        .bg(tinted(GOLD, 0x2e))
        .child(fill)
}
fn day(date: Date, today: Date) -> String {
    if date == today {
        return "Today".into();
    }
    if today.yesterday().ok() == Some(date) {
        return "Yesterday".into();
    }
    let weekdays = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}, {} {}",
        weekdays[date.weekday().to_monday_zero_offset() as usize],
        months[date.month() as usize - 1],
        date.day()
    )
}
fn event(raw: &str) -> &str {
    match raw {
        "push" => "Push",
        "pull_request" | "pull_request_target" => "Pull Request",
        "schedule" => "Schedule",
        "workflow_dispatch" => "Manual",
        "release" => "Release",
        "merge_group" => "Merge Queue",
        "workflow_run" => "Workflow",
        _ => raw,
    }
}
fn excerpt(raw: &str) -> String {
    let lines: Vec<_> = raw
        .lines()
        .map(|s| {
            s.split_once(' ')
                .filter(|(ts, _)| ts.ends_with('Z') && ts.contains('T'))
                .map_or(s, |(_, l)| l)
        })
        .collect();
    let last = lines
        .iter()
        .rposition(|l| l.contains("##[error]") || l.contains(" (failed)"))
        .map_or(lines.len(), |i| i + 1);
    lines[last.saturating_sub(24)..last]
        .iter()
        .map(|s| s.chars().take(500).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
impl Board {
    pub(super) fn toggle_run(&mut self, id: u64, cx: &mut Context<Self>) {
        self.jobs.run = if self.jobs.run == Some(id) {
            None
        } else {
            Some(id)
        };
        self.jobs.version.clear();
        self.jobs.list = None;
        self.jobs.expanded.clear();
        self.jobs.logs.clear();
        self.jobs.pending.clear();
        self.sync_jobs(cx);
        cx.notify()
    }
    pub(super) fn sync_jobs(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.jobs.run else { return };
        let Some(r) = self.runs.iter().find(|r| r["id"] == id) else {
            self.jobs.run = None;
            return;
        };
        let Some(api) = self.api.clone() else { return };
        let version = format!(
            "{}:{}:{}",
            r["run_attempt"],
            text(r, "status"),
            text(r, "updated_at")
        );
        if self.jobs.version == version
            && r["status"] == "completed"
            && matches!(self.jobs.list, Some(Ok(_)))
        {
            return;
        }
        self.jobs.version = version;
        let repo = text(&r["repository"], "full_name").to_string();
        self.jobs.generation += 1;
        let generation = self.jobs.generation;
        let source = repo.clone();
        let task = cx.background_spawn(async move { fetch_jobs(&api, &source, id) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.jobs.run != Some(id) || b.jobs.generation != generation {
                    return;
                }
                let mut logs = vec![];
                if let Ok(rows) = &result {
                    if !matches!(b.jobs.list, Some(Ok(_))) {
                        let failed = rows.iter().find(|v| color(v) == RED);
                        for job in rows {
                            if failed
                                .map_or(job["status"] == "in_progress", |f| f["id"] == job["id"])
                                && let Some(n) = job["id"].as_u64()
                            {
                                b.jobs.expanded.insert(n);
                            }
                        }
                    }
                    logs = rows
                        .iter()
                        .filter(|j| color(j) == RED)
                        .filter_map(|j| j["id"].as_u64())
                        .filter(|n| b.jobs.expanded.contains(n))
                        .collect()
                }
                b.jobs.list = Some(result);
                for job in logs {
                    b.fetch_log(repo.clone(), job, cx)
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn fetch_log(&mut self, repo: String, job: u64, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if self.jobs.logs.contains_key(&job) || !self.jobs.pending.insert(job) {
            return;
        }
        let run = self.jobs.run;
        let task = cx.background_spawn(async move { api.job_log(&repo, job).map(|s| excerpt(&s)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.jobs.run == run {
                    b.jobs.pending.remove(&job);
                    b.jobs.logs.insert(job, result);
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn run_details(&self, repo: &str, cx: &mut Context<Self>) -> Div {
        let run = self.runs.iter().find(|r| self.jobs.run == r["id"].as_u64());
        let body = col()
            .p(px(14.))
            .gap(px(10.))
            .flex_none()
            .children(run.and_then(|r| self.run_controls(r, cx)));
        let restart = run
            .filter(|r| {
                r["status"] == "completed" && !workflow_approval(r) && !self.feed.read_only(repo)
            })
            .and_then(|r| r["id"].as_u64());
        let jobs = match &self.jobs.list {
            None => {
                return body.child(motion::loading(
                    card()
                        .p(px(12.))
                        .gap(px(18.))
                        .child(bone(180., 12.))
                        .child(bone(120., 12.)),
                ));
            }
            Some(Err(e)) => {
                return body.child(retry_row("retry-jobs", *e, cx, |b, cx| {
                    b.jobs.list = None;
                    b.sync_jobs(cx)
                }));
            }
            Some(Ok(v)) if v.is_empty() => {
                return body.child(label("No jobs yet.", MUTED, 13.));
            }
            Some(Ok(v)) => v,
        };
        let mut list = card();
        let failures: Vec<_> = jobs.iter().filter(|j| color(j) == RED).collect();
        if !failures.is_empty() {
            let failed = failures.len();
            let title = if failed == 1 {
                "1 failed job".to_string()
            } else {
                format!("{failed} failed jobs")
            };
            let mut summary = col()
                .gap(px(5.))
                .p(px(12.))
                .bg(tinted(RED, 0x0d))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(label(title, RED, 13.).font_weight(FontWeight::SEMIBOLD));
            for (idx, job) in failures.into_iter().take(3).enumerate() {
                let name = text(job, "name");
                let source = nodes(&job["steps"]).iter().find(|step| color(step) == RED);
                let desc = match source {
                    Some(step) => format!("{name}  ·  {}", text(step, "name")),
                    None => name.to_owned(),
                };
                let url = text(job, "html_url").to_owned();
                summary = summary.child(
                    row()
                        .gap(px(8.))
                        .child(label(desc, FG, 12.).min_w_0().flex_1().truncate())
                        .when(!url.is_empty(), |el| {
                            el.child(
                                row()
                                    .id(("failure-link", idx))
                                    .gap(px(4.))
                                    .cursor_pointer()
                                    .rounded(px(SMALL_RADIUS))
                                    .px(px(6.))
                                    .hover(|style| style.bg(rgb(HOVER)))
                                    .child(label("View log", self.accent.light, 12.))
                                    .child(icon("open-external", self.accent.light).size(px(12.)))
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                            )
                        }),
                );
            }
            if failed > 3 {
                summary = summary.child(label(
                    format!("{} more in the job list", failed - 3),
                    MUTED,
                    12.,
                ));
            }
            list = list.child(summary);
        }
        for (i, job) in jobs.iter().enumerate() {
            let Some(id) = job["id"].as_u64() else {
                continue;
            };
            let open = self.jobs.expanded.contains(&id);
            let tint = color(job);
            let repo = repo.to_string();
            let job_repo = repo.clone();
            let url = text(job, "html_url").to_string();
            let head = focus::reachable(row())
                .h(px(38.))
                .gap(px(CONTROL_GAP))
                .px(px(10.))
                .id(("job", i))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(SURFACE)))
                .child(
                    row()
                        .size(px(14.))
                        .flex_none()
                        .justify_center()
                        .rounded_full()
                        .bg(tinted(tint, 0x24))
                        .child(dot(tint)),
                )
                .child(motion::chevron(open, DIM))
                .child(
                    label(text(job, "name").to_owned(), FG, 13.)
                        .font_weight(FontWeight::MEDIUM)
                        .flex_1()
                        .truncate(),
                )
                .child(label(elapsed(job, false), MUTED, 12.))
                .when_some(restart, |el, run| {
                    el.child(self.job_button(&job_repo, run, id, None, cx))
                })
                .child(
                    focus::reachable(label("Log", MUTED, 12.))
                        .rounded(px(SMALL_RADIUS))
                        .ml(px(4.))
                        .id(("job-link", i))
                        .hover(|s| s.text_color(rgb(FG)))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cx.open_url(&url)
                        }),
                )
                .on_click(cx.listener(move |b, _, _, cx| {
                    if !b.jobs.expanded.remove(&id) {
                        b.jobs.expanded.insert(id);
                        if tint == RED {
                            b.fetch_log(repo.clone(), id, cx)
                        }
                    }
                    cx.notify()
                }));
            let running = job["status"] == "in_progress";
            let reduce = cx.reduce_motion();
            let mut block = col()
                .relative()
                .flex_none()
                .when(i > 0, |el| el.border_t_1().border_color(rgb(LINE)))
                .child(head)
                .when(i > 0, |el| {
                    let live = running || jobs[i - 1]["status"] == "in_progress";
                    el.child(
                        div()
                            .absolute()
                            .left(px(16.))
                            .top(px(-1.))
                            .h(px(13.))
                            .w(px(2.))
                            .bg(if live {
                                tinted(GOLD, 0x55)
                            } else {
                                rgb(CONTROL_LINE)
                            }),
                    )
                })
                .when(i + 1 < jobs.len(), |el| {
                    let live = running || jobs[i + 1]["status"] == "in_progress";
                    el.child(job_connector(id, live, reduce))
                });
            if open {
                let mut steps = col().pl(px(30.)).pr(px(10.)).pb(px(10.));
                let timeline = nodes(&job["steps"]);
                for (idx, s) in timeline.iter().enumerate() {
                    steps = steps.child(
                        row()
                            .gap(px(CONTROL_GAP))
                            .h(px(24.))
                            .child(
                                row()
                                    .w(px(14.))
                                    .h_full()
                                    .relative()
                                    .justify_center()
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .w(px(1.))
                                            .h(px(if idx + 1 == timeline.len() {
                                                12.
                                            } else {
                                                24.
                                            }))
                                            .bg(rgb(CONTROL_LINE)),
                                    )
                                    .child(dot(color(s)).size(px(7.))),
                            )
                            .child(
                                label(
                                    text(s, "name").to_owned(),
                                    if color(s) == RED { RED } else { MUTED },
                                    12.,
                                )
                                .flex_1()
                                .truncate(),
                            )
                            .child(label(elapsed(s, false), DIM, 12.)),
                    );
                }
                if tint == RED {
                    if let Some(run) = self.runs.iter().find(|r| self.jobs.run == r["id"].as_u64())
                    {
                        steps = steps.child(self.failure_panel(
                            insights::Failure::Job {
                                repo: job_repo.clone(),
                                id,
                                name: text(job, "name").to_owned(),
                                run: run.clone(),
                            },
                            cx,
                        ));
                    }
                    let log = match self.jobs.logs.get(&id) {
                        Some(Ok(s)) => s.as_str(),
                        Some(Err(e)) => {
                            let name = job_repo;
                            steps = steps.child(retry_row("retry-log", *e, cx, move |b, cx| {
                                b.jobs.logs.remove(&id);
                                b.fetch_log(name.clone(), id, cx);
                            }));
                            list = list.child(block.child(div().id(("steps", i)).child(steps)));
                            continue;
                        }
                        None => {
                            steps = steps.child(motion::loading(
                                col()
                                    .gap(px(8.))
                                    .py(px(12.))
                                    .child(bone(180., 10.))
                                    .child(bone(130., 10.))
                                    .child(bone(160., 10.)),
                            ));
                            list = list.child(block.child(div().id(("steps", i)).child(steps)));
                            continue;
                        }
                    };
                    let has_log = !log.trim().is_empty();
                    if has_log {
                        let logs = log.to_owned();
                        let name = format!("{} · {}", job_repo, text(job, "name"));
                        let link = text(job, "html_url").to_owned();
                        steps = steps.child(
                            row().child(
                                button("Open in chat")
                                    .id(("chat-log", i))
                                    .on_drag(
                                        chat::flow::Source::Logs(
                                            name.clone(),
                                            Arc::new(logs.clone()),
                                        ),
                                        chat::flow::drag,
                                    )
                                    .on_click(cx.listener(move |b, _, _, cx| {
                                        b.open_log_chat(link.clone(), name.clone(), logs.clone());
                                        cx.notify();
                                    })),
                            ),
                        );
                    }
                    steps = steps.child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id(("job-log", i))
                                    .overflow_scroll()
                                    .max_h(px(240.))
                                    .bg(rgb(0x191011))
                                    .rounded(px(BUTTON_RADIUS))
                                    .p(px(10.))
                                    .pr(px(40.))
                                    .font_family("Geist Mono")
                                    .child(label(
                                        if has_log {
                                            log.to_string()
                                        } else {
                                            "No log output.".into()
                                        },
                                        FG,
                                        12.,
                                    )),
                            )
                            .when(has_log, |el| {
                                el.child(
                                    self.copy_button(
                                        format!("log-{id}"),
                                        log.to_string(),
                                        ("copy-log", i),
                                        cx,
                                    )
                                    .absolute()
                                    .top(px(6.))
                                    .right(px(6.)),
                                )
                            }),
                    );
                }
                block = block.child(div().id(("steps", i)).child(motion::reveal(steps)))
            }
            list = list.child(block);
        }
        body.child(list)
    }
    fn run_command(&mut self, id: u64, path: String, body: V, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if !self.jobs.busy.insert(id) {
            return;
        }
        cx.notify();
        let owner = api.clone();
        let approval = path.ends_with("/approve") || path.ends_with("/pending_deployments");
        let task = cx.background_spawn(async move { api.json(&path, Some(body)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                b.jobs.busy.remove(&id);
                if approval && result.is_ok() {
                    // A refresh may still be returning the pre-approval run.
                    b.jobs.approved.insert(id);
                }
                b.error = result.err();
                b.load_runs(cx);
                cx.notify()
            });
        })
        .detach();
    }

    fn approval_panel(&self, run: &V, id: u64, cx: &mut Context<Self>) -> Div {
        let repo = text(&run["repository"], "full_name");
        let busy = self.jobs.busy.contains(&id) || self.jobs.approved.contains(&id);
        let approve = |environment: Option<u64>, cx: &mut Context<Self>| {
            let (path, body) = approval_request(repo, id, environment);
            submit(
                if busy {
                    "Please wait…"
                } else if environment.is_some() {
                    "Approve deployment"
                } else {
                    "Approve and run"
                },
                self.accent,
                busy,
            )
            .h(px(38.))
            .px(px(20.))
            .text_size(px(14.))
            .id(gpui::SharedString::from(format!(
                "approve-{id}-{environment:?}"
            )))
            .on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                if !busy {
                    b.run_command(id, path.clone(), body.clone(), cx);
                }
            }))
        };
        let mut panel = col().bg(tinted(GOLD, 0x10)).gap(px(8.)).p(px(INSET));
        if workflow_approval(run) {
            let actor = text(&run["actor"], "login");
            let sha: String = text(run, "head_sha").chars().take(7).collect();
            panel = panel.child(
                row()
                    .gap(px(10.))
                    .child(warning())
                    .child(
                        label(
                            format!("Review code before running · @{actor} · {sha}"),
                            FG,
                            13.,
                        )
                        .flex_1()
                        .truncate(),
                    )
                    .child(approve(None, cx)),
            );
        }
        for d in deployments(run) {
            let env = &d["environment"];
            let mut line = row().gap(px(10.)).child(warning()).child(
                label(format!("Deploy to {}", text(env, "name")), FG, 13.)
                    .flex_1()
                    .truncate(),
            );
            if d["current_user_can_approve"] == true
                && let Some(env_id) = env["id"].as_u64()
            {
                line = line.child(approve(Some(env_id), cx));
            } else {
                line = line.child(label("Waiting for another reviewer", MUTED, 13.));
            }
            panel = panel.child(line);
        }
        panel
    }

    fn run_filters(&self, total: usize, counts: [usize; 4], cx: &mut Context<Self>) -> Div {
        use RunStatus::*;
        let mut filters = row().flex_wrap().gap(px(5.));
        for (index, (status, name, tint)) in [
            (None, "All", FG),
            (Some(Running), "Running", self.accent.light),
            (Some(Failed), "Failed", RED),
            (Some(Successful), "Successful", GREEN),
            (Some(Waiting), "Waiting", GOLD),
        ]
        .into_iter()
        .enumerate()
        {
            let active = self.jobs.filter == status;
            let count = status.map_or(total, |s| counts[s as usize]);
            filters = filters.child(
                page_filter(name, active, self.accent)
                    .id(("run-filter", index))
                    .child(motion::count(
                        count,
                        if count > 0 { tint } else { MUTED },
                        if active { BG } else { ACTIVE },
                    ))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.jobs.filter = status;
                        cx.notify();
                    })),
            );
        }
        filters
    }

    pub(super) fn actions(&self, cx: &mut Context<Self>) -> Div {
        let now = Zoned::now();
        let mut groups = BTreeMap::new();
        let mut counts = [0usize; 4];
        let mut total = 0;
        for run in &self.runs {
            if run["id"].as_u64().is_none() {
                continue;
            }
            let Ok(t) = text(run, "run_started_at")
                .parse::<Timestamp>()
                .or_else(|_| text(run, "updated_at").parse::<Timestamp>())
                .or_else(|_| text(run, "created_at").parse::<Timestamp>())
            else {
                continue;
            };
            let status = run_status(run);
            total += 1;
            if let Some(value) = status {
                counts[value as usize] += 1;
            }
            if self.jobs.filter.is_some() && self.jobs.filter != status {
                continue;
            }
            let date = t.to_zoned(now.time_zone().clone()).date();
            groups
                .entry((
                    !needs_approval(run),
                    run["status"] == "completed" && !needs_approval(run),
                    std::cmp::Reverse(if needs_approval(run) || run["status"] != "completed" {
                        now.date()
                    } else {
                        date
                    }),
                ))
                .or_insert_with(Vec::new)
                .push(run);
        }
        let no_matches = groups.is_empty() && self.jobs.filter.is_some();
        let mut area = col().gap(px(16.)).child(
            self.feed_header(cx)
                .child(self.run_filters(total, counts, cx)),
        );
        for (index, ((ordinary, done, std::cmp::Reverse(date)), runs)) in
            groups.into_iter().enumerate()
        {
            let title = if !ordinary {
                "Approval required".into()
            } else if done {
                day(date, now.date())
            } else if runs.iter().all(|r| r["status"] == "in_progress") {
                "Running".into()
            } else if runs.iter().any(|r| r["status"] == "in_progress") {
                "Running & waiting".into()
            } else {
                "Waiting".into()
            };
            let head = section_title(title, runs.len())
                .when(!ordinary, |el| el.child(warning()))
                .when(
                    ordinary && runs.iter().any(|r| r["status"] == "in_progress"),
                    |el| el.child(Refresh::loading(13.)),
                );
            let mut list = card();
            for (i, r) in runs.iter().enumerate() {
                let Some(id) = r["id"].as_u64() else { continue };
                let repo = text(&r["repository"], "full_name");
                let open = self.jobs.run == Some(id);
                let url = text(r, "html_url").to_string();
                let workflow = text(r, "name");
                let mut title = text(r, "display_title").to_owned();
                if title.is_empty() {
                    title = workflow.to_owned();
                }
                let show_workflow = !workflow.is_empty() && workflow != title;
                if let Some(attempt) = r["run_attempt"].as_u64()
                    && attempt > 1
                {
                    title.push_str(&format!(" · Attempt {attempt}"))
                }
                let branch = text(r, "head_branch");
                let end = text(r, "updated_at");
                let finished = end
                    .parse::<Timestamp>()
                    .ok()
                    .map(|t| t.to_zoned(now.time_zone().clone()))
                    .map(|t| {
                        if t.date() == now.date() {
                            notifications::ago(end)
                        } else {
                            format!("{:02}:{:02}", t.hour(), t.minute())
                        }
                    })
                    .unwrap_or_default();
                let duration = elapsed(r, true);
                let running = r["status"] == "in_progress";
                let started = text(r, "run_started_at").parse::<Timestamp>().ok();
                let guess = if running {
                    estimate(&self.runs, r)
                } else {
                    None
                };
                let left = guess
                    .zip(run_seconds(r))
                    .map(|(total, now)| remaining(now, total));
                let timing = if !ordinary {
                    "Approval required".to_string()
                } else if done {
                    duration
                } else if run_status(r) == Some(RunStatus::Waiting) {
                    "waiting".to_string()
                } else {
                    format!("running for {duration}")
                };
                let mut controls = row()
                    .w(px(if self.compact { 76. } else { 96. }))
                    .justify_end();
                if !workflow_approval(r)
                    && !self.feed.read_only(repo)
                    && (!done || color(r) == RED || r["conclusion"] == "cancelled")
                {
                    let busy = self.jobs.blocked(id, !done);
                    let (repo, name) = (repo.to_owned(), title.clone());
                    controls = controls.child(
                        pending_button(if done { "Restart" } else { "Cancel" }, busy)
                            .id("run-command")
                            .text_color(rgb(if done { self.accent.light } else { RED }))
                            .border_color(rgb(if done { self.accent.dark } else { CONTROL_LINE }))
                            .when(done, |el| el.bg(rgb(self.accent.dark)))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                cx.stop_propagation();
                                if busy {
                                } else if done {
                                    b.control_runs(
                                        &repo,
                                        vec![(id, control::Command::Restart)],
                                        None,
                                        cx,
                                    )
                                } else {
                                    b.confirm_cancel(&repo, vec![id], name.clone(), None, cx)
                                }
                            })),
                    );
                }
                let header = focus::reachable(row())
                    .id(gpui::SharedString::from(format!("run-{id}")))
                    .when(!url.is_empty(), |el| {
                        el.on_drag(chat::flow::Source::Link(url.clone()), chat::flow::drag)
                    })
                    .relative()
                    .h(px(60.))
                    .px(px(INSET))
                    .gap(px(GROUP_GAP))
                    .cursor_pointer()
                    .when(open, |el| el.bg(rgb(HOVER)))
                    .when(self.panel.is_empty(), |el| {
                        el.child(self.hover.spot(open, self.accent))
                    })
                    .on_mouse_move(cx.listener(|_, _, _, cx| cx.notify()))
                    .on_hover(|_, w, _| w.refresh())
                    .when(ordinary, |el| {
                        el.child(self.run_dot(repo, id, color(r), cx))
                    })
                    .when(!ordinary, |el| el.child(warning()))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .items_start()
                            .child(
                                row()
                                    .id("run-title")
                                    .max_w_full()
                                    .gap(px(CONTROL_GAP))
                                    .hover(|s| s.underline())
                                    .when(show_workflow, |el| {
                                        el.child(
                                            label(workflow.to_owned(), MUTED, TITLE)
                                                .max_w(gpui::relative(0.35))
                                                .truncate(),
                                        )
                                    })
                                    .child(
                                        label(title, FG, TITLE)
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate(),
                                    )
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        cx.open_url(&url)
                                    }),
                            )
                            .child(
                                row()
                                    .max_w_full()
                                    .gap(px(10.))
                                    .child(self.repo_link(repo, DIM, 12., cx))
                                    .when(!branch.is_empty(), |el| {
                                        el.child(
                                            label(branch.to_owned(), MUTED, 11.)
                                                .font_family("Geist Mono")
                                                .line_height(px(16.))
                                                .border_1()
                                                .border_color(rgb(LINE))
                                                .bg(rgb(SURFACE))
                                                .rounded(px(SMALL_RADIUS))
                                                .px(px(5.))
                                                .truncate(),
                                        )
                                    })
                                    .child(label(event(text(r, "event")).to_owned(), DIM, 12.)),
                            ),
                    )
                    .child(
                        col()
                            .items_end()
                            .child(label(timing, MUTED, 12.))
                            .when(done, |el| el.child(label(finished, DIM, 12.)))
                            .when_some(left, |el, (hint, over)| {
                                el.child(label(hint, if over { GOLD } else { DIM }, 12.))
                            }),
                    )
                    .when(running, |el| {
                        el.child(estimate_bar(id, started, guess, cx.reduce_motion()))
                    })
                    .child(controls)
                    .child(
                        row()
                            .w(px(24.))
                            .justify_center()
                            .child(motion::chevron(open, DIM)),
                    )
                    .on_click(cx.listener(move |b, _, _, cx| b.toggle_run(id, cx)));
                list = list.child(
                    col()
                        .flex_none()
                        .when(i > 0, |el| el.border_t_1().border_color(rgb(LINE)))
                        .child(header)
                        .when(!ordinary, |el| el.child(self.approval_panel(r, id, cx)))
                        .children(self.foldable(&format!("run-{id}"), open, || {
                            div().child(self.run_details(repo, cx))
                        })),
                );
            }
            area = area.child(motion::section(
                col().gap(px(CONTROL_GAP)).child(head).child(list),
                index,
            ))
        }
        if no_matches && !self.runs.is_empty() && !self.feed.loading {
            area = area.child(
                card()
                    .p(px(20.))
                    .items_center()
                    .gap(px(10.))
                    .child(label("No runs match this filter.", MUTED, 13.))
                    .child(
                        button("Show all runs")
                            .id("reset-runs")
                            .on_click(cx.listener(|b, _, _, cx| {
                                b.jobs.filter = None;
                                cx.notify()
                            })),
                    ),
            );
        }
        if self.runs.is_empty() && self.feed.complete() {
            area = area.child(
                col()
                    .mt(px(60.))
                    .items_center()
                    .gap(px(8.))
                    .child(motion::emblem("workflow", self.accent))
                    .child(heading("No recent workflow runs")),
            );
        }
        area
    }
}
#[test]
fn status_filters_separate_approvals_failures_and_cancelled_runs() {
    use RunStatus::*;
    for (status, conclusion, expected) in [
        ("completed", "success", Some(Successful)),
        ("completed", "failure", Some(Failed)),
        ("completed", "timed_out", Some(Failed)),
        ("completed", "action_required", Some(Waiting)),
        ("completed", "cancelled", None),
        ("completed", "skipped", None),
        ("queued", "", Some(Waiting)),
        ("waiting", "", Some(Waiting)),
        ("in_progress", "", Some(Running)),
    ] {
        assert_eq!(
            run_status(&json!({"status":status,"conclusion":conclusion})),
            expected
        );
    }
}

#[test]
fn approval_matches_only_current_pull_revision_in_same_repo() {
    let mut pull =
        json!({"__typename":"PullRequest","repository":{"nameWithOwner":"a/b"},"headRefOid":"abc"});
    let run = json!({"repository":{"full_name":"a/b"},"head_sha":"abc","status":"completed","conclusion":"action_required"});
    assert!(matches_pull(&run, &pull));
    pull["headRefOid"] = json!("def");
    assert!(!matches_pull(&run, &pull));
    pull["headRefOid"] = json!("abc");
    pull["repository"]["nameWithOwner"] = json!("c/d");
    assert!(!matches_pull(&run, &pull));
    assert_eq!(
        approval_request("a/b", 7, None).0,
        "/repos/a/b/actions/runs/7/approve"
    );
}

#[test]
fn deployment_approval_excludes_timers_and_targets_one_environment() {
    assert!(!needs_approval(&json!({"status":"queued"})));
    let run = json!({"status":"waiting","pending_deployments":[
        {"wait_timer":60,"reviewers":[],"current_user_can_approve":false},
        {"environment":{"id":12},"current_user_can_approve":true},
        {"environment":{"id":15},"reviewers":[{}],"current_user_can_approve":false}
    ]});
    assert_eq!(deployments(&run).count(), 2);
    assert!(!needs_approval(
        &json!({"status":"waiting","pending_deployments":[run["pending_deployments"][0]]})
    ));
    let (path, body) = approval_request("a/b", 7, Some(12));
    assert_eq!(path, "/repos/a/b/actions/runs/7/pending_deployments");
    assert_eq!(body["environment_ids"], json!([12]));
    assert_eq!(body["state"], "approved");
}

#[test]
fn action_step_timing() {
    assert_eq!(duration(0), "0 s");
    assert_eq!(duration(699), "11:39 min");
    assert_eq!(
        elapsed(
            &json!({"status":"completed","started_at":"2026-01-01T10:00:00Z","completed_at":"2026-01-01T10:01:05Z"}),
            false
        ),
        "1:05 min"
    );
    assert_eq!(excerpt("A\n##[error]bad\ncleanup"), "A\n##[error]bad");
    let run = |s: &str, e: &str, c: &str| json!({"workflow_id":1,"repository":{"full_name":"o/r"},"status":"completed","conclusion":c,"run_started_at":s,"updated_at":e});
    let runs = [
        run("2026-01-01T10:00:00Z", "2026-01-01T10:02:00Z", "success"),
        run("2026-01-01T11:00:00Z", "2026-01-01T11:03:00Z", "success"),
        run("2026-01-01T12:00:00Z", "2026-01-01T12:09:00Z", "success"),
        run("2026-01-01T13:00:00Z", "2026-01-01T13:30:00Z", "failure"),
    ];
    assert_eq!(
        estimate(
            &runs,
            &json!({"workflow_id":1,"repository":{"full_name":"o/r"}})
        ),
        Some(180)
    );
    assert_eq!(
        estimate(
            &runs,
            &json!({"workflow_id":2,"repository":{"full_name":"o/r"}})
        ),
        None
    );
    assert_eq!(remaining(80, 180), ("~1:40 min left".into(), false));
    assert_eq!(remaining(200, 180), ("20 s over ~3:00 min".into(), true));
}
