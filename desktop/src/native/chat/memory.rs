//! User-managed context. Memory commands never start a provider request.
use super::*;

mod brain;
mod history;
mod stack;
pub(super) use brain::Entry;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Library {
    personal: String,
    projects: BTreeMap<String, ProjectNotes>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct ProjectNotes {
    project: String,
    knowledge: String,
    brain: brain::Brain,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ThreadMemory {
    note: String,
    compact_until: usize,
}

impl ThreadMemory {
    pub(super) fn fork(&self) -> Self {
        Self {
            note: self.note.clone(),
            compact_until: 0,
        }
    }
}

/// Prepared on the UI thread. History selection happens on the worker.
#[derive(Default, Serialize)]
pub(super) struct Snapshot {
    #[serde(skip_serializing_if = "String::is_empty")]
    personal: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    project: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    knowledge: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    project_brain: Vec<Entry>,
    #[serde(skip)]
    pub(super) brain_enabled: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    chat: String,
    #[serde(skip)]
    compact_until: usize,
}

impl Thread {
    fn memory_key(&self) -> Option<String> {
        if let Some(repo) = &self.project {
            return Some(format!("repo:{}", repo.name.to_ascii_lowercase()));
        }
        self.folder
            .as_ref()?
            .to_str()
            .map(|s| format!("folder:{s}"))
    }
}

impl State {
    pub(super) fn memory_context(&self, id: u64, turns: &[Turn]) -> Snapshot {
        let t = self.get(id).unwrap_or(&self.draft);
        // A delegated chat can have a prefix from its parent.
        let offset = turns.len().saturating_sub(t.turns.len());
        let mut snapshot = Snapshot {
            chat: t.memory.note.clone(),
            ..Default::default()
        };
        if t.memory.compact_until > 0 {
            snapshot.compact_until = offset + t.memory.compact_until.min(t.turns.len());
        }
        if !t.temporary && t.schedule.is_none() {
            let library = &self.store.memory;
            snapshot.personal.clone_from(&library.personal);
            let key = t.memory_key();
            snapshot.brain_enabled = key.is_some();
            if let Some(notes) = key.and_then(|k| library.projects.get(&k)) {
                snapshot.project.clone_from(&notes.project);
                snapshot.knowledge.clone_from(&notes.knowledge);
                snapshot.project_brain.clone_from(&notes.brain.entries);
            }
        }
        snapshot
    }

    fn context_report(&self, t: &Thread) -> String {
        let turns = if t.id == 0 {
            Vec::new()
        } else {
            self.context_turns(t.id)
        };
        let snapshot = self.memory_context(t.id, &turns);
        let packed = snapshot.pack(&turns, 0);
        let notes = [
            &snapshot.chat,
            &snapshot.personal,
            &snapshot.project,
            &snapshot.knowledge,
        ]
        .into_iter()
        .map(|s| s.chars().count())
        .sum::<usize>()
            + snapshot
                .project_brain
                .iter()
                .map(|e| e.text.chars().count())
                .sum::<usize>();
        let sources = t.links.len() + t.files.len() + t.deferred_files.len();
        let session = if t.native_sessions && t.native_session.is_some() {
            "Native session available. This is the fallback context."
        } else {
            "Next fresh request, before your new message."
        };
        format!(
            "{session} Recent history {}/{} characters · {} older messages condensed · {} omitted · {notes} memory characters · {sources} sources (up to {} characters each for text). /compact · /memory · /session",
            packed.recent_chars,
            history::RECENT,
            packed.condensed,
            packed.omitted,
            attachments::budget(sources)
        )
    }
}

const HELP: &str = "Use /memory personal, project, knowledge or chat to review a note. Add text to replace it. /memory clear <scope> removes it. Notes are included in matching requests to your selected provider.";
const SESSION_HELP: &str = "Use /session on, off or reset. Native sessions store transcripts separately in the CLI. Disabling, resetting or deleting this chat does not erase those copies.";

fn words(input: &str) -> (&str, &str) {
    input
        .trim()
        .split_once(char::is_whitespace)
        .map_or((input.trim(), ""), |(head, tail)| (head, tail.trim()))
}

impl Board {
    /// Recognized commands, including invalid arguments, are always local.
    pub(super) fn memory_command(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((command, args)) = self
            .conversation()
            .prompt
            .trim()
            .strip_prefix('/')
            .map(words)
            .filter(|(cmd, _)| {
                matches!(*cmd, "brain" | "memory" | "context" | "compact" | "session")
            })
        else {
            return false;
        };
        let input = (command.to_owned(), args.to_owned());
        match self.apply_memory_command(&input.0, &input.1) {
            Ok((notice, draft)) => {
                let t = self.chat_mut();
                t.notice = notice;
                t.prompt = draft;
                t.menu = "";
                self.save_chat_now();
            }
            Err(message) => self.chat_mut().notice = message.into(),
        }
        self.autofocus = Some(Field::Prompt);
        cx.notify();
        true
    }

    fn apply_memory_command(&mut self, command: &str, args: &str) -> Result<(String, String)> {
        let t = self.conversation();
        if command == "context" {
            if !args.is_empty() {
                return Err("Use /context without arguments.");
            }
            return Ok((self.chat.context_report(t), String::new()));
        }
        if t.busy {
            return Err("Wait for the current run to finish before changing context.");
        }
        // Old drafts may still contain /brain. Keep those commands local.
        if command == "brain" || (command == "memory" && words(args).0 == "facts") {
            return self.edit_brain(if command == "brain" {
                args
            } else {
                words(args).1
            });
        }
        let notice = match command {
            "session" => {
                if !args.is_empty() {
                    let t = self.chat_mut();
                    match args {
                        "on" if t.temporary => {
                            return Err("Temporary chats cannot save native sessions.");
                        }
                        "on" => t.native_sessions = true,
                        "off" => {
                            t.native_sessions = false;
                            t.native_session = None;
                        }
                        "reset" => t.native_session = None,
                        _ => return Err(SESSION_HELP),
                    }
                }
                let t = self.conversation();
                let state = if !t.native_sessions {
                    "off"
                } else if t.native_session.is_some() {
                    "on"
                } else {
                    "on, next run starts fresh"
                };
                format!("Native session {state}. {SESSION_HELP}")
            }
            "compact" => {
                let t = self.chat_mut();
                t.memory.compact_until = match args {
                    "reset" => 0,
                    "" if t.turns.is_empty() => return Err("No messages to compact yet."),
                    "" => t.turns.len(),
                    _ => return Err("Use /compact or /compact reset."),
                };
                t.native_session = None;
                if args.is_empty() {
                    "Next run uses excerpts of earlier messages. The full chat is unchanged. /compact reset restores automatic selection.".into()
                } else {
                    "Automatic history selection restored.".into()
                }
            }
            "memory" => return self.edit_memory(args),
            _ => return Err(HELP),
        };
        Ok((notice, String::new()))
    }

    fn edit_memory(&mut self, args: &str) -> Result<(String, String)> {
        let t = self.conversation();
        let (mut scope, mut value) = words(args);
        if scope.is_empty() {
            return Ok((HELP.into(), String::new()));
        }
        let clear = scope == "clear";
        if clear {
            (scope, value) = words(value);
            if !value.is_empty() {
                return Err(HELP);
            }
        }
        if !matches!(scope, "chat" | "personal" | "project" | "knowledge") {
            return Err(HELP);
        }
        if scope != "chat" && t.temporary {
            return Err("Temporary chats only use /memory chat.");
        }
        if scope != "chat" && t.schedule.is_some() {
            return Err("Scheduled chats only use /memory chat.");
        }
        let key = t.memory_key();
        if matches!(scope, "project" | "knowledge") && key.is_none() {
            return Err("Choose a repository or folder before using project notes.");
        }
        if value.is_empty() && !clear {
            let snapshot = self.chat.memory_context(t.id, &t.turns);
            let existing = match scope {
                "personal" => snapshot.personal,
                "project" => snapshot.project,
                "knowledge" => snapshot.knowledge,
                _ => snapshot.chat,
            };
            return Ok((String::new(), format!("/memory {scope} {existing}")));
        }
        if scope == "knowledge" {
            if value.chars().count() > 12000 {
                return Err("Project knowledge is limited to 12,000 characters.");
            }
        } else if value.chars().count() > 3000 {
            return Err("Each memory note is limited to 3,000 characters.");
        }
        if scope == "chat" {
            let t = self.chat_mut();
            t.memory.note = value.into();
            t.native_session = None;
        } else {
            self.reset_shared_sessions(if scope == "personal" {
                None
            } else {
                key.as_deref()
            })?;
            let store = &mut self.chat.store;
            if scope == "personal" {
                store.memory.personal = value.into();
            } else {
                let key = key.unwrap();
                let projects = &mut store.memory.projects;
                let notes = projects.entry(key.clone()).or_default();
                if scope == "project" {
                    notes.project = value.into();
                } else {
                    notes.knowledge = value.into();
                }
                if notes.project.is_empty() && notes.knowledge.is_empty() && notes.brain.is_empty()
                {
                    projects.remove(&key);
                }
            }
        }
        Ok((String::new(), String::new()))
    }

    // Resuming an affected CLI session could reintroduce removed information.
    fn reset_shared_sessions(&mut self, project: Option<&str>) -> Result<()> {
        let applies = |thread: &Thread| {
            !thread.temporary
                && thread.schedule.is_none()
                && project.is_none_or(|key| thread.memory_key().as_deref() == Some(key))
        };
        let threads = &mut self.chat.store.threads;
        if threads
            .iter()
            .any(|t| t.busy && t.native_sessions && applies(t))
        {
            return Err("Wait for affected native sessions to finish before editing shared notes.");
        }
        for thread in threads.iter_mut().filter(|t| applies(t)) {
            thread.native_session = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_scoped_and_temporary_chats_cannot_read_shared_notes() {
        let mut b = Board::default();
        b.edit_memory("personal prefer metric").unwrap();
        b.edit_memory("chat current task").unwrap();
        assert!(b.edit_memory("project no folder").is_err());
        b.chat.draft.folder = Some("workspace".into());
        b.edit_memory("project use cargo").unwrap();
        b.edit_memory("knowledge deployment guide").unwrap();
        let note = b.chat.memory_context(0, &[]);
        assert_eq!(note.personal, "prefer metric");
        assert_eq!(note.chat, "current task");
        assert_eq!(note.project, "use cargo");
        assert_eq!(note.knowledge, "deployment guide");
        b.chat.draft.folder = Some("other".into());
        assert!(b.chat.memory_context(0, &[]).project.is_empty());
        b.chat.draft.folder = Some("workspace".into());
        b.chat.draft.temporary = true;
        let temporary = b.chat.memory_context(0, &[]);
        assert!(
            temporary.personal.is_empty()
                && temporary.project.is_empty()
                && temporary.knowledge.is_empty()
        );
        assert!(b.edit_memory("personal").is_err());
        assert!(b.apply_memory_command("session", "on").is_err());
        b.chat.draft.temporary = false;
        assert_eq!(
            b.edit_memory("project").unwrap().1,
            "/memory project use cargo"
        );
        b.edit_memory("clear project").unwrap();
        assert!(b.chat.memory_context(0, &[]).project.is_empty());
        assert_eq!(b.chat.memory_context(0, &[]).knowledge, "deployment guide");
        assert!(b.edit_memory("clear chat typo").is_err());
    }

    #[test]
    fn notes_and_compaction_survive_sqlite_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chat-test.json");
        let mut b = Board {
            chat: State::load(file.clone()),
            ..Default::default()
        };
        b.chat.draft.folder = Some("project".into());
        b.edit_memory("personal remember this").unwrap();
        b.edit_memory("project two words").unwrap();
        b.edit_memory("chat only here").unwrap();
        b.chat
            .draft
            .turns
            .push(Turn::request("hello".into(), &[], &[]));
        b.apply_memory_command("compact", "").unwrap();
        let mut thread = std::mem::take(&mut b.chat.draft);
        thread.id = 1;
        b.chat.store.threads.push(thread);
        b.chat.save().unwrap();
        drop(b);
        let state = State::load(file);
        let t = state.get(1).unwrap();
        let snapshot = state.memory_context(1, &t.turns);
        assert_eq!(snapshot.chat, "only here");
        assert_eq!(snapshot.personal, "remember this");
        assert_eq!(snapshot.project, "two words");
        assert_eq!(snapshot.compact_until, 1);
        assert_eq!(t.memory.fork().compact_until, 0);
    }
}
