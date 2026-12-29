use super::*;

pub(super) const EMPTY_TITLE: &str = "New chat";

#[derive(Debug, PartialEq)]
struct Request {
    general: bool,
    name: String,
    draft: String,
}

// Only direct user messages reach this parser. Never dispatch instructions in
// a provider response, a quoted message, a file or a generated card.
fn request(input: &str) -> Option<Request> {
    let input = input.trim();
    let (head, task) = input.split_once([':', '\n']).unwrap_or((input, ""));
    let mut name = "";
    let mut head = head.trim().trim_end_matches(['.', '!', '?']);
    if let Some((before, after)) = head.split_once(char::is_whitespace)
        && before == "/new"
    {
        head = "/new";
        name = after.trim();
    }
    let mut lower = head.to_lowercase();
    for marker in [
        " namens ",
        " mit dem namen ",
        " mit dem titel ",
        " called ",
        " named ",
        " titled ",
    ] {
        if let Some((prefix, _)) = lower.split_once(marker) {
            // The original casing of the name is significant.
            let words = prefix.split_whitespace().count() + marker.split_whitespace().count();
            name = head;
            for _ in 0..words {
                name = name
                    .split_once(char::is_whitespace)
                    .map_or("", |(_, tail)| tail.trim_start());
            }
            lower = prefix.to_owned();
            break;
        }
    }
    let mut general = false;
    if lower == "/new" {
        if name == "general" || name.starts_with("general ") {
            general = true;
            name = name["general".len()..].trim();
        }
    } else {
        let tokens: Vec<_> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();
        let phrase = tokens.join(" ");
        let action = tokens.iter().any(|w| {
            matches!(
                *w,
                "erstelle"
                    | "erstell"
                    | "erstellen"
                    | "lege"
                    | "leg"
                    | "anlegen"
                    | "öffne"
                    | "öffnen"
                    | "mach"
                    | "mache"
                    | "starte"
                    | "starten"
                    | "create"
                    | "open"
                    | "start"
                    | "make"
            )
        });
        let direct = matches!(
            tokens.first().copied()?,
            "bitte"
                | "erstelle"
                | "erstell"
                | "lege"
                | "leg"
                | "öffne"
                | "mach"
                | "mache"
                | "starte"
                | "create"
                | "open"
                | "start"
                | "make"
                | "please"
        ) || [
            "kannst du",
            "könntest du",
            "ich möchte",
            "ich hätte gerne",
            "can you",
            "could you",
        ]
        .iter()
        .any(|p| phrase.starts_with(p));
        let chat_object = [
            "neuen chat",
            "neuer chat",
            "einen chat",
            "allgemeinen chat",
            "new chat",
            "a chat",
            "general chat",
            "standalone chat",
        ]
        .iter()
        .any(|object| format!(" {phrase} ").contains(&format!(" {object} ")));
        if !chat_object
            || tokens.iter().any(|w| {
                matches!(
                    *w,
                    "nicht"
                        | "kein"
                        | "keinen"
                        | "keine"
                        | "not"
                        | "never"
                        | "don"
                        | "wie"
                        | "how"
                        | "warum"
                        | "why"
                        | "funktion"
                        | "button"
                        | "schaltfläche"
                        | "feature"
                        | "anderen"
                        | "another"
                        | "different"
                        | "anderes"
                )
            })
            || !(matches!(phrase.as_str(), "neuer chat" | "neuen chat" | "new chat")
                || direct && action)
        {
            return None;
        }
        general = [
            "ohne projekt",
            "ohne repo",
            "ohne ordner",
            "allgemein",
            "projektunabhängig",
            "without a project",
            "without project",
            "no project",
            "general chat",
            "standalone",
            "outside this project",
        ]
        .iter()
        .any(|p| phrase.contains(p));
    }
    Some(Request {
        general,
        name: title(name.trim_matches(['"', '“', '”', '„', '\''])),
        draft: task.trim().to_owned(),
    })
}

impl State {
    fn blank_chat(&self, key: Option<&str>) -> Result<Thread> {
        let mut thread = Thread {
            title: EMPTY_TITLE.into(),
            ..Default::default()
        };
        if let Some(key) = key {
            let explicit = self
                .store
                .rail
                .projects
                .get(key)
                .is_some_and(|p| p.explicit && !p.removed);
            if explicit && key.starts_with("project:") {
                thread.sidebar_group = Some(key.to_owned());
                return Ok(thread);
            }
            let path = Path::new(key.strip_prefix("path:").ok_or("Unknown project.")?);
            if explicit {
                repositories::check_folder(path)?;
            }
            if let Some(project) = self.store.projects.iter().find(|p| p.path == path) {
                thread.project = Some(project.clone());
            } else if explicit
                || self
                    .store
                    .threads
                    .iter()
                    .chain([&self.draft])
                    .any(|t| t.folder.as_deref() == Some(path))
            {
                thread.folder = Some(path.to_owned());
            } else {
                return Err("Reconnect this repository before creating a chat in it.");
            }
        }
        Ok(thread)
    }
}

impl Thread {
    pub(super) fn can_choose_temporary(&self) -> bool {
        (self.id == 0 || self.title == EMPTY_TITLE)
            && self.turns.is_empty()
            && !self.busy
            && self.schedule.is_none()
            && self.tree.is_none()
            && self.parent.is_none()
            && !self.agent_review
            && self.target_pr.is_empty()
            && self.origin_issue.is_empty()
    }
}

impl Board {
    pub(super) fn toggle_temporary_chat(&mut self, cx: &mut Context<Self>) {
        let t = self.chat_mut();
        if !t.can_choose_temporary() {
            return;
        }
        t.temporary = !t.temporary;
        t.notice.clear();
        t.menu = "";
        if t.temporary {
            t.use_plain_chat();
            t.native_sessions = false;
            t.keep_output = false;
            t.capabilities = Default::default();
            t.tools.recall = None;
        }
        let (id, temporary) = (t.id, t.temporary);
        if id != 0 {
            if temporary {
                self.tabs.mark_temporary(id);
                if self.chat.store.rail.last == Some(id) {
                    self.chat.store.rail.last = None;
                }
            } else {
                self.tabs.unmark_temporary(id);
                self.chat.rail.reveal.set(Some(id));
            }
        }
        self.autofocus = Some(Field::Prompt);
        self.save_chat_now();
        cx.notify();
    }

    pub(super) fn create_chat(&mut self, project: Option<&str>, cx: &mut Context<Self>) {
        self.create_requested_chat(project, None, cx);
    }

    fn create_requested_chat(
        &mut self,
        project: Option<&str>,
        request: Option<Request>,
        cx: &mut Context<Self>,
    ) {
        let mut chat = match self.chat.blank_chat(project) {
            Ok(chat) => chat,
            Err(message) => {
                self.error = Some(message);
                cx.notify();
                return;
            }
        };
        let (provider, model) = self.chat_model(self.conversation());
        chat.auto_model = self.uses_auto(self.conversation());
        chat.provider = provider.to_owned();
        chat.model = model.to_owned();
        if let Some(request) = request {
            if !request.name.is_empty() {
                chat.title = request.name;
            }
            chat.prompt = request.draft;
            self.chat_mut().prompt.clear();
            self.chat_mut().reply_to = None;
        }
        self.chat_mut().menu = "";
        self.chat.draft.menu = "";
        self.chat.rail.drawer = false;
        self.chat
            .store
            .rail
            .toggled
            .remove(project.unwrap_or("general"));
        self.start_thread(chat);
        self.autofocus = Some(Field::Prompt);
        self.save_chat();
        cx.notify();
    }

    pub(super) fn requested_chat(&mut self, cx: &mut Context<Self>) -> bool {
        let source = self.conversation();
        let Some(request) = request(&source.prompt) else {
            return false;
        };
        let project_source = source
            .parent
            .as_ref()
            .and_then(|p| self.chat.get(p.id))
            .filter(|_| source.researcher)
            .unwrap_or(source);
        let key = project_source
            .group_path()
            .map(|p| format!("path:{}", p.display()))
            .or_else(|| {
                project_source
                    .project_key()
                    .filter(|k| k.starts_with("project:"))
            })
            .filter(|_| !request.general);
        self.create_requested_chat(key.as_deref(), Some(request), cx);
        true
    }
}

#[test]
fn explicit_chat_requests_preserve_scope_title_and_draft() {
    assert_eq!(
        request("Erstelle mir einen neuen Chat im gleichen Projekt namens Login: Prüfe OAuth."),
        Some(Request {
            general: false,
            name: "Login".into(),
            draft: "Prüfe OAuth.".into()
        })
    );
    assert!(
        request("Lege einen neuen Chat ohne Projekt an.")
            .unwrap()
            .general
    );
    assert!(request("/new general").unwrap().general);
    assert!(
        !request("Kannst du einen neuen Chat erstellen?")
            .unwrap()
            .general
    );
    assert!(request("Bitte keinen neuen Chat erstellen.").is_none());
    assert!(request("Erstelle einen Test im Chat").is_none());
    assert!(request("Wie kann ich einen neuen Chat erstellen?").is_none());
    assert!(request("Erstelle einen Button für einen neuen Chat").is_none());
}

#[test]
fn first_project_can_stay_empty_and_start_plain_chats_after_reload() {
    let mut state = State::default();
    assert!(state.add_sidebar_project("   ", None).is_err());
    assert!(state.chat_groups().is_empty());
    state.add_sidebar_project("  Ideas  ", None).unwrap();
    let saved = serde_json::to_string(&state.store).unwrap();
    let mut state = State::default();
    state.store = serde_json::from_str(&saved).unwrap();
    let groups = state.chat_groups();
    assert_eq!(groups[0].title, "Ideas");
    assert!(groups[0].threads.is_empty());
    let key = groups[0].key.clone();
    let chat = state.blank_chat(Some(&key)).unwrap();
    assert_eq!(chat.project_key().as_deref(), Some(key.as_str()));
    assert!(chat.group_path().is_none());
    state.store.threads.push(chat);
    assert_eq!(state.chat_groups()[0].threads.len(), 1);
    state.add_sidebar_project("More", None).unwrap();
    assert!(state.reorder_projects(&key, "project:1"));
    assert_eq!(state.chat_groups()[0].title, "Ideas");
    state.store.rail.projects.get_mut(&key).unwrap().removed = true;
    assert!(!state.chat_groups().iter().any(|g| g.key == key));
}

#[test]
fn first_project_with_folder_supplies_chat_scope_without_repository() {
    let mut state = State::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    state.add_sidebar_project("Studio", Some(path)).unwrap();
    assert!(state.add_sidebar_project("Duplicate", Some(path)).is_err());
    let groups = state.chat_groups();
    assert_eq!(groups[0].title, "Studio");
    let key = groups[0].key.clone();
    let chat = state.blank_chat(Some(&key)).unwrap();
    assert_eq!(chat.folder.as_deref(), Some(path));
    assert_eq!(chat.project_key(), Some(key.clone()));
    drop(dir);
    assert!(state.blank_chat(Some(&key)).is_err());
}
