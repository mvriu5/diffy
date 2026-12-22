//! Restarting and cancelling workflow runs, for pull requests and the Actions page.
use super::*;
use std::time::Duration;

/// GitHub's lists lag behind a command, so it stays blocked for a moment.
const SETTLE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Command {
    Restart,
    RestartFailed,
    RestartJob(u64),
    Cancel,
}
impl Command {
    fn path(self, repo: &str, run: u64) -> String {
        let base = format!("/repos/{repo}/actions");
        match self {
            Self::Restart => format!("{base}/runs/{run}/rerun"),
            Self::RestartFailed => format!("{base}/runs/{run}/rerun-failed-jobs"),
            Self::RestartJob(job) => format!("{base}/jobs/{job}/rerun"),
            Self::Cancel => format!("{base}/runs/{run}/cancel"),
        }
    }
}

/// A cancellation waiting for confirmation.
pub(crate) struct Cancel {
    repo: String,
    runs: Vec<u64>,
    title: String,
    item: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct RunState {
    pub id: u64,
    pub complete: bool,
    pub failed: bool,
}

/// GitHub also repeats cancelled jobs when only failed jobs are restarted.
fn restartable(v: &V) -> bool {
    matches!(
        text(v, "conclusion").to_ascii_lowercase().as_str(),
        "failure" | "timed_out" | "cancelled"
    )
}

/// Groups the checks of a pull request by workflow run.
pub(crate) fn run_states(checks: &[&V]) -> Vec<RunState> {
    let mut states: Vec<RunState> = vec![];
    for check in checks {
        let suite = &check["checkSuite"];
        let Some(id) = suite["workflowRun"]["databaseId"].as_u64() else {
            continue;
        };
        let status = suite["status"].as_str().unwrap_or(text(check, "status"));
        let complete = status == "COMPLETED";
        let failed = restartable(check);
        match states.iter_mut().find(|s| s.id == id) {
            Some(state) => {
                state.complete &= complete;
                state.failed |= failed;
            }
            None => states.push(RunState {
                id,
                complete,
                failed,
            }),
        }
    }
    states
}

/// Check runs link to their job as ".../actions/runs/<run>/job/<job>".
pub(crate) fn job_id(url: &str) -> Option<u64> {
    let (_, rest) = url.split_once("/actions/runs/")?;
    let (_, job) = rest.split_once("/job/")?;
    job.split(['/', '?', '#']).next()?.parse().ok()
}

/// Why the viewer cannot control the workflows of a pull request.
pub(crate) fn pull_blocker(item: &V, extra: &V) -> Option<&'static str> {
    let permission = text(&item["repository"], "viewerPermission");
    if matches!(permission, "" | "WRITE" | "MAINTAIN" | "ADMIN") {
        None
    } else if extra["isCrossRepository"] == true {
        Some(
            "This pull request comes from a fork. Only people with write access to the target repository can control its workflows.",
        )
    } else {
        Some("You need write access to this repository to control its workflows.")
    }
}

impl Jobs {
    pub(crate) fn blocked(&self, run: u64, cancel: bool) -> bool {
        self.busy.contains(&run)
            || self
                .sent
                .get(&(run, cancel))
                .is_some_and(|t| t.elapsed() < SETTLE)
    }
}

impl Board {
    /// Sends one command per run. `item` is the pull request that shows the result.
    pub(crate) fn control_runs(
        &mut self,
        repo: &str,
        commands: Vec<(u64, Command)>,
        item: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        let commands: Vec<_> = commands
            .into_iter()
            .filter(|(run, c)| {
                !self.jobs.blocked(*run, *c == Command::Cancel) && self.jobs.busy.insert(*run)
            })
            .collect();
        if commands.is_empty() {
            return;
        }
        if let Some(d) = item.as_ref().and_then(|key| self.details.get_mut(key)) {
            d.set_message(None);
        }
        cx.notify();
        let (owner, repo) = (api.clone(), repo.to_owned());
        let task = cx.background_spawn(async move {
            commands
                .into_iter()
                .map(|(run, c)| {
                    let reply = api.send("POST", &c.path(&repo, run), Some(json!({})));
                    (run, c, reply.map(|_| ()))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            let alive = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return false;
                }
                let now = std::time::Instant::now();
                let mut error = None;
                let failures = results.iter().filter(|r| r.2.is_err()).count();
                let cancel = results.iter().any(|r| r.1 == Command::Cancel);
                let total = results.len();
                for (run, command, result) in results {
                    b.jobs.busy.remove(&run);
                    match result {
                        Ok(()) => {
                            b.jobs.sent.insert((run, command == Command::Cancel), now);
                        }
                        Err(e) => error = Some(e),
                    }
                }
                let message = match (failures, cancel) {
                    (0, true) => "Cancellation requested.",
                    (0, false) => "Restart requested.",
                    (n, true) if n < total => "Not all workflows could be cancelled.",
                    (n, false) if n < total => "Not all workflows could be started.",
                    _ => error.unwrap_or("GitHub rejected the request."),
                };
                match &item {
                    Some(key) => {
                        if let Some(d) = b.details.get_mut(key) {
                            d.set_message(Some(message));
                        }
                        b.changed_detail(key, true, cx);
                        b.refresh(cx);
                    }
                    None if failures == 0 => b.pulse.confirm(if cancel {
                        "Cancellation requested"
                    } else {
                        "Restart requested"
                    }),
                    None => b.error = Some(message),
                }
                b.load_runs(cx);
                cx.notify();
                true
            });
            if !alive.unwrap_or(false) {
                return;
            }
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |b, cx| {
                b.jobs.sent.retain(|_, t| t.elapsed() < SETTLE);
                if let Some(d) = item.as_ref().and_then(|key| b.details.get_mut(key)) {
                    d.set_message(None);
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(crate) fn confirm_cancel(
        &mut self,
        repo: &str,
        runs: Vec<u64>,
        title: String,
        item: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.item_action.busy() {
            return;
        }
        self.item_action = item_action::Action::cancel_runs(Cancel {
            repo: repo.to_owned(),
            runs,
            title,
            item,
        });
        self.panel = "item-action".into();
        cx.notify()
    }

    pub(crate) fn cancel_run_panel(&self, cancel: &Cancel, cx: &mut Context<Self>) -> Div {
        let many = cancel.runs.len() > 1;
        let (repo, runs, item) = (
            cancel.repo.clone(),
            cancel.runs.clone(),
            cancel.item.clone(),
        );
        let panel = dialog_card()
            .w(px(480.))
            .child(heading(if many {
                "Cancel workflow runs?"
            } else {
                "Cancel workflow run?"
            }))
            .child(div().child(cancel.title.clone()))
            .child(label(cancel.repo.clone(), MUTED, 13.).truncate())
            .child(
                label(
                    if many {
                        format!("{} running workflows are stopped.", cancel.runs.len())
                    } else {
                        "Running jobs are stopped. You can restart them later.".into()
                    },
                    MUTED,
                    13.,
                )
                .whitespace_normal(),
            )
            .child(
                dialog_footer()
                    .child(
                        ghost()
                            .child("Keep running")
                            .id("keep-running")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        button_base()
                            .child(if many { "Cancel runs" } else { "Cancel run" })
                            .id("confirm-cancel")
                            .bg(rgb(0x902d2a))
                            .text_color(rgb(0xffffff))
                            .hover(|s| s.bg(rgb(0xb13734)))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                // The dialog stays visible while it fades out.
                                if b.panel != "item-action" {
                                    return;
                                }
                                b.panel.clear();
                                let commands =
                                    runs.iter().map(|id| (*id, Command::Cancel)).collect();
                                b.control_runs(&repo, commands, item.clone(), cx)
                            })),
                    ),
            );
        centered_dialog(panel, cx)
    }

    /// Commands for an expanded run on the Actions page.
    pub(super) fn run_controls(&self, run: &V, cx: &mut Context<Self>) -> Option<Div> {
        let id = run["id"].as_u64()?;
        if workflow_approval(run) {
            return None;
        }
        let repo = text(&run["repository"], "full_name").to_owned();
        if self.feed.read_only(&repo) {
            return Some(label(
                "You need write access to this repository to control its workflows.",
                MUTED,
                12.,
            ));
        }
        let mut bar = row().flex_wrap().gap(px(CONTROL_GAP));
        if run["status"] != "completed" {
            let busy = self.jobs.blocked(id, true);
            let title = text(run, "name").to_owned();
            return Some(
                bar.child(
                    pending_button("Cancel run", busy)
                        .id("cancel-run")
                        .when(!busy, |el| {
                            el.on_click(cx.listener(move |b, _, _, cx| {
                                b.confirm_cancel(&repo, vec![id], title.clone(), None, cx)
                            }))
                        }),
                ),
            );
        }
        let busy = self.jobs.blocked(id, false);
        let failed = matches!(&self.jobs.list, Some(Ok(jobs)) if jobs.iter().any(restartable));
        for (show, key, title, command) in [
            (
                failed,
                "restart-failed",
                "Restart failed jobs",
                Command::RestartFailed,
            ),
            (true, "restart-run", "Restart all jobs", Command::Restart),
        ] {
            if !show {
                continue;
            }
            let repo = repo.clone();
            bar = bar.child(pending_button(title, busy).id(key).when(!busy, |el| {
                el.on_click(cx.listener(move |b, _, _, cx| {
                    b.control_runs(&repo, vec![(id, command)], None, cx)
                }))
            }));
        }
        Some(bar)
    }

    pub(crate) fn job_button(
        &self,
        repo: &str,
        run: u64,
        job: u64,
        item: Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let busy = self.jobs.blocked(run, false);
        let repo = repo.to_owned();
        let key = format!("restart-job-{job}");
        ghost()
            .size(px(24.))
            .px_0()
            .child(icon("refresh", MUTED).size(px(12.)))
            .when(busy, |el| el.tab_stop(false).cursor_default().opacity(0.45))
            .id(gpui::SharedString::from(key.clone()))
            .side_tip(key, self, cx, || {
                col()
                    .gap(px(4.))
                    .child(tooltip_label("Restart this job", FG))
                    .child(tooltip_label(
                        "Jobs that depend on it run again too.",
                        MUTED,
                    ))
            })
            .on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                b.control_runs(
                    &repo,
                    vec![(run, Command::RestartJob(job))],
                    item.clone(),
                    cx,
                )
            }))
    }

    /// Workflow commands above the checks of a pull request.
    pub(crate) fn pull_controls(
        &self,
        item: &V,
        extra: &V,
        states: &[RunState],
        cx: &mut Context<Self>,
    ) -> Div {
        let mut bar = row().flex_wrap().gap(px(CONTROL_GAP));
        if pull_blocker(item, extra).is_some() {
            return bar;
        }
        let key = text(item, "id").to_owned();
        let running = states.iter().any(|s| !s.complete);
        let pick = |keep: &dyn Fn(&RunState) -> bool| -> Vec<u64> {
            states.iter().filter(|s| keep(s)).map(|s| s.id).collect()
        };
        for (id, title, runs, command) in [
            (
                "rerun-failed",
                "Restart failed",
                pick(&|s| s.complete && s.failed),
                Command::RestartFailed,
            ),
            (
                "rerun-all",
                "Restart all",
                if running { vec![] } else { pick(&|_| true) },
                Command::Restart,
            ),
            (
                "cancel-runs",
                "Cancel",
                pick(&|s| !s.complete),
                Command::Cancel,
            ),
        ] {
            if runs.is_empty() {
                continue;
            }
            let cancel = command == Command::Cancel;
            let busy = runs.iter().all(|run| self.jobs.blocked(*run, cancel));
            let (repo, key) = (repo(item).to_owned(), key.clone());
            let name = text(item, "title").to_owned();
            bar = bar.child(pending_button(title, busy).id(id).when(!busy, |el| {
                el.on_click(cx.listener(move |b, _, _, cx| {
                    if cancel {
                        b.confirm_cancel(&repo, runs.clone(), name.clone(), Some(key.clone()), cx)
                    } else {
                        let commands = runs.iter().map(|run| (*run, command)).collect();
                        b.control_runs(&repo, commands, Some(key.clone()), cx)
                    }
                }))
            }));
        }
        let fork = extra["isCrossRepository"] == true;
        let branch = text(extra, "headRefName").to_owned();
        if !branch.is_empty() {
            let name = repo(item).to_owned();
            bar = bar.child(
                button("Run workflow")
                    .when(fork, |el| {
                        el.tab_stop(false).cursor_default().opacity(0.45)
                    })
                    .id("run-workflow")
                    .when(!fork, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            b.open_dispatch(name.clone(), vec![], branch.clone(), cx)
                        }))
                    })
                    .when(fork, |el| {
                        el.side_tip("run-workflow-fork", self, cx, || {
                            tooltip_label(
                                "The branch is in a fork. Manual runs need a branch in this repository.",
                                FG,
                            )
                        })
                    }),
            );
        }
        bar
    }
}

#[test]
fn commands_use_the_matching_endpoint() {
    for (command, path) in [
        (Command::Restart, "/repos/o/r/actions/runs/7/rerun"),
        (
            Command::RestartFailed,
            "/repos/o/r/actions/runs/7/rerun-failed-jobs",
        ),
        (Command::RestartJob(9), "/repos/o/r/actions/jobs/9/rerun"),
        (Command::Cancel, "/repos/o/r/actions/runs/7/cancel"),
    ] {
        assert_eq!(command.path("o/r", 7), path);
    }
}

#[test]
fn checks_are_grouped_by_run() {
    let check = |run: u64, suite: &str, conclusion: &str| {
        json!({"status":"COMPLETED","conclusion":conclusion,
            "checkSuite":{"status":suite,"workflowRun":{"databaseId":run}}})
    };
    let rows = [
        check(1, "COMPLETED", "SUCCESS"),
        check(1, "COMPLETED", "FAILURE"),
        // One job is done while its run still works on others.
        check(2, "IN_PROGRESS", "SUCCESS"),
        json!({"context":"external","state":"FAILURE"}),
    ];
    let state = |id, complete, failed| RunState {
        id,
        complete,
        failed,
    };
    assert_eq!(
        run_states(&rows.iter().collect::<Vec<_>>()),
        [state(1, true, true), state(2, false, false)]
    );
}

#[test]
fn job_ids_come_from_the_details_link() {
    let base = "https://github.com/o/r/actions/runs/7/job/30000000001";
    assert_eq!(job_id(base), Some(30000000001));
    assert_eq!(job_id(&format!("{base}?pr=3")), Some(30000000001));
    assert_eq!(job_id("https://github.com/o/r/runs/7"), None);
    assert_eq!(job_id("https://ci.example.com/job/7"), None);
}

#[test]
fn missing_permission_and_forks_have_a_reason() {
    let item = |p: &str| json!({"repository":{"viewerPermission":p}});
    let fork = json!({"isCrossRepository":true});
    assert_eq!(pull_blocker(&item("WRITE"), &fork), None);
    assert!(pull_blocker(&item("READ"), &fork).unwrap().contains("fork"));
    assert!(
        pull_blocker(&item("TRIAGE"), &V::Null)
            .unwrap()
            .contains("write access")
    );
}

#[test]
fn a_sent_command_blocks_repeats_but_not_the_opposite() {
    let mut jobs = Jobs::default();
    jobs.sent.insert((1, false), std::time::Instant::now());
    assert!(jobs.blocked(1, false));
    assert!(!jobs.blocked(1, true));
    jobs.busy.insert(1);
    assert!(jobs.blocked(1, true));
    assert!(!jobs.blocked(2, false));
}
