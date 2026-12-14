use super::*;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
pub(super) const PROMPT_HEIGHT: f32 = 76.;
mod attachments;
mod changes;
mod context;
mod editor;
mod interface;
mod picker;
mod projects;
mod repositories;
mod worktree;
use projects::{Project, Tree};

#[derive(Default, Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
enum Mode {
    Ask,
    Plan,
    #[default]
    Agent,
}
#[derive(Serialize, Deserialize, Clone)]
struct Turn {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    steps: Vec<(usize, String)>,
    #[serde(skip)]
    details: BTreeMap<usize, String>,
    user: bool,
    text: String,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Thread {
    id: u64,
    title: String,
    pinned: bool,
    turns: Vec<Turn>,
    links: Vec<String>,
    project: Option<Project>,
    tree: Option<Tree>,
    generation: u64,
    mode: Mode,
    provider: String,
    model: String,
    pushed: String,
    pr: String,
    pub base: String,
    pub message: String,
    #[serde(skip)]
    pub commit_message: String,
    #[serde(skip)]
    commit_state: changes::CommitState,
    #[serde(skip)]
    pub prompt: String,
    #[serde(skip)]
    files: Vec<attachments::Attachment>,
    #[serde(skip)]
    pending_files: usize,
    #[serde(skip)]
    pub search: String,
    #[serde(skip)]
    pub menu: &'static str,
    #[serde(skip)]
    busy: bool,
    #[serde(skip)]
    reading_done: bool,
    #[serde(skip)]
    partial: ai::chat_cli::Progress,
    #[serde(skip)]
    notice: String,
    #[serde(skip)]
    diff: String,
    #[serde(skip)]
    live: worktree::Live,
    #[serde(skip)]
    cancel: Option<Arc<AtomicBool>>,
}
#[derive(Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    editor: String,
    projects: Vec<Project>,
    threads: Vec<Thread>,
}
#[derive(Default)]
pub(super) struct State {
    file: PathBuf,
    store: Store,
    draft: Thread,
    watch: Option<(u64, usize, bool, gpui::Task<()>)>,
    editors: Vec<editor::Editor>,
    catalogs: HashMap<String, picker::Catalog>,
    pub completed: HashSet<u64>,
    target_id: u64,
    menu_position: gpui::Point<gpui::Pixels>,
    pub rename: String,
    pub repo_name: String,
    status: String,
    scanning: bool,
}
impl Drop for State {
    fn drop(&mut self) {
        for t in &self.store.threads {
            if let Some(c) = &t.cancel {
                c.store(true, Ordering::Relaxed);
            }
        }
    }
}
impl State {
    pub fn load(file: PathBuf) -> Self {
        let mut state = Self::default();
        state.editors = editor::detect();
        if let Ok(bytes) = std::fs::read(&file) {
            match serde_json::from_slice(&bytes) {
                Ok(v) => state.store = v,
                Err(_) => {
                    state.status =
                        "Cannot read chat history. Back up the chat file and restart.".into();
                    return state;
                }
            }
        }
        state.file = file;
        state
    }
    fn save(&self) -> std::io::Result<()> {
        let dir = self
            .file
            .parent()
            .ok_or_else(|| std::io::Error::other("Missing chat directory"))?;
        std::fs::create_dir_all(dir)?;
        let f = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(f.as_file(), &self.store)?;
        f.persist(&self.file)?;
        Ok(())
    }
    fn delete_thread(&mut self, id: u64) -> std::io::Result<bool> {
        let Some(index) = self
            .store
            .threads
            .iter()
            .position(|t| t.id == id && !t.busy)
        else {
            return Ok(false);
        };
        let thread = self.store.threads.remove(index);
        if let Err(error) = self.save() {
            self.store.threads.insert(index, thread);
            return Err(error);
        }
        self.completed.remove(&id);
        Ok(true)
    }
    fn get(&self, id: u64) -> Option<&Thread> {
        self.store.threads.iter().find(|t| t.id == id)
    }
    fn get_mut(&mut self, id: u64) -> Option<&mut Thread> {
        self.store.threads.iter_mut().find(|t| t.id == id)
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Commit,
    Push,
    Pr,
    Remove,
}
enum Event {
    Tree(Tree),
    Text(ai::chat_cli::Progress),
    Done(Result<ai::chat_cli::Progress>),
}
fn title(prompt: &str) -> String {
    let line = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut s: String = line.chars().take(55).collect();
    if s.len() < line.len() {
        s.push('…');
    }
    s
}
impl Board {
    pub(super) fn read_chat(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.chat.completed.contains(&id) {
            return;
        }
        if let Some(t) = self.chat.get_mut(id) {
            if t.reading_done {
                return;
            }
            t.reading_done = true;
            let turn = t.turns.len();
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_secs(2));
            cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |b, cx| {
                    if b.chat.get(id).is_some_and(|t| t.turns.len() == turn) {
                        b.chat.completed.remove(&id);
                        cx.notify()
                    }
                });
            })
            .detach();
        }
    }
    fn save_chat(&mut self) {
        if self.chat.save().is_err() {
            self.error = Some("Could not save chat history or repository mappings.");
        }
    }
    pub(super) fn chat_mut(&mut self) -> &mut Thread {
        let id = self.tabs.thread_id();
        self.chat
            .store
            .threads
            .iter_mut()
            .find(|t| Some(t.id) == id)
            .unwrap_or(&mut self.chat.draft)
    }
    fn conversation(&self) -> &Thread {
        self.tabs
            .thread_id()
            .and_then(|id| self.chat.get(id))
            .unwrap_or(&self.chat.draft)
    }
    fn attach(&mut self, link: String, cx: &mut Context<Self>) {
        let local = context::parse(&link).and_then(|(name, _)| {
            let mut candidates = self
                .chat
                .store
                .projects
                .iter()
                .filter(|p| p.name.eq_ignore_ascii_case(&name));
            let first = candidates.next()?;
            candidates.next().is_none().then(|| first.clone())
        });
        let t = self.chat_mut();
        if t.links.len() + t.files.len() + t.pending_files >= 8 {
            t.notice = "Attach up to eight sources per chat.".into();
            cx.notify();
            return;
        }
        if !t.links.contains(&link) {
            t.links.push(link);
        }
        if t.project.is_none() && t.tree.is_none() {
            t.project = local;
        }
        t.search.clear();
        t.menu = "";
        self.autofocus = Some(Field::Prompt);
        self.save_chat();
        cx.notify();
    }
    pub(super) fn ask_about(&mut self, url: &str, cx: &mut Context<Self>) {
        self.tabs.visit(None);
        self.tab = 4;
        self.panel.clear();
        if self.chat.draft.prompt.trim().is_empty() {
            self.chat.draft = Thread::default();
        }
        self.attach(url.to_owned(), cx)
    }
    fn open_chat(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(t) = self.chat.get(id) {
            self.tabs.chat(id, t.title.clone());
            self.autofocus = Some(Field::Prompt);
        }
        cx.notify()
    }
    pub(super) fn send_chat(&mut self, full: bool, cx: &mut Context<Self>) {
        if full {
            if self.panel != "full-access"
                || self.chat.target_id != self.conversation().id
                || self.conversation().mode != Mode::Agent
            {
                return;
            }
            self.panel.clear();
            cx.notify();
        }
        let Some(api) = self.api.clone() else {
            return;
        };
        let active = text(&self.settings, "active").to_owned();
        let t = self.conversation();
        if t.busy || t.pending_files > 0 {
            return;
        }
        let prompt = t.prompt.trim().to_owned();
        let provider = if t.provider.is_empty() {
            active.clone()
        } else {
            t.provider.clone()
        };
        if active.is_empty() {
            self.chat_mut().notice = "Enable an AI provider in Settings → AI first.".into();
            cx.notify();
            return;
        }
        if !self.connected(&provider) {
            self.chat_mut().notice =
                "Provider disconnected. Choose a connected model or reconnect in Settings.".into();
            cx.notify();
            return;
        }
        if prompt.is_empty() || prompt.chars().count() > 16000 {
            self.chat_mut().notice = "Enter a message up to 16,000 characters.".into();
            cx.notify();
            return;
        }
        let write = t.mode == Mode::Agent;
        if write && t.project.is_none() {
            self.chat_mut().notice = "Choose a connected local repository for Agent mode.".into();
            cx.notify();
            return;
        }
        if let Some(p) = &t.project
            && !self.chat.store.projects.contains(p)
        {
            self.chat_mut().notice =
                "This repository was disconnected. Reconnect it or select another folder.".into();
            cx.notify();
            return;
        }
        let model = if t.provider.is_empty() {
            text(&self.settings["models"], &provider).to_owned()
        } else {
            t.model.clone()
        };
        if t.id == 0 {
            let mut t = std::mem::take(&mut self.chat.draft);
            t.id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros() as u64;
            t.title = title(&prompt);

            self.tabs.chat(t.id, t.title.clone());
            self.chat.store.threads.insert(0, t);
        }
        if let Some(id) = self.tabs.chat_id() {
            self.chat.completed.remove(&id);
        }
        let t = self.chat_mut();
        let id = t.id;
        t.provider = provider.clone();
        t.model = model.clone();
        t.prompt.clear();
        t.partial = Default::default();
        t.notice.clear();
        t.menu = "";
        t.busy = true;
        t.reading_done = false;
        t.live.confirm = None;
        t.diff.clear();
        t.partial.status("Bereite Anfrage vor");
        t.turns.push(Turn {
            steps: vec![],
            details: Default::default(),
            user: true,
            text: prompt,
        });
        let links = t.links.clone();
        let files = t.files.clone();
        let turns = t.turns.clone();
        let mode = t.mode;
        let project = t.project.clone();
        let base = t.base.trim().to_owned();
        let mut tree = t.tree.clone();
        let generation = t.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        t.cancel = Some(cancel.clone());
        if self.chat.save().is_err() {
            let t = self.chat_mut();
            t.busy = false;
            t.cancel = None;
            t.notice =
                "Could not save this message. Check the configuration directory before retrying."
                    .into();
            cx.notify();
            return;
        }
        let data = self.data.clone();
        let client = api.clone();
        let (tx, rx) = async_channel::unbounded();
        cx.background_spawn(async move {
            let run = || -> Result<ai::chat_cli::Progress> {
                let verified = ai::chat_cli::verify(&provider, &model)?;
                let input =
                    context::prepare(&client, &data, &links, &files, &turns, mode, &cancel)?;
                if cancel.load(Ordering::Relaxed) {
                    return Err("Stopped.");
                }
                if let Some(p) = &project {
                    p.check()?;
                }
                if write && tree.is_none() {
                    let new = project.as_ref().unwrap().create(id, generation, &base)?;
                    tree = Some(new.clone());
                    tx.send_blocking(Event::Tree(new))
                        .map_err(|_| "Session closed.")?;
                }
                let cwd = if let Some(w) = &tree {
                    w.check()?;
                    Some(w.path.clone())
                } else {
                    project.map(|p| p.path)
                };
                ai::chat_cli::chat(
                    ai::chat_cli::Invocation {
                        verified,
                        images: files
                            .iter()
                            .filter_map(|file| match &file.data {
                                attachments::Data::Picture(img) => Some(img.bytes.clone()),
                                _ => None,
                            })
                            .collect(),
                        model,
                        input,
                        cwd,
                        write,
                        full,
                    },
                    &cancel,
                    |s| {
                        let _ = tx.try_send(Event::Text(s));
                    },
                )
            };
            let result = run();
            let _ = tx.try_send(Event::Done(result));
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update(cx, |b, cx| {
                        if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                            return;
                        }
                        let Some(t) = b.chat.get_mut(id) else {
                            return;
                        };
                        let mut persist = true;
                        match event {
                            Event::Tree(tree) => t.tree = Some(tree),
                            Event::Text(s) => {
                                t.partial = s;
                                persist = false;
                            }
                            Event::Done(result) => {
                                t.busy = false;
                                t.cancel = None;
                                t.partial = Default::default();
                                match result {
                                    Ok(text) => {
                                        t.files.clear();
                                        t.turns.push(Turn {
                                            user: false,
                                            text: text.text,
                                            steps: text.steps,
                                            details: text.details,
                                        });
                                        if !b.preferences.muted.contains("chat-done") {
                                            b.chat.completed.insert(id);
                                        }
                                        if b.preferences.chat_sound {
                                            notifications::sound();
                                        }
                                    }
                                    Err(e) => t.notice = e.into(),
                                }
                            }
                        }
                        if persist {
                            b.save_chat();
                            if b.chat.get(id).is_some_and(|t| !t.busy) && b.usage_loading.is_empty()
                            {
                                b.load_usage(cx);
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify()
    }
    fn git_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else {
            return;
        };
        if let Some(w) = &self.conversation().tree
            && !self.chat.store.projects.contains(&w.project)
        {
            self.chat_mut().notice = "Reconnect this project before running Git actions.".into();
            cx.notify();
            return;
        }
        let t = self.chat_mut();
        let Some(tree) = t.tree.clone() else {
            return;
        };
        if t.busy {
            return;
        }
        let id = t.id;
        let message = if action == Action::Commit {
            t.commit_message.trim().to_owned()
        } else {
            t.message.clone()
        };
        let pushed = t.pushed.clone();
        let preview = t.diff.clone();
        t.busy = true;
        t.notice.clear();
        t.live.confirm = None;
        let owner = api.clone();
        let task = cx.background_spawn(async move {
            match action {
                Action::Commit => tree.commit(&message, &preview),
                Action::Push => tree.push(),
                Action::Pr => tree.draft(&api, &message, &pushed),
                Action::Remove => tree.remove().map(|_| String::new()),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                let Some(t) = b.chat.get_mut(id) else {
                    return;
                };
                t.busy = false;
                match result {
                    Err(e) => t.notice = e.into(),
                    Ok(s) => match action {
                        Action::Commit => {
                            t.message = t
                                .commit_message
                                .trim()
                                .lines()
                                .next()
                                .unwrap_or_default()
                                .to_owned();
                            t.reset_commit_message();
                            t.diff.clear();
                            t.notice = format!("Committed {s}");
                            t.pushed.clear();
                        }
                        Action::Push => {
                            t.pushed = s;
                            t.notice = "Branch pushed.".into();
                        }
                        Action::Pr => {
                            t.pr = s;
                            t.notice = "Draft pull request created.".into();
                        }
                        Action::Remove => {
                            t.tree = None;
                            t.live = Default::default();
                            t.diff.clear();
                            t.pushed.clear();
                            t.generation += 1;
                            t.menu = "";
                            t.notice = "Worktree removed. The branch was kept.".into();
                            t.mode = Mode::Ask;
                        }
                    },
                }
                if t.tree.is_none() {
                    b.tabs.close_changes(id);
                }
                if b.tabs.thread_id() == Some(id) {
                    b.chat.watch = None;
                }
                b.save_chat();
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_chats_default_to_agent_and_saved_modes_survive() {
        assert_eq!(State::default().draft.mode, Mode::Agent);
        for mode in [Mode::Ask, Mode::Plan, Mode::Agent] {
            let saved = serde_json::to_vec(&Thread {
                mode,
                ..Default::default()
            })
            .unwrap();
            assert_eq!(serde_json::from_slice::<Thread>(&saved).unwrap().mode, mode);
        }
    }
    #[test]
    fn restart_restores_chat_tab_and_history_but_not_runtime_grants() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chat.json");
        let mut state = State::load(file.clone());
        state.store.threads.push(Thread {
            id: 42,
            title: "Demo".into(),
            pinned: true,
            mode: Mode::Agent,
            turns: vec![Turn {
                steps: vec![],
                details: Default::default(),
                user: true,
                text: "question".into(),
            }],
            links: vec!["https://github.com/o/r/pull/42".into()],
            busy: true,
            menu: "full",
            partial: {
                let mut p = ai::chat_cli::Progress::default();
                p.status("temporary");
                p
            },
            ..Default::default()
        });
        state.save().unwrap();
        let next = State::load(file);
        let t = next.get(42).unwrap();
        assert!(t.pinned);
        assert_eq!(t.turns[0].text, "question");
        assert_eq!(t.links.len(), 1);
        assert!(!t.busy && t.partial.steps.is_empty() && t.menu.is_empty());
    }
    #[test]
    fn deleting_only_removes_the_confirmed_idle_chat_and_rolls_back_on_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chat.json");
        let mut state = State::load(file.clone());
        for id in [1, 2] {
            state.store.threads.push(Thread {
                id,
                busy: id == 1,
                ..Default::default()
            });
        }
        assert!(!state.delete_thread(1).unwrap());
        assert!(!state.delete_thread(3).unwrap());
        state.file = PathBuf::new();
        assert!(state.delete_thread(2).is_err());
        assert!(state.get(2).is_some());
        state.file = file.clone();
        assert!(state.delete_thread(2).unwrap());
        let next = State::load(file);
        assert!(next.get(2).is_none());
        assert!(next.get(1).is_some());
    }
    #[test]
    fn title_is_compact() {
        assert_eq!(title("  test   idea\nplease "), "test idea please");
    }
}
