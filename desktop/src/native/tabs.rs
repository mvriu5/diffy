mod drafts;
mod navigation;
mod strip;
use super::*;
mod commits;
mod files;
mod offline;
mod split;
use motion::Slide;
use split::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TabMode {
    Foreground,
    Background,
}

pub(super) trait TabLink: StatefulInteractiveElement + Sized {
    fn on_middle(
        self,
        cx: &Context<Board>,
        open: impl Fn(&mut Board, &mut Context<Board>) + 'static,
    ) -> Self {
        self.on_aux_click(cx.listener(move |b, event: &gpui::ClickEvent, _, cx| {
            if matches!(event, gpui::ClickEvent::Mouse(click) if click.down.button == gpui::MouseButton::Middle) {
                cx.stop_propagation();
                open(b, cx);
                cx.notify();
            }
        }))
    }

    fn on_tab_click(
        self,
        cx: &Context<Board>,
        open: impl Fn(&mut Board, TabMode, &mut Context<Board>) + 'static,
    ) -> Self {
        let open = std::rc::Rc::new(open);
        let background = open.clone();
        self.on_middle(cx, move |b, cx| background(b, TabMode::Background, cx))
            .on_click(cx.listener(move |b, _, _, cx| open(b, TabMode::Foreground, cx)))
    }
}
impl<T: StatefulInteractiveElement> TabLink for T {}

const PURPLE: u32 = 0xb493fa;

fn pending_merge(item: &V) -> bool {
    item["mergeable"] == "UNKNOWN"
        || item["mergeStateStatus"] == "UNKNOWN"
        || (item["mergeable"] == "MERGEABLE" && item["mergeStateStatus"] == "DIRTY")
        || (item["mergeable"] == "CONFLICTING" && item["mergeStateStatus"] == "CLEAN")
}

fn same_pull_revision(row: &V, update: &V) -> bool {
    ["id", "headRefOid", "baseRefOid"]
        .iter()
        .all(|key| !text(update, key).is_empty() && row[*key] == update[*key])
}

fn merge_changed(row: &V, update: &V) -> bool {
    update["mergeable"].is_string()
        && update["mergeStateStatus"].is_string()
        && same_pull_revision(row, update)
        && (row["mergeable"] != update["mergeable"]
            || row["mergeStateStatus"] != update["mergeStateStatus"])
}

fn update_merge(row: &mut Arc<V>, update: &V) {
    if merge_changed(row, update) {
        let value = Arc::make_mut(row);
        for field in ["mergeable", "mergeStateStatus"] {
            value[field] = update[field].clone();
        }
    }
}

impl Board {
    fn sync_merge_status(&mut self, update: &V) {
        if self
            .data
            .assigned
            .iter()
            .chain(&self.data.reviews)
            .any(|row| merge_changed(row, update))
        {
            let data = Arc::make_mut(&mut self.data);
            for row in data.assigned.iter_mut().chain(&mut data.reviews) {
                update_merge(row, update);
            }
        }
        for page in &mut self.tabs.pages {
            if let Some(row) = &mut page.value {
                update_merge(row, update);
            }
        }
        for (_, _, row) in &mut self.tabs.recent {
            update_merge(row, update);
        }
    }

    // A search can return the previous conflict result while GitHub recalculates.
    // Ask for just the affected nodes, without delaying the rest of the dashboard.
    pub(super) fn recheck_merge_status<'a>(
        &self,
        rows: impl Iterator<Item = &'a Arc<V>>,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        let mut ids: HashSet<String> = rows
            .filter(|row| pr(row) && (pending_merge(row) || item_action::conflicting(row)))
            .map(|row| text(row, "id").to_owned())
            .filter(|id| !id.is_empty())
            .collect();
        if ids.is_empty() {
            return;
        }
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            for delay in [800, 2000, 4000] {
                executor.timer(std::time::Duration::from_millis(delay)).await;
                let client = api.clone();
                let batch: Vec<_> = ids.drain().collect();
                let updates = cx.background_spawn(async move {
                    let mut updates = Vec::new();
                    for chunk in batch.chunks(50) {
                        let query = "query($ids:[ID!]!){nodes(ids:$ids){id ... on PullRequest{headRefOid baseRefOid mergeable mergeStateStatus}}}";
                        if let Ok(result) = client.json("/graphql", Some(json!({"query":query,"variables":{"ids":chunk}}))) {
                            updates.extend_from_slice(nodes(&result["data"]["nodes"]));
                        }
                    }
                    updates
                }).await;
                let _ = this.update(cx, |b, cx| {
                    if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) { return; }
                    for update in updates {
                        if pending_merge(&update) {
                            ids.insert(text(&update,"id").to_owned());
                        }
                        b.sync_merge_status(&update);
                    }
                    cx.notify();
                });
                if ids.is_empty() { break; }
            }
        }).detach();
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Target {
    pub path: String,
    pub number: Option<u64>,
    pub pull: bool,
}
impl Target {
    const FACTORY: &'static str = "factory:";

    fn factory() -> Self {
        Self {
            path: Self::FACTORY.into(),
            number: None,
            pull: false,
        }
    }

    pub fn parse(url: &str) -> Option<Self> {
        if url == Self::FACTORY {
            return Some(Self::factory());
        }
        if let Some(id) = url.strip_prefix("note:") {
            return Some(Self::note(id.parse().ok()?));
        }
        if let Some(id) = url.strip_prefix("changes:") {
            return Some(Self::changes(id.parse().ok()?));
        }
        if let Some(id) = url.strip_prefix("chat:") {
            return Some(Self::chat(id.parse().ok()?));
        }
        let path = url
            .strip_prefix("https://github.com/")?
            .split(['#', '?'])
            .next()?
            .trim_end_matches('/');
        let parts: Vec<_> = path.split('/').collect();
        let (number, pull) = match parts.as_slice() {
            [_, _] => (None, false),
            [_, _, kind @ ("issues" | "pull"), n] => (Some(n.parse().ok()?), *kind == "pull"),
            _ => return None,
        };
        Some(Self {
            path: format!("{}/{}", parts[0], parts[1]),
            number,
            pull,
        })
    }
    fn note(id: i64) -> Self {
        Self {
            path: format!("note:{id}"),
            number: None,
            pull: false,
        }
    }
    fn note_id(&self) -> Option<i64> {
        self.path.strip_prefix("note:")?.parse().ok()
    }
    fn chat(id: u64) -> Self {
        Self {
            path: format!("chat:{id}"),
            number: None,
            pull: false,
        }
    }
    fn changes(id: u64) -> Self {
        Self {
            path: format!("changes:{id}"),
            number: None,
            pull: false,
        }
    }
    fn changes_id(&self) -> Option<u64> {
        self.path.strip_prefix("changes:")?.parse().ok()
    }
    fn local(&self) -> bool {
        self.path == Self::FACTORY
            || self.note_id().is_some()
            || self.chat_id().is_some()
            || self.changes_id().is_some()
    }
    fn chat_id(&self) -> Option<u64> {
        self.path.strip_prefix("chat:")?.parse().ok()
    }
    fn supports_chat_sidebar(&self) -> bool {
        self.number.is_some() || self.changes_id().is_some()
    }
    fn url(&self) -> String {
        if self.local() {
            return self.path.clone();
        }
        let mut url = format!("https://github.com/{}", self.path);
        if let Some(n) = self.number {
            url += &format!("/{}/{n}", if self.pull { "pull" } else { "issues" });
        }
        url
    }
    fn symbol(&self) -> (&'static str, u32) {
        if self.path == Self::FACTORY {
            ("factory", GOLD)
        } else if self.number.is_none() {
            ("repo", 0x79b8ff)
        } else if self.pull {
            ("pr", PURPLE)
        } else {
            ("issue", GREEN)
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Session {
    pages: Vec<SavedPage>,
    active: Option<usize>,
    sidebar: usize,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedPage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft: Option<drafts::Draft>,
    // Older sessions did not distinguish shared and intentionally separate chats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shared_chat: Option<bool>,
    #[serde(default)]
    from_chat: bool,
    #[serde(default)]
    pair_next: bool,
    url: String,
    review: bool,
    title: String,
}

// A chat can leave the shared tab without being closed. Keep its scroll position
// and any running local preview attached to the conversation, not its slot.
#[derive(Default)]
struct ChatView {
    scroll: gpui::ScrollHandle,
    fade: std::rc::Rc<std::cell::Cell<workspace::ScrollFade>>,
    #[cfg(windows)]
    preview_servers: std::cell::OnceCell<chat::preview_server::Servers>,
}

#[derive(Default)]
pub(super) struct Tabs {
    chat_views: HashMap<u64, ChatView>,
    temporary_chats: std::collections::HashSet<u64>,
    pub(super) menu_position: Option<gpui::Point<gpui::Pixels>>,
    menu_tab: Option<usize>,
    count: Option<Slide>,
    exiting: Option<(usize, String, std::time::Instant)>,
    pairs: Vec<[usize; 2]>,
    pub rendering: Option<usize>,
    drag: Option<Preview>,
    slides: HashMap<usize, TabMotion>,
    saved_drafts: HashMap<usize, drafts::Draft>,
    session_path: Option<std::path::PathBuf>,
    dirty: bool,
    sidebar: usize,
    pages: Vec<Page>,
    recent: std::collections::VecDeque<(Target, std::time::Instant, Arc<V>)>,
    empty_review: review::ReviewState,
    active: Option<usize>,
    back: Vec<Option<usize>>,
    forward: Vec<Option<usize>>,
    next: usize,
}

pub(super) struct Page {
    commits: Option<Box<commits::History>>,
    files: Option<Box<files::Browser>>,
    expanded: [bool; 2],
    shared_chat: bool,
    from_chat: bool,
    pub id: usize,
    saved_title: String,
    target: Target,
    review: Option<Box<review::ReviewState>>,
    value: Option<Arc<V>>,
    loading: bool,
    reload_pending: bool,
    started: Option<std::time::Instant>,
    error: Option<&'static str>,
    pub section: Option<usize>,
    pub scroll: gpui::ScrollHandle,
    pub fade: std::rc::Rc<std::cell::Cell<workspace::ScrollFade>>,
}
impl Page {
    // Reopening a loading tab should not discard its response. Explicit refreshes
    // still go through reload_tab, as do dashboard rows with a new revision.
    fn needs_open_reload(&self, incoming: Option<&V>) -> bool {
        if !self.loading {
            return true;
        }
        let (Some(current), Some(incoming)) = (self.value.as_deref(), incoming) else {
            return false;
        };
        ["updatedAt", "headRefOid", "baseRefOid"]
            .iter()
            .any(|key| incoming[*key].is_string() && incoming[*key] != current[*key])
    }

    pub fn show_loading(&self) -> bool {
        self.started
            .is_some_and(|t| t.elapsed() >= sync::LOADING_DELAY)
    }
    fn item_title(&self) -> &str {
        self.value
            .as_ref()
            .map(|v| text(v, "title"))
            .filter(|t| !t.is_empty())
            .unwrap_or(&self.saved_title)
    }
    fn title(&self) -> String {
        if self.target.path == Target::FACTORY {
            return "Software Factory".into();
        }
        if self.target.changes_id().is_some() {
            return format!("Changes · {}", self.saved_title);
        }
        if self.target.local() {
            return self.saved_title.clone();
        }
        let Some(n) = self.target.number else {
            return self.target.path.clone();
        };
        let title = self.item_title();
        if self.review.is_some() {
            format!(
                "Review #{n}  {}",
                if title.is_empty() {
                    &self.target.path
                } else {
                    title
                }
            )
        } else if title.is_empty() {
            format!("{} #{n}", self.target.path)
        } else {
            title.to_owned()
        }
    }
    fn tab_label(&self) -> String {
        if self.shared_chat {
            "Chat".into()
        } else {
            self.title()
        }
    }
}
impl Tabs {
    fn load(path: std::path::PathBuf) -> Self {
        let mut tabs = Self::default();
        if let Ok(bytes) = std::fs::read(&path)
            && let Ok(session) = serde_json::from_slice::<Session>(&bytes)
        {
            let mut active = None;
            let mut left = None;
            let legacy = session.pages.iter().all(|p| p.shared_chat.is_none());
            let mut shared = None;
            for (index, saved) in session.pages.into_iter().enumerate() {
                let previous = left.take();
                let Some(target) = Target::parse(&saved.url) else {
                    continue;
                };
                if saved.review && !target.pull && target.changes_id().is_none() {
                    continue;
                }
                if let Some(id) = tabs.push(target, None, saved.review) {
                    let page = tabs.by_id(id).unwrap();
                    page.saved_title = saved.title;
                    page.from_chat = saved.from_chat && page.target.supports_chat_sidebar();
                    if page.target.chat_id().is_some()
                        && saved.shared_chat == Some(true)
                        && shared.is_none()
                    {
                        shared = Some(id);
                    }
                    if page.target.pull
                        && let (Some(state), Some(draft)) = (&mut page.review, saved.draft)
                    {
                        draft.restore(state);
                        tabs.saved_drafts.insert(id, draft);
                    }
                    if let Some(first) = previous {
                        tabs.pairs.push([first, id]);
                    } else if saved.pair_next {
                        left = Some(id)
                    }
                }
                if session.active == Some(index) {
                    active = tabs.active;
                }
            }
            // Retain previously open conversations and all intentional split pairs.
            // Adopt one unpaired legacy chat as the new shared slot.
            if legacy {
                shared = tabs
                    .pages
                    .iter()
                    .filter(|p| p.target.chat_id().is_some() && tabs.partner(p.id).is_none())
                    .max_by_key(|p| Some(p.id) == active)
                    .map(|p| p.id);
            }
            if let Some(page) = shared.and_then(|id| tabs.by_id(id)) {
                page.shared_chat = true;
            }
            tabs.back.clear();
            if active.is_some() {
                tabs.back.push(None);
            }
            tabs.activate(active);
            if matches!(session.sidebar, 0 | 2 | 4 | 5 | docker::PAGE) {
                tabs.sidebar = session.sidebar;
            }
        }
        tabs.dirty = false;
        tabs.session_path = Some(path);
        tabs
    }
    pub(crate) fn save(&mut self, sidebar: usize) -> std::io::Result<()> {
        let Some(path) = &self.session_path else {
            return Ok(());
        };
        if !self.dirty
            && self.sidebar == sidebar
            && self
                .pages
                .iter()
                .all(|p| drafts::unchanged(p, self.saved_drafts.get(&p.id)))
        {
            return Ok(());
        }
        self.sidebar = sidebar;
        self.dirty = true;
        let keep = |page: &&Page| {
            !page
                .target
                .chat_id()
                .or_else(|| page.target.changes_id())
                .is_some_and(|id| self.temporary_chats.contains(&id))
        };
        let pages: Vec<_> = self.pages.iter().filter(keep).collect();
        let session = Session {
            sidebar,
            active: pages.iter().position(|p| Some(p.id) == self.active),
            pages: pages
                .iter()
                .enumerate()
                .map(|(index, p)| SavedPage {
                    draft: drafts::capture(p),
                    shared_chat: p.target.chat_id().map(|_| p.shared_chat),
                    from_chat: p.from_chat,
                    pair_next: pages
                        .get(index + 1)
                        .is_some_and(|next| self.pairs.contains(&[p.id, next.id])),
                    url: p.target.url(),
                    review: p.review.is_some(),
                    title: p.item_title().to_owned(),
                })
                .collect(),
        };
        let dir = path.parent().unwrap();
        std::fs::create_dir_all(dir)?;
        let tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(tmp.as_file(), &session)?;
        tmp.persist(path)?;
        self.saved_drafts = pages
            .into_iter()
            .zip(session.pages)
            .filter_map(|(p, s)| s.draft.map(|d| (p.id, d)))
            .collect();
        self.dirty = false;
        Ok(())
    }
    pub(crate) fn drag_context(&self, id: usize) -> Option<chat::flow::Source> {
        use chat::flow::Source;
        let target = &self.pages.iter().find(|p| p.id == id)?.target;
        if let Some(id) = target.chat_id().filter(|id| *id != 0) {
            Some(Source::Chat(id))
        } else if let Some(id) = target.note_id() {
            Some(Source::Note(id))
        } else if !target.local() {
            Some(Source::Link(target.url()))
        } else {
            None
        }
    }
    pub fn factory_open(&self) -> bool {
        self.current()
            .is_some_and(|p| p.target.path == Target::FACTORY)
    }
    pub fn note_id(&self) -> Option<i64> {
        self.current()?.target.note_id()
    }
    pub fn open_note(&mut self, id: i64, title: String) {
        self.push(Target::note(id), None, false);
        self.rename_note(id, title);
    }
    pub fn rename_note(&mut self, id: i64, title: String) {
        if let Some(page) = self
            .pages
            .iter_mut()
            .find(|p| p.target.note_id() == Some(id))
            && page.saved_title != title
        {
            page.saved_title = title;
            self.dirty = true;
        }
    }
    pub fn chat_id(&self) -> Option<u64> {
        self.current()?.target.chat_id()
    }
    pub(crate) fn shared_chat_id(&self) -> Option<u64> {
        self.pages.iter().find(|p| p.shared_chat)?.target.chat_id()
    }
    pub(crate) fn has_chat_tab(&self, id: u64) -> bool {
        self.pages.iter().any(|p| p.target.chat_id() == Some(id))
    }
    pub(crate) fn in_chat_split(&self) -> bool {
        self.split().is_some_and(|pair| {
            self.pages
                .iter()
                .any(|p| pair.contains(&p.id) && p.target.chat_id().is_some())
        })
    }
    #[cfg(test)]
    pub(crate) fn opened_from_chat(&self) -> bool {
        self.current().is_some_and(|p| p.from_chat)
    }
    #[cfg(windows)]
    pub(super) fn preview_servers(&self, id: u64) -> Option<&chat::preview_server::Servers> {
        Some(
            self.chat_views
                .get(&id)?
                .preview_servers
                .get_or_init(Default::default),
        )
    }
    pub fn changes_id(&self) -> Option<u64> {
        self.current()?.target.changes_id()
    }
    pub(crate) fn adjacent_thread(&self) -> Option<(usize, u64)> {
        let id = self.partner(self.active?)?;
        let target = &self.pages.iter().find(|p| p.id == id)?.target;
        Some((id, target.changes_id().or_else(|| target.chat_id())?))
    }
    pub(crate) fn visible_changes(&self, thread: u64) -> Option<usize> {
        let active = self.active?;
        let other = self.partner(active);
        self.pages
            .iter()
            .find(|p| {
                (p.id == active || Some(p.id) == other) && p.target.changes_id() == Some(thread)
            })
            .map(|p| p.id)
    }
    pub fn thread_id(&self) -> Option<u64> {
        self.chat_id().or_else(|| self.changes_id())
    }
    pub fn changes(&mut self, id: u64, repo: String) {
        self.push(Target::changes(id), None, true);
        self.current_mut().unwrap().saved_title = repo;
        self.dirty = true;
    }
    pub fn close_changes(&mut self, id: u64) {
        if let Some(page) = self
            .pages
            .iter()
            .find(|p| p.target.changes_id() == Some(id))
        {
            self.close(page.id);
        }
    }
    pub(super) fn unmark_temporary(&mut self, id: u64) {
        self.temporary_chats.remove(&id);
        self.dirty = true;
    }
    pub(super) fn mark_temporary(&mut self, id: u64) {
        self.temporary_chats.insert(id);
        self.dirty = true;
    }
    pub fn chat(&mut self, id: u64, title: String) {
        if self.has_chat_tab(id) {
            self.push(Target::chat(id), None, false);
            self.rename_chat(id, title);
            return;
        }
        if let Some(page) = self.pages.iter_mut().find(|p| p.shared_chat) {
            // The slot ID belongs to the strip, split pair and navigation stacks.
            // Only swap the conversation and its own scroll handles.
            let view = self.chat_views.entry(id).or_default();
            page.target = Target::chat(id);
            page.scroll = view.scroll.clone();
            page.fade = view.fade.clone();
            page.saved_title = title;
            let slot = page.id;
            self.visit(Some(slot));
        } else {
            self.push(Target::chat(id), None, false);
            let page = self.current_mut().unwrap();
            page.shared_chat = true;
            page.saved_title = title;
        }
        self.dirty = true;
    }
    #[cfg(test)]
    pub(crate) fn dedicated_chat(&mut self, id: u64, title: String) {
        self.separate_chat(id, title, TabMode::Foreground);
    }
    #[cfg(test)]
    pub fn background_chat(&mut self, id: u64, title: String) {
        self.separate_chat(id, title, TabMode::Background);
    }
    #[cfg(test)]
    fn separate_chat(&mut self, id: u64, title: String, mode: TabMode) {
        if id == 0 {
            if mode == TabMode::Foreground {
                self.chat(id, title);
            }
            return;
        }
        // Promoting the current conversation must not create two editors for it.
        self.open(Target::chat(id), None, false, mode);
        let page = self
            .pages
            .iter_mut()
            .find(|p| p.target.chat_id() == Some(id))
            .unwrap();
        page.shared_chat = false;
        page.saved_title = title;
        self.dirty = true;
    }
    pub fn background_note(&mut self, id: i64, title: String) {
        self.background_local(Target::note(id), title, false);
    }
    pub fn background_changes(&mut self, id: u64, title: String) -> Option<usize> {
        self.background_local(Target::changes(id), title, true)
    }
    fn background_local(&mut self, target: Target, title: String, review: bool) -> Option<usize> {
        let id = self.open(target, None, review, TabMode::Background)?;
        self.by_id(id)?.saved_title = title;
        Some(id)
    }
    pub fn rename_chat(&mut self, id: u64, title: String) {
        if let Some(page) = self
            .pages
            .iter_mut()
            .find(|p| p.target.chat_id() == Some(id))
        {
            page.saved_title = title;
            self.dirty = true;
        }
    }
    pub fn close_note(&mut self, id: i64) {
        if let Some(p) = self.pages.iter().find(|p| p.target.note_id() == Some(id)) {
            self.close(p.id);
        }
    }
    pub fn close_chat(&mut self, id: u64) {
        self.close_changes(id);
        if let Some(p) = self.pages.iter().find(|p| p.target.chat_id() == Some(id)) {
            self.close(p.id);
        }
        self.chat_views.remove(&id);
    }
    // Chat pages still own navigation, scroll state and split panes, but no strip slot.
    fn strip_pages(&self) -> impl Iterator<Item = &Page> {
        self.pages.iter().filter(|p| p.target.chat_id().is_none())
    }

    pub fn height(&self) -> f32 {
        // On Windows the title bar already reserves this space.
        if cfg!(windows) || self.strip_pages().next().is_none() {
            0.
        } else {
            TAB_BAR_HEIGHT
        }
    }
    pub fn current(&self) -> Option<&Page> {
        self.pages
            .iter()
            .find(|p| Some(p.id) == self.rendering.or(self.active))
    }
    pub fn current_mut(&mut self) -> Option<&mut Page> {
        self.pages.iter_mut().find(|p| Some(p.id) == self.active)
    }
    pub fn review_item(&self) -> Option<&V> {
        self.current()
            .filter(|p| p.review.is_some())?
            .value
            .as_deref()
    }
    pub fn review(&self) -> &review::ReviewState {
        self.current()
            .and_then(|p| p.review.as_deref())
            .unwrap_or(&self.empty_review)
    }
    pub fn review_mut(&mut self) -> &mut review::ReviewState {
        self.pages
            .iter_mut()
            .find(|p| Some(p.id) == self.active)
            .and_then(|p| p.review.as_deref_mut())
            .unwrap_or(&mut self.empty_review)
    }
    pub fn reviews(&self) -> impl Iterator<Item = &review::ReviewState> {
        self.pages.iter().filter_map(|p| p.review.as_deref())
    }
    pub fn review_by_id(&mut self, id: usize) -> Option<&mut review::ReviewState> {
        self.by_id(id)?.review.as_deref_mut()
    }
    fn by_id(&mut self, id: usize) -> Option<&mut Page> {
        self.pages.iter_mut().find(|p| p.id == id)
    }
    pub fn items(&self) -> impl Iterator<Item = &Arc<V>> {
        self.pages
            .iter()
            .rev()
            .filter(|p| p.review.is_none() && p.target.number.is_some())
            .filter_map(|p| p.value.as_ref())
    }
    fn activate(&mut self, id: Option<usize>) {
        if self.active != id
            && let Some(page) = id.and_then(|id| self.by_id(id))
        {
            page.expanded = [false; 2];
            if let Some(history) = &mut page.commits {
                history.collapsed = true;
            }
        }
        self.dirty = true;
        self.active = id;
    }
    pub fn visit(&mut self, id: Option<usize>) {
        if self.active == id {
            return;
        }
        self.back.push(self.active);
        self.forward.clear();
        self.activate(id);
    }
    pub fn navigate(&mut self, forward: bool) {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        if let Some(next) = from.pop() {
            to.push(self.active);
            self.activate(next);
        }
    }
    fn remember(&mut self, target: Target, value: Arc<V>) {
        self.recent.retain(|(key, _, _)| key != &target);
        self.recent
            .push_front((target, std::time::Instant::now(), value));
        self.recent.truncate(16);
    }
    fn cached(&self, target: &Target) -> Option<Arc<V>> {
        self.recent
            .iter()
            .find(|(key, at, _)| key == target && at.elapsed().as_secs() < 300)
            .map(|(_, _, v)| v.clone())
    }
    fn push(&mut self, target: Target, value: Option<Arc<V>>, review: bool) -> Option<usize> {
        self.open(target, value, review, TabMode::Foreground)
    }
    fn open(
        &mut self,
        target: Target,
        value: Option<Arc<V>>,
        review: bool,
        mode: TabMode,
    ) -> Option<usize> {
        let from_chat = self.chat_id().is_some() && target.supports_chat_sidebar();
        if let Some(page) = self.pages.iter_mut().find(|p| {
            p.review.is_some() == review
                && p.target.path.eq_ignore_ascii_case(&target.path)
                && p.target.number == target.number
        }) {
            if page.from_chat != from_chat && self.active != Some(page.id) {
                page.from_chat = from_chat;
                self.dirty = true;
            }
            if mode == TabMode::Foreground {
                let id = page.id;
                self.visit(Some(id));
            }
            return None;
        }
        self.add_page(target, value, review, from_chat);
        self.dirty = true;
        if mode == TabMode::Foreground {
            self.visit(Some(self.next));
        }
        Some(self.next)
    }
    fn add_page(&mut self, target: Target, value: Option<Arc<V>>, review: bool, from_chat: bool) {
        self.next += 1;
        let (scroll, fade) = target
            .chat_id()
            .map(|id| {
                let view = self.chat_views.entry(id).or_default();
                (view.scroll.clone(), view.fade.clone())
            })
            .unwrap_or_default();
        self.pages.push(Page {
            files: None,
            commits: None,
            expanded: [false; 2],
            shared_chat: false,
            from_chat,
            id: self.next,
            saved_title: String::new(),
            target,
            review: review.then(Default::default),
            value,
            loading: false,
            reload_pending: false,
            started: None,
            error: None,
            section: None,
            scroll,
            fade,
        });
    }
    fn close_all(&mut self) {
        self.close_except(None);
    }
    fn close_except(&mut self, keep: Option<usize>) {
        if keep.is_some_and(|id| !self.pages.iter().any(|page| page.id == id)) {
            return;
        }
        self.exiting = None;
        self.menu_position = None;
        self.pages.retain_mut(|page| {
            if Some(page.id) == keep || page.target.chat_id().is_some() {
                return true;
            }
            if let Some(review) = page.review.as_mut()
                && (review.sending || review.unsaved())
            {
                review.close_blocked = true;
                return true;
            }
            false
        });
        self.drag = None;
        self.slides
            .retain(|id, _| self.pages.iter().any(|page| page.id == *id));
        self.pairs.clear();
        self.back.clear();
        self.forward.clear();
        let active = keep
            .or(self.active)
            .filter(|id| self.pages.iter().any(|page| page.id == *id))
            .or_else(|| self.pages.first().map(|page| page.id));
        self.activate(active);
    }
    fn close(&mut self, id: usize) {
        self.menu_position = None;
        if let Some(state) = self.review_by_id(id)
            && (state.sending || state.unsaved())
        {
            self.visit(Some(id));
            self.review_mut().close_blocked = true;
            return;
        }
        let sibling = self.partner(id);
        self.unpair(id);
        if let Some(chat) = self
            .pages
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.target.chat_id())
        {
            self.chat_views.remove(&chat);
        }
        let exiting = self
            .strip_pages()
            .enumerate()
            .find(|(_, p)| p.id == id)
            .map(|(index, page)| (index, page.tab_label(), std::time::Instant::now()));
        self.exiting = exiting;
        self.slides.remove(&id);
        self.drag = None;
        self.pages.retain(|p| p.id != id);
        for stack in [&mut self.back, &mut self.forward] {
            stack.retain(|v| *v != Some(id));
            stack.dedup();
        }
        if self.active == Some(id) {
            let next = sibling
                .map(Some)
                .or_else(|| self.back.pop())
                .or_else(|| self.forward.pop())
                .unwrap_or(None);
            self.activate(next);
        }
        while self.back.last() == Some(&self.active) {
            self.back.pop();
        }
        while self.forward.last() == Some(&self.active) {
            self.forward.pop();
        }
        self.activate(self.active);
    }
}
#[cfg(windows)]
fn strip_width(viewport: f32, count: f32) -> f32 {
    // Keep at least 48 px draggable even when the tabs fill the title bar.
    let available = viewport - SIDEBAR_WIDTH - 3. * WINDOW_BUTTON_WIDTH - 48.;
    available.min(NAV_WIDTH + count * MAX_TAB_WIDTH + (count - 1.).max(0.) * MAX_TAB_GAP)
}

// The navigation controls take 16 px of padding, two 25 px buttons and two 3 px gaps.
const NAV_WIDTH: f32 = 72.;
const MAX_TAB_WIDTH: f32 = 222.;
const MAX_TAB_GAP: f32 = 5.;
fn tab_geometry(viewport: f32, count: f32) -> (f32, f32) {
    let available = (viewport - NAV_WIDTH).max(0.);
    let n = count.max(1.);
    let gap = (available / n * 0.06).min(MAX_TAB_GAP);
    let width = ((available - gap * (n - 1.)) / n).min(MAX_TAB_WIDTH);
    (width, gap)
}
#[test]
fn tabs_fit_without_horizontal_scrolling() {
    for viewport in [540., 900., 1160., 1920.] {
        for n in 1..=200 {
            #[cfg(windows)]
            let viewport = {
                let strip = strip_width(viewport, n as f32);
                assert!(strip + SIDEBAR_WIDTH + 3. * WINDOW_BUTTON_WIDTH + 48. <= viewport);
                strip
            };
            let (w, gap) = tab_geometry(viewport, n as f32);
            assert!(w > 0. && w <= 222.);
            assert!(w * n as f32 + gap * (n - 1) as f32 <= viewport - 72. + 0.01);
        }
    }
}
#[derive(Clone)]
pub(crate) struct TabDrag {
    pub(crate) id: usize,
    title: String,
    owner: gpui::WeakEntity<Board>,
}
impl Render for TabDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let group = self
            .owner
            .upgrade()
            .is_some_and(|b| b.read(cx).tabs.drag.as_ref().is_some_and(Preview::grouping));
        window.request_animation_frame();
        row()
            .relative()
            .top(px(36.))
            .ml(px(12.))
            .max_w(px(220.))
            .h(px(26.))
            .px(px(9.))
            .rounded(px(6.))
            .shadow_md()
            .border_1()
            .border_color(rgb(CONTROL_LINE))
            .bg(rgb(SURFACE))
            .cursor(gpui::CursorStyle::ClosedHand)
            .child(
                label(
                    if group {
                        "Release to group tabs".to_owned()
                    } else {
                        self.title.clone()
                    },
                    FG,
                    12.,
                )
                .truncate(),
            )
    }
}
impl Board {
    pub(super) fn tab_page(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let page_id = page.id;
        let target = &page.target;
        let url = target.url();
        let (glyph, tint) = target.symbol();
        let mut head = row().gap(px(8.)).child(icon(glyph, tint));
        if let Some(n) = target.number {
            head = head
                .child(
                    self.repo_link(&target.path, MUTED, 13., cx)
                        .min_w_0()
                        .truncate(),
                )
                .child(icon("right", DIM))
                .child(
                    label(
                        format!(
                            "{} #{n}",
                            if target.pull { "Pull request" } else { "Issue" }
                        ),
                        MUTED,
                        13.,
                    )
                    .flex_none(),
                );
        } else {
            head = head.child(label("Repository", MUTED, 13.));
        }
        let chat_url = url.clone();
        head = head
            .child(div().flex_1())
            .child(
                button("Ask AI")
                    .id("ask-ai")
                    .on_click(cx.listener(move |b, _, _, cx| b.ask_about(&chat_url, cx))),
            )
            .child(
                div()
                    .w(px(6.))
                    .flex_none()
                    .when(page.loading && page.show_loading(), |el| {
                        el.child(motion::loading(dot(tint)))
                    }),
            )
            .child(
                ghost()
                    .id("reload-page")
                    .child(icon("refresh", MUTED))
                    .on_click(cx.listener(move |b, _, _, cx| b.reload_tab(page_id, cx))),
            );
        if target.number.is_none() {
            for (i, path) in self.chat.repo_folders(&target.path).enumerate() {
                let folder = path.to_owned();
                head = head.child(
                    ghost()
                        .id(("repo-folder", i))
                        .child(icon("folder", MUTED))
                        .side_tip(format!("repo-folder-{i}"), self, cx, || {
                            tooltip_label(format!("Open folder · {}", path.display()), FG)
                        })
                        .on_click(cx.listener(move |b, _, _, cx| {
                            if folder.is_dir() {
                                cx.open_with_system(&folder);
                            } else {
                                b.error = Some("The connected repository folder is unavailable.");
                                cx.notify();
                            }
                        })),
                );
            }
        }
        head = head.child(
            ghost()
                .id("github-link")
                .child(icon("open", MUTED))
                .on_click(move |_, _, cx| cx.open_url(&url)),
        );
        let mut body = col()
            .gap(px(14.))
            .child(head)
            .child(
                label(page.title(), FG, 23.)
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(30.))
                    .whitespace_normal(),
            )
            .when_some(page.error, |el, e| {
                el.child(retry_row("retry-page", e, cx, move |b, cx| {
                    b.reload_tab(page_id, cx)
                }))
            });
        let Some(v) = page.value.as_ref() else {
            return body.when(page.loading && page.show_loading(), |el| {
                el.child(motion::loading(skeleton(false)))
            });
        };
        if target.number.is_none() {
            return body.child(self.repository_page(v, page, cx));
        }
        let state = if !pr(v) && self.pending_pulls.hidden(text(v, "id")) {
            "Closed"
        } else {
            match text(v, "state") {
                "CLOSED" => "Closed",
                "MERGED" => "Merged",
                _ if v["isDraft"] == true => "Draft",
                _ => "Open",
            }
        };
        let mut info = row()
            .flex_wrap()
            .gap(px(10.))
            .child(badge(
                state,
                match state {
                    "Closed" => RED,
                    "Merged" => PURPLE,
                    "Draft" => MUTED,
                    _ => GREEN,
                },
            ))
            .child(label(
                format!(
                    "{} opened {}",
                    text(&v["author"], "login"),
                    notifications::ago(text(v, "createdAt"))
                ),
                MUTED,
                13.,
            ));
        if pr(v) {
            if v["headRefName"].is_string() {
                info = info
                    .child(
                        label(
                            format!("{} → {}", text(v, "headRefName"), text(v, "baseRefName")),
                            FG,
                            12.,
                        )
                        .font_family("Geist Mono")
                        .min_w_0()
                        .truncate(),
                    )
                    .child(label(format!("+{}", v["additions"]), GREEN, 12.))
                    .child(label(format!("−{}", v["deletions"]), RED, 12.));
            }
            info = info.child(
                row()
                    .gap(px(6.))
                    .flex_none()
                    .child(label("Reviews:", MUTED, 12.))
                    .child(self.reviewer_badges(v, "page-reviewers", None, cx)),
            );
        }
        let project = &v["projectItems"]["nodes"][0];
        for field in ["status", "priority"] {
            if let Some(name) = project[field]["name"].as_str() {
                info = info.child(badge(name, MUTED));
            }
        }
        body = body.child(info);
        let related = nodes(&v["related"]["nodes"]);
        if !related.is_empty() {
            let mut links = card().child(section_header(
                if pr(v) {
                    "Linked issues"
                } else {
                    "Linked pull requests"
                },
                related.len(),
            ));
            for link in related {
                links = links.child(self.page_row(repo(link), link, !pr(v), cx));
            }
            body = body.child(links);
        }
        let review = self.data.reviews.iter().any(|r| r["id"] == v["id"]);
        body.child(div().h(px(1.)).bg(rgb(LINE)))
            .child(self.item_detail(v, review, false, cx))
    }
    fn page_row(
        &self,
        path: &str,
        item: &V,
        pull: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let target = Target {
            path: path.to_owned(),
            number: Some(number(item)),
            pull,
        };
        let (glyph, tint) = target.symbol();
        let pull_data = pr(item).then(|| self.edits.with_reviewers(&Arc::new(item.clone())));
        let subtitle = if item["updatedAt"].is_string() {
            format!(
                "{} · {}",
                text(&item["author"], "login"),
                notifications::ago(text(item, "updatedAt"))
            )
        } else {
            format!("{path} · {}", text(item, "state").to_lowercase())
        };
        row()
            .id(gpui::SharedString::from(target.url()))
            .gap(px(9.))
            .px(px(14.))
            .py(px(11.))
            .border_t_1()
            .border_color(rgb(LINE))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(HOVER)))
            .child(icon(glyph, tint).size(px(14.)))
            .child(label(format!("#{}", number(item)), DIM, 12.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(label(text(item, "title").to_owned(), FG, 13.).truncate())
                    .when_some(pull_data.as_ref(), |el, data| {
                        el.child(label(editors::reviewer_names(data), MUTED, 12.).truncate())
                    }),
            )
            .when_some(pull_data.as_ref(), |el, data| {
                el.child(self.reviewer_badges(data, &target.url(), None, cx))
            })
            .when(item["isDraft"] == true, |el| {
                el.child(badge("Draft", MUTED))
            })
            .child(
                label(subtitle, MUTED, 12.)
                    .max_w(px(if self.compact { 105. } else { 220. }))
                    .truncate(),
            )
            .on_tab_click(cx, move |b, mode, cx| {
                b.open_page(target.clone(), None, mode, cx)
            })
    }
    fn repository_page(&self, v: &V, page: &Page, cx: &mut Context<Self>) -> Div {
        let mut meta = row()
            .flex_wrap()
            .gap(px(12.))
            .child(badge(&text(v, "visibility").to_lowercase(), MUTED));
        if let Some(lang) = v["primaryLanguage"]["name"].as_str() {
            meta = meta.child(label(lang.to_owned(), FG, 13.));
        }
        if let Some(branch) = v["defaultBranchRef"]["name"].as_str() {
            meta = meta.child(row().gap(px(5.)).child(icon("branch", DIM)).child(label(
                branch.to_owned(),
                MUTED,
                13.,
            )));
        }
        meta = meta.child(label(
            format!("{} stars  ·  {} forks", v["stargazerCount"], v["forkCount"]),
            MUTED,
            13.,
        ));
        let mut body = col()
            .gap(px(16.))
            .when_some(v["description"].as_str(), |el, s| {
                el.child(label(s.to_owned(), MUTED, 14.).whitespace_normal())
            })
            .child(meta)
            .child(self.repository_commits(page, v, cx))
            .child(self.repository_files(page, v, cx));
        for (pull, key, title) in [
            (true, "pullRequests", "Open pull requests"),
            (false, "issues", "Open issues"),
        ] {
            let items = nodes(&v[key]["nodes"]);
            let count = v[key]["totalCount"].as_u64().unwrap_or_default() as usize;
            let index = pull as usize;
            let open = page.expanded[index];
            let id = page.id;
            let mut list = card().child(
                section_header(title, count)
                    .id(key)
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .child(div().flex_1())
                    .when(open && count > items.len(), |el| {
                        el.child(label("30 most recently updated", DIM, 12.))
                    })
                    .child(motion::chevron(open, MUTED))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if let Some(page) = b.tabs.by_id(id) {
                            page.expanded[index] ^= true;
                            cx.notify();
                        }
                    })),
            );
            if !open {
                body = body.child(list);
                continue;
            }
            if items.is_empty() {
                list = list.child(label("Nothing open", DIM, 13.).p(px(14.)));
            }
            for item in items {
                list = list.child(self.page_row(&page.target.path, item, pull, cx));
            }
            body = body.child(list);
        }
        body
    }
}
fn badge(name: &str, tint: u32) -> Div {
    label(name.to_owned(), tint, 12.)
        .px(px(8.))
        .line_height(px(22.))
        .bg(rgb(HOVER))
        .rounded_full()
}

#[cfg(test)]
mod tests;
fn section_header(title: &'static str, count: usize) -> Div {
    row()
        .bg(rgb(SURFACE))
        .px(px(14.))
        .h(px(40.))
        .gap(px(8.))
        .child(label(title, FG, 13.).font_weight(FontWeight::SEMIBOLD))
        .child(badge(&count.to_string(), MUTED))
}

#[test]
fn changes_tabs_are_distinct_reused_and_restored() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tabs.json");
    let mut tabs = Tabs::load(file.clone());
    tabs.chat(7, "Chat".into());
    tabs.changes(7, "owner/repo".into());
    tabs.changes(7, "owner/repo".into());
    assert_eq!(tabs.pages.len(), 2);
    tabs.save(4).unwrap();
    let mut tabs = Tabs::load(file);
    assert_eq!(tabs.changes_id(), Some(7));
    assert_eq!(tabs.chat_id(), None);
    assert!(tabs.current().unwrap().review.is_some());
    assert_eq!(tabs.current().unwrap().title(), "Changes · owner/repo");
    tabs.close_chat(7);
    assert!(tabs.pages.is_empty());
}

#[test]
fn note_tabs_reuse_restore_and_stay_local() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tabs.json");
    let mut tabs = Tabs::load(file.clone());
    tabs.open_note(1, "First".into());
    tabs.chat(1, "Chat".into());
    tabs.open_note(2, "Second".into());
    tabs.open_note(1, "First".into());
    tabs.rename_note(1, "Updated".into());
    assert_eq!(tabs.pages.len(), 3);
    tabs.save(5).unwrap();
    let mut tabs = Tabs::load(file);
    assert_eq!(tabs.sidebar, 5);
    assert_eq!(tabs.note_id(), Some(1));
    assert_eq!(tabs.thread_id(), None);
    let page = tabs.current().unwrap();
    assert!(page.target.local());
    assert_eq!(page.title(), "Updated");
    tabs.close(page.id);
    assert_eq!(tabs.pages.len(), 2);
    assert!(Target::parse("note:invalid").is_none());
}

#[test]
fn reload_clears_conflicts_without_changing_review_or_checks() {
    let mut row = Arc::new(json!({"id":"p","headRefOid":"head","baseRefOid":"base",
        "mergeable":"CONFLICTING","mergeStateStatus":"DIRTY","reviewDecision":"CHANGES_REQUESTED",
        "commits":{"state":"SUCCESS"}}));
    let cached = row.clone();
    let fresh = json!({"id":"p","headRefOid":"head","baseRefOid":"base",
        "mergeable":"MERGEABLE","mergeStateStatus":"BLOCKED"});
    update_merge(&mut row, &fresh);
    assert!(!item_action::conflicting(&row));
    assert!(item_action::conflicting(&cached));
    assert_eq!(row["reviewDecision"], cached["reviewDecision"]);
    assert_eq!(row["commits"], cached["commits"]);
    assert!(!item_action::green(&row));
}

#[test]
fn delayed_merge_response_must_match_both_commits_and_pull() {
    let mut row = Arc::new(json!({"id":"p","headRefOid":"head","baseRefOid":"base",
        "mergeable":"MERGEABLE","mergeStateStatus":"CLEAN"}));
    let current = row.clone();
    for field in [
        "id",
        "headRefOid",
        "baseRefOid",
        "mergeable",
        "mergeStateStatus",
    ] {
        let mut stale = json!({"id":"p","headRefOid":"head","baseRefOid":"base",
            "mergeable":"CONFLICTING","mergeStateStatus":"DIRTY"});
        stale[field] = V::Null;
        update_merge(&mut row, &stale);
        assert!(Arc::ptr_eq(&current, &row));
    }
}

#[test]
fn recent_pages_expire_and_are_scoped_to_the_session() {
    let mut tabs = Tabs::default();
    let target = Target::parse("https://github.com/org/repo/issues/1").unwrap();
    let page = Arc::new(json!({"id":"one"}));
    tabs.remember(target.clone(), page.clone());
    assert!(Arc::ptr_eq(&page, &tabs.cached(&target).unwrap()));
    assert!(Tabs::default().cached(&target).is_none());
    tabs.recent[0].1 -= std::time::Duration::from_secs(301);
    assert!(tabs.cached(&target).is_none());
}

#[cfg(test)]
impl Tabs {
    /// Opens a page that is already loaded.
    pub(super) fn sample(&mut self, url: &str, item: Option<Arc<V>>, files: Vec<V>) {
        let review = !files.is_empty();
        let target = Target::parse(url).unwrap();
        let id = self
            .open(target, item, review, TabMode::Foreground)
            .unwrap();
        if let Some(state) = self.review_by_id(id).filter(|_| review) {
            state.files = files;
            state.loaded = true;
        }
    }
}
