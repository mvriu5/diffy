use super::*;
use ai::chat_cli::{Worker, tests_command};

#[derive(Clone, Debug, Hash)]
pub(crate) struct Agent {
    pub id: String,
    pub chat: u64,
    pub diff: Option<(u64, u64)>,
    pub parent: Option<String>,
    pub repo: String,
    pub title: String,
    pub action: Action,
    pub steps: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Action {
    Think,
    Read,
    Write,
    Run,
    Test,
    Spawn,
    Wait,
    Error,
    Done,
    Idle,
}

fn activity(label: &str, detail: &str) -> Action {
    let lower = label.to_ascii_lowercase();
    let command = lower == "running command";
    if tests_command(if command { detail } else { label }) {
        return Action::Test;
    }
    let text = if command {
        detail.to_ascii_lowercase()
    } else {
        lower
    };
    if [
        "read",
        "search",
        "grep",
        "glob",
        "cat ",
        "rg ",
        "get-content ",
        "inspect",
    ]
    .iter()
    .any(|v| text.starts_with(v))
    {
        Action::Read
    } else if ["edit", "writ", "apply_patch", "multiedit"]
        .iter()
        .any(|v| text.starts_with(v))
    {
        Action::Write
    } else if command
        || [
            "bash",
            "git ",
            "cargo ",
            "npm ",
            "pnpm ",
            "run",
            "using tool",
        ]
        .iter()
        .any(|v| text.starts_with(v))
    {
        Action::Run
    } else {
        Action::Think
    }
}

fn command_text(text: &str) -> &str {
    let text = text.trim();
    let shell = if let Some(quoted) = text.strip_prefix('"') {
        quoted.split_once('"')
    } else {
        text.split_once(char::is_whitespace)
    };
    let Some((exe, args)) = shell else {
        return text;
    };
    let name = exe.rsplit(['/', '\\']).next().unwrap_or_default();
    if !matches!(
        name.to_ascii_lowercase().as_str(),
        "powershell.exe" | "powershell" | "pwsh.exe" | "pwsh"
    ) {
        return text;
    }
    let mut args = args.trim_start();
    while let Some((flag, rest)) = args.split_once(char::is_whitespace) {
        args = rest.trim_start();
        if flag.eq_ignore_ascii_case("-command") || flag.eq_ignore_ascii_case("-c") {
            return args
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(args);
        }
        if !flag.starts_with('-') {
            break;
        }
    }
    text
}

fn short(text: &str) -> String {
    text.trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(180)
        .collect()
}

fn worker_end(worker: &Worker) -> Option<Action> {
    match worker.status.as_str() {
        "failed" | "errored" | "error" => Some(Action::Error),
        "completed" | "success" => Some(Action::Done),
        "shutdown" | "shutDown" | "stopped" | "interrupted" | "cancelled" | "notFound"
        | "not_found" => Some(Action::Idle),
        _ => None,
    }
}

impl Thread {
    fn factory_live(&self) -> bool {
        self.busy && self.cancel.is_some()
    }

    fn factory_visible(&self) -> bool {
        self.factory_live()
            || self.waiting()
            || self.finished.is_some_and(|at| at.elapsed().as_secs() < 90)
    }

    fn factory_agent(&self) -> Agent {
        let live = self.factory_live();
        let p = &self.partial;
        let mut steps = Vec::new();
        let mut action = Action::Think;
        let history = if live {
            Some((&p.steps, &p.details))
        } else {
            self.turns
                .last()
                .filter(|turn| !turn.user)
                .map(|turn| (&turn.steps, &turn.details))
        };
        if let Some((items, details)) = history {
            for (i, (_, key)) in items.iter().enumerate().skip(items.len().saturating_sub(6)) {
                let label = interface::activity_label(key);
                let detail = details
                    .get(&i)
                    .map(|s| {
                        short(if key == ai::chat_cli::COMMAND {
                            command_text(s)
                        } else {
                            s
                        })
                    })
                    .unwrap_or_default();
                if live && i + 1 == items.len() && p.active {
                    action = activity(label, &detail);
                }
                steps.push(if detail.is_empty() {
                    short(label)
                } else {
                    format!("{label} · {detail}")
                });
            }
        }
        let status = if self.waiting() {
            Some((
                Action::Wait,
                if p.permission.is_some() {
                    "Waiting for approval"
                } else {
                    "Waiting for input"
                },
            ))
        } else if !live {
            Some(match self.outcome {
                Some(true) => (Action::Done, "Completed"),
                Some(false) => (Action::Error, "Run failed"),
                None => (Action::Idle, "Idle"),
            })
        } else if self.paused() {
            Some((Action::Wait, "Paused"))
        } else if self.stopping() {
            Some((Action::Idle, "Stopping"))
        } else if p
            .info
            .spawned
            .is_some_and(|at| at.elapsed().as_millis() < 1600)
        {
            Some((Action::Spawn, "Starting subagent"))
        } else if !p.active || steps.is_empty() {
            Some((
                Action::Think,
                self.agent_activity().unwrap_or(if p.text.is_empty() {
                    "Thinking"
                } else {
                    "Responding"
                }),
            ))
        } else {
            None
        };
        if let Some((state, label)) = status {
            action = state;
            steps.push(short(label));
        }
        steps.drain(..steps.len().saturating_sub(6));
        Agent {
            id: self.id.to_string(),
            chat: self.id,
            diff: (self.live.loaded && self.live.error.is_none()).then(|| {
                let (added, removed) = self.live.summary();
                (added as u64, removed as u64)
            }),
            parent: self.parent.as_ref().map(|p| p.id.to_string()),
            repo: self
                .tree
                .as_ref()
                .map(|tree| &tree.project)
                .or(self.project.as_ref())
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Workspace".into()),
            title: if self.title.is_empty() {
                "Chat".into()
            } else {
                self.title.clone()
            },
            action,
            steps,
        }
    }
}

impl State {
    // The title bar needs only a count, even when the Factory tab is closed.
    pub(crate) fn factory_count(&self) -> usize {
        self.store
            .threads
            .iter()
            .map(|t| {
                if t.factory_live() {
                    1 + t
                        .partial
                        .info
                        .workers
                        .values()
                        .filter(|w| worker_end(w).is_none())
                        .count()
                } else {
                    usize::from(t.waiting())
                }
            })
            .sum()
    }

    pub(crate) fn factory_agents(&self) -> Vec<Agent> {
        let mut visible: HashSet<_> = self
            .store
            .threads
            .iter()
            .filter(|t| t.factory_visible())
            .map(|t| t.id)
            .collect();
        // Keep a coordinator at its desk while its delegated chats are running.
        for t in &self.store.threads {
            if visible.contains(&t.id)
                && let Some(parent) = &t.parent
                && self.get(parent.id).is_some()
            {
                visible.insert(parent.id);
            }
        }
        let mut agents = Vec::new();
        for t in self
            .store
            .threads
            .iter()
            .filter(|t| visible.contains(&t.id))
        {
            let mut agent = t.factory_agent();
            if t.parent.as_ref().is_some_and(|p| !visible.contains(&p.id)) {
                agent.parent = None;
            }
            let repo = agent.repo.clone();
            agents.push(agent);
            let live = t.factory_live();
            let info = if live {
                &t.partial.info
            } else {
                &t.inspector.last
            };
            for (id, w) in &info.workers {
                let action = worker_end(w).unwrap_or_else(|| {
                    if !live {
                        Action::Idle
                    } else if w.status == "waiting" {
                        Action::Wait
                    } else {
                        activity(&w.activity, "")
                    }
                });
                let mut steps: Vec<_> = w
                    .previous
                    .iter()
                    .chain([&w.activity])
                    .filter(|s| !s.is_empty())
                    .map(|s| short(s))
                    .collect();
                match action {
                    Action::Done => steps.push("Completed".into()),
                    Action::Idle => steps.push("Stopped".into()),
                    Action::Error => steps.push("Failed".into()),
                    Action::Wait => steps.push("Waiting".into()),
                    _ if steps.is_empty() => steps.push("Working".into()),
                    _ => {}
                }
                steps.drain(..steps.len().saturating_sub(6));
                agents.push(Agent {
                    id: format!("{}:{id}", t.id),
                    chat: t.id,
                    diff: None,
                    parent: Some(t.id.to_string()),
                    repo: repo.clone(),
                    title: if w.task.is_empty() {
                        "Subagent".into()
                    } else {
                        short(&w.task)
                    },
                    action,
                    steps,
                });
            }
        }
        agents
    }
}

#[test]
fn factory_shows_powershell_body_before_shortening() {
    let wrapped = r#""C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -Command "Get-Content 'src/main.rs' | Select-Object -First 98""#;
    assert_eq!(
        command_text(wrapped),
        "Get-Content 'src/main.rs' | Select-Object -First 98"
    );
    assert_eq!(command_text("pwsh -c cargo test"), "cargo test");
    assert_eq!(command_text("echo -Command foo"), "echo -Command foo");
}

#[test]
fn factory_tracks_delegation_and_provider_workers_without_counting_finished_sessions() {
    let mut state = State::default();
    let mut t = Thread {
        id: 2,
        parent: Some(delegation::Parent { id: 1, turn: 0 }),
        busy: true,
        cancel: Some(Arc::new(AtomicBool::new(false))),
        ..Default::default()
    };
    t.partial.status(ai::chat_cli::COMMAND);
    t.partial.details.insert(0, "cargo test".into());
    t.partial
        .info
        .workers
        .entry("live".into())
        .or_default()
        .activity = "Reading file".into();
    t.partial
        .info
        .workers
        .entry("done".into())
        .or_default()
        .status = "completed".into();
    state.store.threads = vec![
        Thread {
            id: 1,
            ..Default::default()
        },
        t,
        Thread {
            id: 3,
            ..Default::default()
        },
    ];
    assert_eq!(state.factory_count(), 2);
    let agents = state.factory_agents();
    assert_eq!(agents.len(), 4);
    assert_eq!(agents[1].action, Action::Test);
    assert_eq!(agents[1].parent.as_deref(), Some("1"));
    assert_eq!(agents[2].action, Action::Done);
    assert_eq!(agents[3].parent.as_deref(), Some("2"));
    assert_eq!(agents[3].action, Action::Read);
    state.store.threads[1].end_session(true);
    assert_eq!(state.factory_count(), 0);
    assert_eq!(state.factory_agents()[1].action, Action::Done);
}
