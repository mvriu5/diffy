use super::*;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct RunRecord {
    pub(super) provider: String,
    pub(super) model: String,
    tokens: Option<(u64, u64)>,
    seconds: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    output: BTreeMap<usize, String>,
}
impl RunRecord {
    pub(super) fn caption(&self) -> String {
        let mut caption = self.provider.clone();
        if !self.model.is_empty() {
            caption.push_str(&format!(" · {}", self.model));
        }
        caption.push_str(&format!(" · {}s", self.seconds));
        if let Some((input, output)) = self.tokens {
            caption.push_str(&format!(" · {input} in · {output} out"));
        }
        caption
    }
}
impl Turn {
    pub(super) fn output(&self) -> &BTreeMap<usize, String> {
        if self.details.is_empty()
            && let Some(run) = &self.run
        {
            return &run.output;
        }
        &self.details
    }
}
impl Thread {
    pub(super) fn record_run(&self, progress: &ai::chat_cli::Progress) -> Box<RunRecord> {
        let (provider, model) = self
            .followups
            .as_ref()
            .map_or((&self.provider, &self.model), |f| (&f.provider, &f.model));
        let mut output = BTreeMap::new();
        if self.keep_output && !self.temporary {
            let mut remaining = 64_000;
            for (i, text) in progress.details.iter().rev().take(100) {
                if remaining == 0 {
                    break;
                }
                let mut clean: String = insights::filtered(text)
                    .chars()
                    .take(remaining.min(8192))
                    .collect();
                remaining -= clean.chars().count();
                if clean.len() < text.len() {
                    clean.push_str("\n[filtered or truncated]");
                }
                output.insert(*i, clean);
            }
        }
        Box::new(RunRecord {
            provider: provider.clone(),
            model: if progress.info.model.is_empty() {
                model.clone()
            } else {
                progress.info.model.clone()
            },
            seconds: self.started.map_or(0, |start| start.elapsed().as_secs()),
            tokens: progress.info.tokens,
            output,
        })
    }
}

#[test]
fn tool_output_is_private_by_default_and_filtered_on_opt_in() {
    let mut t = Thread::default();
    let mut p = ai::chat_cli::Progress::default();
    p.details.insert(1, "hello\npassword=private-value".into());
    assert!(t.record_run(&p).output.is_empty());
    t.keep_output = true;
    let r = t.record_run(&p);
    assert!(r.output[&1].contains("hello"));
    assert!(!r.output[&1].contains("private-value"));
    t.temporary = true;
    assert!(t.record_run(&p).output.is_empty());
}

const COMMANDS: &[(&str, &str)] = &[
    ("/ask", "Read-only question"),
    ("/plan", "Plan without changing files"),
    ("/agent", "Work in the selected repository or folder"),
    (
        "/research",
        "2–8 readers · mixed shares context with both providers",
    ),
    ("/side", "Ask a temporary question about this chat"),
    (
        "/return",
        "Copy the side answer or a note into the original chat draft",
    ),
    ("/temporary", "New temporary conversation"),
    ("/status", "Run details, usage and model"),
    ("/context", "Context budget and sources"),
    ("/review", "Review local changes without editing"),
    ("/agents", "Show provider agents"),
    ("/tools", "Show available tools · reset to restrict"),
    (
        "/history",
        "Save filtered tool output locally · on, off or clear",
    ),
    ("/memory", "Personal, project, chat and knowledge notes"),
    ("/compact", "Summarize older messages locally"),
    ("/session", "Native provider history · on, off or reset"),
    ("/fork", "Branch from this conversation"),
    ("/edit", "Edit the last request in a new branch"),
    ("/retry", "Retry the last request in a new branch"),
    (
        "/artifact",
        "Open saved artifact · last imports a new reply",
    ),
    ("/tasks", "Manage plan steps"),
    ("/goal", "Set a goal for this chat"),
    ("/workspace", "Add reference folders and select files"),
    ("/schedule", "Schedule a read-only task while Diffy runs"),
    ("/web", "Search the web · on or off"),
    ("/approvals", "Interactive tool permissions · on or off"),
    ("/subagents", "Native agents · on or off"),
    ("/instructions", "Project instructions · on or off"),
    ("/skills", "Installed skills · trust or off"),
    ("/mcp", "Configured servers · trust or off"),
    ("/browser", "Browser connector · trust or off"),
];

impl Board {
    pub(super) fn command_choices(&self, t: &Thread, cx: &mut Context<Self>) -> Option<Div> {
        let query = t.prompt.trim_start();
        if !query.starts_with('/') || query.contains(char::is_whitespace) {
            return None;
        }
        let mut list = col()
            .id("chat-command-menu")
            .max_h(px(148.))
            .overflow_y_scroll();
        let mut found = false;
        for (i, &(cmd, hint)) in COMMANDS.iter().enumerate() {
            if !cmd.starts_with(query) {
                continue;
            }
            found = true;
            list = list.child(
                select_option(("chat-command", i), false)
                    .child(label(cmd, FG, 13.).w(px(108.)))
                    .child(label(hint, MUTED, 12.).truncate())
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.chat_mut().prompt = format!("{cmd} ");
                        b.autofocus = Some(Field::Prompt);
                        cx.notify()
                    })),
            );
        }
        found.then(|| col().child(list))
    }

    /// Return true when handled locally. Only an explicit run may reach a provider.
    pub(super) fn chat_command(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.conversation().prompt.trim_start().starts_with('/') {
            return false;
        }
        if self.branch_command(cx)
            || self.memory_command(cx)
            || self.capabilities_command(cx)
            || self.workplan_command(cx)
            || self.schedule_command(cx)
        {
            return true;
        }
        let raw = self.conversation().prompt.trim().to_owned();
        let (cmd, args) = raw
            .split_once(char::is_whitespace)
            .map_or((raw.as_str(), ""), |(c, a)| (c, a.trim()));
        let t = self.chat_mut();
        match cmd {
            "/" | "/help" => t.prompt = "/".into(),
            "/status" | "/agents" => {
                t.inspector.open_run(cmd == "/agents");
                t.prompt.clear();
            }
            "/history" => {
                t.notice = match args {
                    "on" if !t.temporary => {
                        t.keep_output = true;
                        "Filtered tool output will be stored locally in plaintext. It may contain sensitive data."
                    }
                    "off" => {t.keep_output = false; "Future output stays in memory."}
                    "clear" => {
                        t.keep_output = false;
                        for turn in &mut t.turns {
                            if let Some(run) = &mut turn.run {
                                run.output.clear();
                                turn.stored = Default::default();
                            }
                            turn.details.clear();
                        }
                        "Cleared tool output in this chat."
                    }
                    _ => "Use /history on to retain filtered output locally in plaintext, /history off or /history clear."
                }.into();
                t.prompt.clear();
            }
            "/artifact" => self.open_artifact(args, cx),
            "/ask" | "/plan" | "/agent" | "/review" | "/research" => {
                let mode = match cmd {
                    "/plan" => Mode::Plan,
                    "/agent" => Mode::Agent,
                    _ => Mode::Ask,
                };
                if t.busy || t.batch.is_some() {
                    t.notice =
                        "Wait for the current run or use /side to ask a separate question.".into()
                } else if mode == Mode::Agent
                    && (t.temporary || t.researcher || t.schedule.is_some())
                {
                    t.notice = "This chat is read-only.".into();
                } else if cmd == "/research" && (args.is_empty() || args == "mixed") {
                    t.notice = "Use /research <question> or /research mixed <question> to share context with both providers.".into();
                } else {
                    t.mode = mode;
                    if mode != Mode::Agent {
                        t.compare_model = None
                    }
                    t.prompt = match cmd {
                        "/research" => raw.clone(),
                        "/review" => format!(
                            "Review the current changes for bugs, regressions and missing tests. Give actionable findings with file and line references. Do not modify files. {args}"
                        ),
                        _ => args.to_owned(),
                    };
                    t.notice.clear();
                    if !t.prompt.is_empty() {
                        return false;
                    }
                }
            }
            _ => return false,
        }
        self.save_chat();
        cx.notify();
        true
    }
}

#[test]
fn command_palette_has_unique_commands() {
    let names: HashSet<_> = COMMANDS.iter().map(|(cmd, _)| cmd).collect();
    assert_eq!(names.len(), COMMANDS.len());
    assert!(names.iter().all(|name| name.starts_with('/')));
}
