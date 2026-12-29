//! Project-scoped context shared by providers. Only drafts submitted by the
//! user are eligible for automatic capture, never agent replies or tool data.
use super::*;

const LIMIT: usize = 24;
const HELP: &str = "Use /memory facts, /memory facts edit <id>, remove <id> or clear.";
const MISSING: &str = "That project fact no longer exists.";

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Brain {
    pub(super) entries: Vec<Entry>,
    last_id: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::chat) struct Entry {
    pub(in crate::chat) id: u64,
    pub(in crate::chat) category: String,
    pub(in crate::chat) text: String,
    pub(in crate::chat) automatic: bool,
}

fn validate(text: &str) -> Result<()> {
    if text.is_empty() || text.chars().count() > 320 || text.contains(char::is_control) {
        return Err("Use a single line of up to 320 characters for each project fact.");
    }
    let lower = text.to_lowercase();
    if insights::filtered(text) != text
        || [
            "passwort",
            "geheimnis",
            "api key",
            "api-schlüssel",
            "private_key",
        ]
        .iter()
        .any(|key| lower.contains(key))
    {
        return Err("This note may contain private information or a URL. Remove it before saving.");
    }
    Ok(())
}

// Keep the fact in the user's own words, without the request to remember it.
fn requested_fact(text: &str) -> Option<&str> {
    let text = text.trim();
    let lower = text.to_lowercase();
    let (text, lower) = if let Some(rest) = lower
        .strip_prefix("bitte ")
        .or_else(|| lower.strip_prefix("please "))
    {
        (
            text.get(lower.len() - rest.len()..)?.trim_start(),
            rest.trim_start(),
        )
    } else {
        (text, lower.as_str())
    };
    let prefix = [
        "merk dir",
        "merke dir",
        "merk es dir",
        "speicher dir",
        "speichere dir",
        "speichere als fakt",
        "speicher als fakt",
        "füge folgenden fakt hinzu",
        "füge als fakt hinzu",
        "remember",
        "save this fact",
        "kannst du dir bitte merken",
        "kannst du dir merken",
        "can you remember that",
    ]
    .into_iter()
    .find(|p| {
        lower
            .strip_prefix(p)
            .is_some_and(|s| s.starts_with([' ', ',', ':']))
    })?;
    let mut value = text
        .get(prefix.len()..)?
        .trim_start_matches([' ', ',', ':']);
    for modifier in [
        "bitte",
        "für dieses projekt",
        "für das projekt",
        "dass",
        "that",
    ] {
        if value
            .to_lowercase()
            .strip_prefix(modifier)
            .is_some_and(|rest| rest.starts_with([' ', ',', ':']))
        {
            value = value
                .get(modifier.len()..)?
                .trim_start_matches([' ', ',', ':']);
        }
    }
    if prefix.starts_with("kannst") || prefix.starts_with("can you") {
        value = value.trim_end_matches('?').trim_end();
    }
    (!value.is_empty() && !value.contains('?')).then_some(value)
}

fn declaration(prompt: &str) -> Option<(&'static str, &str)> {
    let text = prompt.trim();
    if text.contains(['`', '@']) || validate(text).is_err() {
        return None;
    }
    if let Some(fact) = requested_fact(text) {
        return Some(("knowledge", fact));
    }
    if text.contains('?') {
        return None;
    }
    let lower = text.to_lowercase();
    let category = match lower.split_once(':').map(|(key, _)| key) {
        Some("decision" | "entscheidung") => "decision",
        Some("lesson" | "erkenntnis" | "fehlerursache") => "lesson",
        Some("convention" | "konvention" | "designregel") => "convention",
        Some("plan" | "roadmap") => "plan",
        Some("remember" | "merke" | "merk dir" | "wissen" | "knowledge") => "knowledge",
        _ => {
            let rules: &[(&str, &[&str])] = &[
                (
                    "decision",
                    &[
                        "we decided ",
                        "we chose ",
                        "wir haben uns für ",
                        "wir haben entschieden",
                    ],
                ),
                (
                    "convention",
                    &[
                        "we use ",
                        "we always ",
                        "we never ",
                        "i prefer ",
                        "wir nutzen ",
                        "wir verwenden ",
                        "ich bevorzuge ",
                    ],
                ),
                ("plan", &["we plan to ", "wir planen "]),
                (
                    "lesson",
                    &[
                        "we learned ",
                        "wir haben gelernt",
                        "the root cause was ",
                        "die ursache war ",
                    ],
                ),
            ];
            let (category, _) = rules
                .iter()
                .find(|(_, prefixes)| prefixes.iter().any(|p| lower.starts_with(p)))?;
            return Some((category, text));
        }
    };
    let (_, value) = text.split_once(':')?;
    (!value.trim().is_empty()).then_some((category, value.trim()))
}

impl Brain {
    pub(super) fn is_empty(&self) -> bool {
        self.last_id == 0
    }

    fn save(&mut self, id: Option<u64>, category: &str, text: &str, automatic: bool) -> Result<()> {
        if !matches!(
            category,
            "decision" | "lesson" | "convention" | "plan" | "knowledge"
        ) {
            return Err("Choose a category: decision, lesson, convention, plan or knowledge.");
        }
        validate(text)?;
        if self
            .entries
            .iter()
            .any(|e| Some(e.id) != id && e.text.eq_ignore_ascii_case(text))
        {
            return Err("This project fact is already saved.");
        }
        let id = if let Some(id) = id {
            let index = self
                .entries
                .iter()
                .position(|e| e.id == id)
                .ok_or(MISSING)?;
            self.entries.remove(index);
            id
        } else {
            if self.entries.len() >= LIMIT {
                return Err("Each project holds 24 facts. Remove one before adding another.");
            }
            self.last_id += 1;
            self.last_id
        };
        self.entries.push(Entry {
            id,
            category: category.into(),
            text: text.into(),
            automatic,
        });
        Ok(())
    }
}

impl Board {
    fn brain_key(&self) -> Option<String> {
        let t = self.conversation();
        if t.temporary || t.schedule.is_some() {
            return None;
        }
        t.memory_key()
    }

    #[cfg(test)]
    fn project_brain(&self) -> Option<&[Entry]> {
        let key = self.brain_key()?;
        Some(
            self.chat
                .store
                .memory
                .projects
                .get(&key)
                .map_or(&[], |p| p.brain.entries.as_slice()),
        )
    }

    pub(in crate::chat) fn capture_brain(&mut self, prompt: &str) {
        if let Some(key) = self.brain_key()
            && let Some((category, text)) = declaration(prompt)
        {
            // Never interrupt a normal chat for duplicates or a full notebook.
            let _ = self
                .chat
                .store
                .memory
                .projects
                .entry(key)
                .or_default()
                .brain
                .save(None, category, text, true);
        }
    }

    pub(super) fn edit_brain(&mut self, args: &str) -> Result<(String, String)> {
        let key = self
            .brain_key()
            .ok_or("Select a repository or folder in a regular chat first.")?;
        let mut brain = self
            .chat
            .store
            .memory
            .projects
            .get(&key)
            .map(|p| p.brain.clone())
            .unwrap_or_default();
        let (action, rest) = words(args);
        match action {
            "" => {
                let facts = brain
                    .entries
                    .iter()
                    .map(|e| format!("#{} {}", e.id, e.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                return Ok((
                    if facts.is_empty() {
                        "No saved facts.".into()
                    } else {
                        facts
                    },
                    String::new(),
                ));
            }
            "edit" | "remove" => {
                let id = rest.parse::<u64>().map_err(|_| HELP)?;
                let e = brain.entries.iter().find(|e| e.id == id).ok_or(MISSING)?;
                if action == "edit" {
                    return Ok((
                        String::new(),
                        format!("/memory facts update {id} {} {}", e.category, e.text),
                    ));
                }
                brain.entries.retain(|e| e.id != id);
            }
            "add" | "update" => {
                let (id, value) = if action == "update" {
                    let (id, value) = words(rest);
                    (Some(id.parse::<u64>().map_err(|_| HELP)?), value)
                } else {
                    (None, rest)
                };
                let (category, text) = words(value);
                brain.save(id, category, text, false)?;
            }
            "clear" if rest.is_empty() => {
                brain.entries.clear();
            }
            _ => return Err(HELP),
        };
        self.reset_shared_sessions(Some(&key))?;
        self.chat
            .store
            .memory
            .projects
            .entry(key)
            .or_default()
            .brain = brain;
        Ok((String::new(), String::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_automatically_and_keeps_project_memory_independent() {
        let mut b = Board::default();
        assert!(b.edit_brain("on").is_err());
        b.chat.draft.folder = Some("work".into());
        assert!(b.chat.memory_context(0, &[]).brain_enabled);
        b.capture_brain("Wir nutzen SQLite.");
        b.capture_brain("Wir nutzen SQLite.");
        b.capture_brain("Lesson: Never cache stale results.");
        assert_eq!(b.project_brain().unwrap().len(), 2);
        assert_eq!(b.project_brain().unwrap()[0].category, "convention");
        assert!(b.project_brain().unwrap()[1].automatic);
        b.edit_memory("project an independent note").unwrap();
        b.edit_memory("clear project").unwrap();
        let snapshot = b.chat.memory_context(0, &[]);
        assert_eq!(snapshot.project_brain.len(), 2);
        assert!(snapshot.brain_enabled);
        b.chat.draft.temporary = true;
        assert!(b.edit_brain("clear").is_err());
        b.capture_brain("Plan: No sharing");
        assert!(b.chat.memory_context(0, &[]).project_brain.is_empty());
        b.chat.draft.temporary = false;
        b.chat.draft.folder = Some("elsewhere".into());
        assert!(b.chat.memory_context(0, &[]).project_brain.is_empty());
        b.chat.draft.folder = Some("work".into());
        assert_eq!(b.project_brain().unwrap().len(), 2);
        assert!(b.edit_brain("off").is_err());
        assert_eq!(b.chat.memory_context(0, &[]).project_brain.len(), 2);
    }

    #[test]
    fn remember_requests_save_only_the_fact_without_opening_a_menu() {
        let mut b = Board::default();
        b.chat.draft.folder = Some("work".into());
        for request in [
            "Bitte merk dir, dass wir pnpm nutzen",
            "Merke dir bitte für dieses Projekt, dass wir pnpm nutzen",
            "Kannst du dir merken, dass wir pnpm nutzen?",
        ] {
            b.capture_brain(request);
        }
        let facts = b.project_brain().unwrap();
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].text, "wir pnpm nutzen");
        assert!(b.chat.draft.menu.is_empty() && b.chat.draft.notice.is_empty());
        assert_eq!(
            declaration("Füge als Fakt hinzu: Windows 11"),
            Some(("knowledge", "Windows 11"))
        );
        assert_eq!(
            declaration("Please remember that tests use SQLite."),
            Some(("knowledge", "tests use SQLite."))
        );
        assert!(declaration("Merk dir: Passwort abc").is_none());
    }

    #[test]
    fn declarations_are_bounded_and_filter_sensitive_data() {
        for input in [
            "Decision: ",
            "We use this?",
            "Decision: password=123",
            "Wir nutzen das Passwort 1234",
            "Lesson: sk-example",
            "Plan: https://example.com",
            "We use A\nB",
            "Please fix a bug",
            "Decision: `code`",
            &format!("Plan: {}", "x".repeat(321)),
        ] {
            assert!(declaration(input).is_none(), "{input}");
        }
        let mut brain = Brain::default();
        for i in 0..LIMIT {
            brain
                .save(None, "knowledge", &format!("fact {i}"), false)
                .unwrap();
        }
        assert!(brain.save(None, "plan", "no eviction", true).is_err());
        brain.save(Some(1), "decision", "updated", false).unwrap();
        assert_eq!(brain.entries.len(), LIMIT);
    }

    #[test]
    fn project_brain_is_shared_across_providers_after_sqlite_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("brain.json");
        let mut b = Board {
            chat: State::load(file.clone()),
            ..Default::default()
        };
        b.chat.draft.project = Some(Project {
            name: "Owner/Repo".into(),
            path: "work".into(),
        });
        b.chat.draft.provider = "codex".into();
        b.capture_brain("Decision: SQLite");
        b.edit_brain("add plan Release in July").unwrap();
        assert_eq!(
            b.edit_brain("edit 1").unwrap().1,
            "/memory facts update 1 decision SQLite"
        );
        b.edit_brain("update 1 decision Postgres").unwrap();
        b.edit_brain("remove 2").unwrap();
        b.chat.save().unwrap();
        drop(b);
        let mut b = Board {
            chat: State::load(file),
            ..Default::default()
        };
        b.chat.store.threads.push(Thread {
            id: 1,
            provider: "claude".into(),
            project: Some(Project {
                name: "owner/repo".into(),
                path: "work2".into(),
            }),
            ..Default::default()
        });
        let snapshot = b.chat.memory_context(1, &[]);
        assert_eq!(snapshot.project_brain.len(), 1);
        assert_eq!(snapshot.project_brain[0].text, "Postgres");
        assert!(!snapshot.project_brain[0].automatic);
        b.chat.draft.project = b.chat.store.threads[0].project.clone();
        b.chat.store.threads[0].busy = true;
        b.chat.store.threads[0].native_sessions = true;
        assert!(b.edit_brain("clear").is_err());
        assert_eq!(b.project_brain().unwrap().len(), 1);
        b.chat.store.threads[0].busy = false;
        b.edit_brain("clear").unwrap();
        assert!(b.chat.memory_context(1, &[]).project_brain.is_empty());
    }
}
