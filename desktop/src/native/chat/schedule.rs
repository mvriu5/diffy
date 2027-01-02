//! Local, opt-in Ask and run-limited edit schedules. The schedule and its history belong to one
//! dedicated chat. Deleting it also removes the timer from the SQLite store.
use super::*;
mod edit;
pub(super) use edit::{Edit, execute as execute_edit};
use jiff::{Timestamp, Zoned};

const USAGE: &str = "Use /schedule in 30m, every 2h, daily 09:00 or weekly mon 09:00 followed by your question. Manage with /schedule list, open, pause, resume, run or cancel and the schedule number.";
const MISSING: &str = "Open a scheduled chat or specify its number from /schedule list.";
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const CHANGED: &str = "Schedule blocked. Restore the original mode, model, workspace, sources and default tools. Clear tasks, goals and extra folders, or create a new schedule.";

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
enum Cadence {
    Once(i64),
    Every(i64),
    Calendar {
        weekday: Option<i8>,
        hour: i8,
        minute: i8,
    },
}

fn take(s: &str) -> (&str, &str) {
    s.trim()
        .split_once(char::is_whitespace)
        .map_or((s.trim(), ""), |(first, rest)| (first, rest.trim()))
}

fn duration(raw: &str) -> Option<i64> {
    let (count, scale) = [('m', 60), ('h', 3600), ('d', 86400)]
        .into_iter()
        .find_map(|(unit, seconds)| raw.strip_suffix(unit).map(|n| (n, seconds)))?;
    count
        .parse::<i64>()
        .ok()?
        .checked_mul(scale)
        .filter(|&n| n >= 60)
}

impl Cadence {
    fn parse(input: &str) -> Option<(Self, &str)> {
        let (kind, rest) = take(input);
        let (arg, rest) = take(rest);
        let (cadence, prompt) = match kind {
            "in" => (Self::Once(duration(arg)?), rest),
            "every" => (Self::Every(duration(arg)?), rest),
            "daily" | "weekly" => {
                let (weekday, clock, prompt) = if kind == "weekly" {
                    let day = DAYS.iter().position(|d| d.eq_ignore_ascii_case(arg))?;
                    let (clock, prompt) = take(rest);
                    (Some(day as i8), clock, prompt)
                } else {
                    (None, arg, rest)
                };
                let (h, m) = clock.split_once(':')?;
                if !(1..=2).contains(&h.len())
                    || m.len() != 2
                    || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
                {
                    return None;
                }
                let hour = h.parse().ok().filter(|n| (0..24).contains(n))?;
                let minute = m.parse().ok().filter(|n| (0..60).contains(n))?;
                (
                    Self::Calendar {
                        weekday,
                        hour,
                        minute,
                    },
                    prompt,
                )
            }
            _ => return None,
        };
        (!prompt.is_empty() && !prompt.starts_with('/') && prompt.chars().count() <= 16000)
            .then_some((cadence, prompt))
    }

    // Skip missed intervals in one step, preserving the original phase. Civil
    // time uses the local zone and jiff's compatible DST disambiguation.
    fn next(self, now: &Zoned, previous: Option<i64>) -> Option<i64> {
        let at = now.timestamp().as_second();
        match self {
            Self::Once(_) if previous.is_some() => None,
            Self::Once(n) | Self::Every(n) if n >= 60 => {
                let base = previous.unwrap_or(at);
                let count = at.checked_sub(base)?.div_euclid(n).checked_add(1)?;
                let next = base.checked_add(n.checked_mul(count)?)?;
                Timestamp::from_second(next).ok().map(|t| t.as_second())
            }
            Self::Calendar {
                weekday,
                hour,
                minute,
            } => {
                let time = jiff::civil::Time::new(hour, minute, 0, 0).ok()?;
                let mut date = now.date();
                for _ in 0..=7 {
                    if weekday.is_none_or(|day| day == date.weekday().to_monday_zero_offset()) {
                        let candidate = date
                            .to_datetime(time)
                            .to_zoned(now.time_zone().clone())
                            .ok()?;
                        if candidate > *now {
                            return Some(candidate.timestamp().as_second());
                        }
                    }
                    date = date.tomorrow().ok()?;
                }
                None
            }
            _ => None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Job {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edit: Option<edit::Edit>,
    #[serde(default)]
    auto: bool,
    number: u64,
    cadence: Cadence,
    next: Option<i64>,
    paused: bool,
    request: QueuedPrompt,
    project: Option<Project>,
    folder: Option<PathBuf>,
    links: Vec<String>,
    runs: u64,
    last: Option<i64>,
}

fn local(at: i64) -> String {
    Timestamp::from_second(at)
        .map(|ts| {
            ts.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%d %b %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| "unknown".into())
}

impl Job {
    pub(super) fn editing(&self) -> bool {
        self.edit.is_some()
    }

    fn exhausted(&self) -> bool {
        self.edit.as_ref().is_some_and(|e| self.runs >= e.max_runs)
    }

    fn route<'a>(&'a self, b: &'a Board, t: &Thread) -> Result<(&'a str, &'a str)> {
        if self.exhausted() {
            return Err("Schedule run limit reached.");
        }
        let (provider, model) = if self.auto {
            b.route_model(t.mode, &self.request.prompt, false)
        } else {
            (self.request.provider.as_str(), self.request.model.as_str())
        };
        if !matches!(provider, "codex" | "claude" | "grok") || !b.connected(provider) {
            return Err("Connect a subscription account to run this schedule.");
        }
        let now = Timestamp::now();
        if b.limits(provider)
            .into_iter()
            .flatten()
            .any(|w| w.used >= 100. && w.reset.is_none_or(|reset| reset > now))
        {
            return Err("Account limit reached. Waiting for reset.");
        }
        if self.editing() {
            t.validate_workspace(&b.chat.store.projects)?;
        } else {
            b.validate_run(t, provider)?;
        }
        Ok((provider, model))
    }

    fn unchanged(&self, t: &Thread) -> bool {
        let scope = if let Some(edit) = &self.edit {
            t.mode == Mode::Agent
                && t.links.is_empty()
                && t.target_pr.is_empty()
                && t.origin_issue.is_empty()
                && !t.delegated
                && !t.researcher
                && !t.resolve_conflicts
                && edit.matches(t)
        } else {
            t.mode == Mode::Ask && t.tree.is_none()
        };
        scope
            && t.auto_model == self.auto
            && !t.temporary
            && !t.full_access
            && !t.agent_review
            && !t.feedback
            && !t.native_sessions
            && t.workplan.is_empty()
            && t.capabilities == Default::default()
            && t.parent.is_none()
            && t.comparison.is_none()
            && t.project == self.project
            && t.folder == self.folder
            && t.provider == self.request.provider
            && t.model == self.request.model
            && t.links == self.links
    }

    fn waiting(t: &Thread) -> bool {
        t.busy
            || t.waiting()
            || t.batch.is_some()
            || t.pending_files > 0
            || t.reply_to.is_some()
            || !t.files.is_empty()
            || !t.deferred_files.is_empty()
            || !t.queued.is_empty()
            || t.sending_review()
            || t.tools.saving
    }

    fn ready(&self, t: &Thread, now: i64) -> bool {
        !self.exhausted()
            && !self.paused
            && self.next.is_some_and(|next| next <= now)
            && t.prompt.is_empty()
            && !Self::waiting(t)
            && self.unchanged(t)
    }

    pub(super) fn summary(&self, t: &Thread) -> String {
        let state = if t.busy {
            "Running".to_owned()
        } else if self.exhausted() {
            "Run limit reached".into()
        } else if self.paused {
            "Paused".into()
        } else if let Some(next) = self.next {
            if !self.unchanged(t) {
                CHANGED.into()
            } else if Self::waiting(t) {
                "Waiting for chat".into()
            } else {
                format!("Next {}", local(next))
            }
        } else {
            "No further runs".into()
        };
        let last = self
            .last
            .map(|at| format!(" · Last start {}", local(at)))
            .unwrap_or_default();
        let remaining = self
            .edit
            .as_ref()
            .map(|edit| {
                if edit.max_runs == 0 {
                    " · Legacy schedule disabled. Recreate with a run limit.".into()
                } else {
                    format!(" · {} runs left", edit.max_runs.saturating_sub(self.runs))
                }
            })
            .unwrap_or_default();
        format!(
            "Schedule {} · {state}{remaining}{last} · {} runs · /schedule list",
            self.number, self.runs
        )
    }

    fn claim(&mut self, now: &Zoned, manual: bool) -> QueuedPrompt {
        let at = now.timestamp().as_second();
        if matches!(self.cadence, Cadence::Once(_)) {
            self.next = None;
        } else if !manual || self.next.is_some_and(|next| next <= at) {
            self.next = self.cadence.next(now, self.next);
        }
        self.last = Some(at);
        self.runs = self.runs.saturating_add(1);
        let mut request = self.request.clone();
        request.prompt = format!(
            "Scheduled {} · {}\n{}",
            if self.editing() { "Agent" } else { "Ask" },
            now.strftime("%Y-%m-%d %H:%M %z"),
            request.prompt
        );
        request
    }
}

impl Board {
    pub(crate) fn watch_schedules(cx: &mut Context<Self>) {
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            loop {
                executor.timer(std::time::Duration::from_secs(15)).await;
                if this.update(cx, |b, cx| b.run_due_schedule(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn run_due_schedule(&mut self, cx: &mut Context<Self>) {
        if self.api.is_none() || self.chat.db.is_none() {
            return;
        }
        let now = Timestamp::now().as_second();
        // One launch per tick, oldest first. A disconnected provider must not
        // block other jobs. Never change the provider behind the user's back.
        let due = self
            .chat
            .store
            .threads
            .iter()
            .filter_map(|t| {
                let job = t.schedule.as_ref()?;
                (job.ready(t, now) && job.route(self, t).is_ok()).then_some((job.next?, t.id))
            })
            .min();
        if let Some((_, id)) = due {
            let _ = self.run_schedule(id, false, cx);
        }
    }

    fn run_schedule(&mut self, id: u64, manual: bool, cx: &mut Context<Self>) -> Result<()> {
        let api = self
            .api
            .clone()
            .ok_or("Connect your account to run this schedule.")?;
        let t = self.chat.get(id).ok_or(MISSING)?;
        let job = t.schedule.as_ref().ok_or(MISSING)?;
        if !job.unchanged(t) {
            return Err(CHANGED);
        }
        if Job::waiting(t) || (!t.prompt.is_empty() && (!manual || self.conversation().id != id)) {
            return Err(
                "Finish the pending chat, draft or attachments before running this schedule.",
            );
        }
        let (provider, model) = job.route(self, t)?;
        let effort = self.chat_effort(provider, model).to_owned();
        let (provider, model) = (provider.to_owned(), model.to_owned());
        let previous = job.clone();
        let thread = self.chat.get_mut(id).unwrap();
        let job = thread.schedule.as_mut().unwrap();
        if job.auto {
            thread.provider.clone_from(&provider);
            thread.model.clone_from(&model);
            job.request.provider = provider;
            job.request.model = model;
            job.request.effort = effort;
        }
        let request = job.claim(&Zoned::now(), manual);
        // Commit the occurrence before launching the CLI. An interrupted run
        // must never replay automatically when the process comes back up.
        if self.chat.save().is_err() {
            let thread = self.chat.get_mut(id).unwrap();
            thread.provider.clone_from(&previous.request.provider);
            thread.model.clone_from(&previous.request.model);
            thread.schedule = Some(previous);
            self.error = Some(SAVE_FAILED);
            cx.notify();
            return Err(SAVE_FAILED);
        }
        if let Some(edit) = previous.edit {
            let run = self.chat.get(id).unwrap().schedule.as_ref().unwrap().runs;
            if let Err(e) = edit.reserve(&self.chat.file, run) {
                let t = self.chat.get_mut(id).unwrap();
                t.schedule.as_mut().unwrap().paused = true;
                t.notice = e.into();
                self.save_chat();
                return Err(e);
            }
            self.run_turn(id, api, request, None, Some(edit), cx);
        } else {
            self.start_run(id, api, request, cx);
        }
        Ok(())
    }

    fn add_schedule(&mut self, input: &str) -> Result<u64> {
        let source = self.conversation();
        let (edit, cadence, prompt) = if let ("agent", args) = take(input) {
            if !source.links.is_empty() || source.schedule.is_some() {
                return Err("Use a regular project chat without links for scheduled edits.");
            }
            let root = source
                .project
                .as_ref()
                .map(|p| &p.path)
                .or(source.folder.as_ref())
                .ok_or("Select a repository or local folder first.")?;
            let (edit, cadence, prompt) = edit::Edit::parse(args, root)?;
            (Some(edit), cadence, prompt)
        } else {
            let (cadence, prompt) = Cadence::parse(input).ok_or(USAGE)?;
            (None, cadence, prompt)
        };
        let next = cadence.next(&Zoned::now(), None).ok_or(USAGE)?;
        let number = self
            .chat
            .store
            .threads
            .iter()
            .filter_map(|t| t.schedule.as_ref().map(|j| j.number))
            .max()
            .unwrap_or_default()
            .checked_add(1)
            .ok_or(USAGE)?;
        let source = self.conversation();
        if source.temporary {
            return Err("Schedules persist across restarts. Create one from a saved chat.");
        }
        if !source.workplan.is_empty() {
            return Err(
                "Create schedules in a chat without tasks, goals or extra workspace folders.",
            );
        }
        if source.pending_files > 0
            || !source.files.is_empty()
            || !source.deferred_files.is_empty()
            || source.links.iter().any(|link| link.starts_with("file:"))
        {
            return Err(
                "Remove local file attachments before scheduling. Choose a folder or GitHub sources instead.",
            );
        }
        let auto = self.uses_auto(source);
        let (provider, model) = if auto {
            self.route_model(
                if edit.is_some() {
                    Mode::Agent
                } else {
                    Mode::Ask
                },
                prompt,
                false,
            )
        } else {
            self.chat_model(source)
        };
        let request = QueuedPrompt {
            reply_to: None,
            provider: provider.into(),
            model: model.into(),
            effort: self.chat_effort(provider, model).into(),
            prompt: prompt.into(),
        };
        // Do not transfer chat history, permissions, review actions or tree
        // ownership. An existing worktree can only be read as a plain folder.
        let mut t = Thread {
            id: self.chat.next_id(),
            auto_model: auto,
            title: format!("Scheduled · {}", title(prompt)),
            mode: Mode::Ask,
            provider: request.provider.clone(),
            model: request.model.clone(),
            links: source.links.clone(),
            folder: source
                .tree
                .as_ref()
                .map(|tree| tree.path.clone())
                .or_else(|| source.folder.clone()),
            project: source.project.clone().filter(|_| source.tree.is_none()),
            ..Default::default()
        };
        if edit.is_some() {
            t.mode = Mode::Agent;
            t.folder = source.folder.clone();
            t.project = source.project.clone();
        }
        self.validate_run(&t, provider)?;
        t.schedule = Some(Job {
            auto,
            edit,
            number,
            cadence,
            next: Some(next),
            paused: false,
            request,
            project: t.project.clone(),
            folder: t.folder.clone(),
            links: t.links.clone(),
            last: None,
            runs: 0,
        });
        let id = t.id;
        t.touch();
        self.chat.store.threads.insert(0, t);
        if self.chat.save().is_err() {
            self.chat.store.threads.remove(0);
            return Err(SAVE_FAILED);
        }
        Ok(id)
    }

    fn manage_schedule(
        &mut self,
        input: &str,
        cx: &mut Context<Self>,
    ) -> Result<(Option<u64>, String)> {
        let (action, arg) = take(input);
        if matches!(action, "" | "list" | "help") {
            let mut lines = vec![USAGE.to_owned(), edit::HELP.to_owned()];
            for t in &self.chat.store.threads {
                if let Some(job) = &t.schedule {
                    let status = job.route(self, t).err().unwrap_or("");
                    lines.push(format!(
                        "{} · {} · {} {status}",
                        job.summary(t),
                        if job.auto {
                            "Auto"
                        } else {
                            &job.request.provider
                        },
                        title(&job.request.prompt)
                    ));
                    if let Some(edit) = &job.edit {
                        lines.push(format!("Files · {}", edit.paths.join(", ")));
                    }
                }
            }
            return Ok((None, lines.join("\n")));
        }
        if matches!(action, "agent" | "in" | "every" | "daily" | "weekly") {
            let id = self.add_schedule(input)?;
            if action == "agent" {
                return Ok((Some(id),"Uses your connected account or Auto. Each start counts once and sends the listed files. Repositories use a worktree. Local folders are edited directly.".into()));
            }
            return Ok((Some(id), "Read-only Ask runs locally while Diffy is open. Missed runs are combined into one. Use /schedule cancel to stop future runs.".into()));
        }
        let id = if arg.is_empty() {
            self.conversation().id
        } else {
            let number = arg.parse::<u64>().map_err(|_| MISSING)?;
            self.chat
                .store
                .threads
                .iter()
                .find(|t| t.schedule.as_ref().is_some_and(|j| j.number == number))
                .map(|t| t.id)
                .ok_or(MISSING)?
        };
        let t = self.chat.get_mut(id).ok_or(MISSING)?;
        let job = t.schedule.as_mut().ok_or(MISSING)?;
        let previous = job.clone();
        let notice = match action {
            "open" => return Ok((Some(id), title(&job.request.prompt))),
            "run" => {
                self.run_schedule(id, true, cx)?;
                return Ok((Some(id), String::new()));
            }
            "cancel" => {
                t.schedule = None;
                "Future runs cancelled. Any active response continues until you stop it."
            }
            "pause" => {
                job.paused = true;
                "Future scheduled runs paused."
            }
            "resume" => {
                if job.exhausted() {
                    return Err("Schedule run limit reached.");
                }
                if job.next.is_none() {
                    return Err(
                        "One-time schedule already dispatched. Use /schedule run to repeat it.",
                    );
                }
                job.paused = false;
                "Schedule resumed. An overdue run starts when this chat is ready."
            }
            _ => return Err(USAGE),
        };
        if self.chat.save().is_err() {
            let thread = self.chat.get_mut(id).unwrap();
            thread.provider.clone_from(&previous.request.provider);
            thread.model.clone_from(&previous.request.model);
            thread.schedule = Some(previous);
            return Err(SAVE_FAILED);
        }
        Ok((None, notice.into()))
    }

    pub(super) fn schedule_command(&mut self, cx: &mut Context<Self>) -> bool {
        let (command, input) = take(&self.conversation().prompt);
        if command != "/schedule" {
            return false;
        }
        let input = input.to_owned();
        match self.manage_schedule(&input, cx) {
            Ok((open, notice)) => {
                self.chat_mut().prompt.clear();
                if let Some(id) = open {
                    self.open_chat(id, TabMode::Foreground, cx);
                }
                if !notice.is_empty() {
                    self.chat_mut().notice = notice;
                }
                self.save_chat();
            }
            Err(error) => self.chat_mut().notice = error.into(),
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(at: i64) -> Zoned {
        Timestamp::from_second(at)
            .unwrap()
            .to_zoned(jiff::tz::TimeZone::UTC)
    }

    #[test]
    fn only_complete_questions_and_valid_intervals_are_scheduled() {
        let (every, prompt) = Cadence::parse(" every 2h  Prüfe den Build\nund die CI ").unwrap();
        assert_eq!(prompt, "Prüfe den Build\nund die CI");
        assert_eq!(every.next(&utc(100), None), Some(7300));
        assert_eq!(every.next(&utc(21750), Some(7300)), Some(28900));
        for invalid in [
            "every 0m hello",
            "every -1h hello",
            "every 1s hello",
            "every 999999999999999999d hello",
            "in 2m",
            "in 2m /agent edit",
            "daily 24:00 hello",
            "daily 1:70 hello",
            "weekly mar 12:00 hello",
        ] {
            assert!(Cadence::parse(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn calendar_skips_past_occurrences_and_respects_local_time() {
        let (daily, _) = Cadence::parse("daily 09:00 summary").unwrap();
        let (weekly, _) = Cadence::parse("weekly FRI 09:00 summary").unwrap();
        // Jan 1, 1970 was a Thursday. An exact match must advance rather
        // than dispatch a second copy of the same occurrence.
        let nine = 9 * 3600;
        assert_eq!(daily.next(&utc(nine - 1), None), Some(nine));
        assert_eq!(daily.next(&utc(nine), Some(nine)), Some(nine + 86400));
        assert_eq!(weekly.next(&utc(nine), None), Some(nine + 86400));
        assert_eq!(
            weekly.next(&utc(nine + 86400), None),
            Some(nine + 8 * 86400)
        );
        let east = Timestamp::from_second(0)
            .unwrap()
            .to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(2)));
        assert_eq!(daily.next(&east, None), Some(7 * 3600));
    }

    #[test]
    fn subscription_schedule_routes_on_each_start_and_honors_limits() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Board {
            settings: json!({"active":"codex","connected":["codex","claude"],"models":{"codex":"a","claude":"b"}}),
            chat: State::load(dir.path().join("jobs.json")),
            ..Default::default()
        };
        b.chat.draft.folder = Some(dir.path().into());
        b.chat.draft.auto_model = true;
        let id = b
            .add_schedule("agent 10 daily 12:00 file.rs Refactor")
            .unwrap();
        let t = b.chat.get(id).unwrap();
        let job = t.schedule.as_ref().unwrap();
        assert_eq!(job.route(&b, t).unwrap(), ("codex", "a"));
        b.usage.insert(
            "codex".into(),
            Ok([
                Some(ai::usage::WindowUsage {
                    used: 100.,
                    reset: None,
                }),
                None,
            ]),
        );
        assert_eq!(job.route(&b, t).unwrap(), ("claude", "b"));
        b.settings["connected"] = json!(["codex"]);
        assert!(job.route(&b, t).is_err());
        b.settings["connected"] = json!(["claude"]);
        b.chat.draft.auto_model = false;
        b.chat.draft.provider = "claude".into();
        let id = b.add_schedule("agent 2 every 2h file.rs Refactor").unwrap();
        let t = b.chat.get(id).unwrap();
        let job = t.schedule.as_ref().unwrap();
        assert_eq!(job.route(&b, t).unwrap().0, "claude");
        b.settings["connected"] = json!(["codex"]);
        b.usage.clear();
        assert!(job.route(&b, t).is_err());
    }

    #[test]
    fn durable_claim_never_replays_or_inherits_authority() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("jobs.json");
        let mut b = Board {
            settings: json!({"active":"codex","connected":["codex"],"models":{"codex":"test"}}),
            chat: State::load(file.clone()),
            ..Default::default()
        };
        b.chat.draft.full_access = true;
        b.chat.draft.capabilities.mcp = true;
        b.chat.draft.native_sessions = true;
        b.chat
            .draft
            .turns
            .push(Turn::request("private".into(), &[], &[]));
        b.chat.draft.temporary = true;
        assert!(b.add_schedule("in 1h status").is_err());
        b.chat.draft.temporary = false;
        let id = b.add_schedule("in 1h status").unwrap();
        let t = b.chat.get_mut(id).unwrap();
        assert!(t.turns.is_empty());
        assert_eq!(t.mode, Mode::Ask);
        let job = t.schedule.as_ref().unwrap().clone();
        let due = job.next.unwrap();
        assert!(job.ready(t, due));
        assert!(!job.ready(t, due - 1));
        t.busy = true;
        assert!(!job.ready(t, due));
        t.busy = false;
        t.pending_input = true;
        assert!(!job.ready(t, due));
        t.pending_input = false;
        t.mode = Mode::Agent;
        assert!(!job.ready(t, due));
        t.mode = Mode::Ask;
        t.capabilities.mcp = true;
        assert!(!job.ready(t, due));
        t.capabilities.mcp = false;
        t.provider = "claude".into();
        assert!(!job.ready(t, due));
        t.provider = "codex".into();
        let request = t.schedule.as_mut().unwrap().claim(&utc(due), false);
        assert!(request.prompt.ends_with("\nstatus"));
        assert_eq!(request.provider, "codex");
        b.chat.save().unwrap();
        drop(b);
        let mut saved = State::load(file);
        let t = saved.get_mut(id).unwrap();
        let mut job = t.schedule.as_ref().unwrap().clone();
        assert_eq!(job.runs, 1);
        assert!(!job.ready(t, due + 7200));
        job.claim(&utc(due + 7200), true);
        assert_eq!(job.next, None);
        assert!(saved.delete_thread(id).unwrap());
        assert!(saved.get(id).is_none());
    }
}
