use super::*;
mod commits;
mod files;
mod split;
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
    #[serde(default)]
    pair_next: bool,
    url: String,
    review: bool,
    title: String,
}
#[derive(Default)]
pub(super) struct Tabs {
    pub(super) menu_position: Option<gpui::Point<gpui::Pixels>>,
    menu_tab: Option<usize>,
    count: Option<Slide>,
    exiting: Option<(usize, String, std::time::Instant)>,
    pairs: Vec<[usize; 2]>,
    pub rendering: Option<usize>,
    drag: Option<Preview>,
    slides: HashMap<usize, TabMotion>,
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
    #[cfg(windows)]
    preview_servers: chat::preview_server::Servers,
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
}
impl Tabs {
    fn load(path: std::path::PathBuf) -> Self {
        let mut tabs = Self::default();
        if let Ok(bytes) = std::fs::read(&path)
            && let Ok(session) = serde_json::from_slice::<Session>(&bytes)
        {
            let mut active = None;
            let mut left = None;
            for (index, saved) in session.pages.into_iter().enumerate() {
                let previous = left.take();
                let Some(target) = Target::parse(&saved.url) else {
                    continue;
                };
                if saved.review && !target.pull && target.changes_id().is_none() {
                    continue;
                }
                if let Some(id) = tabs.push(target, None, saved.review) {
                    tabs.by_id(id).unwrap().saved_title = saved.title;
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
    fn save(&mut self, sidebar: usize) -> std::io::Result<()> {
        let Some(path) = &self.session_path else {
            return Ok(());
        };
        if !self.dirty && self.sidebar == sidebar {
            return Ok(());
        }
        self.sidebar = sidebar;
        self.dirty = false;
        let session = Session {
            sidebar,
            active: self.pages.iter().position(|p| Some(p.id) == self.active),
            pages: self
                .pages
                .iter()
                .map(|p| SavedPage {
                    pair_next: self.pairs.iter().any(|pair| pair[0] == p.id),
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
        Ok(())
    }
    pub(crate) fn drag_context(&self, id: usize) -> Option<chat::flow::Source> {
        use chat::flow::Source;
        let target = &self.pages.iter().find(|p| p.id == id)?.target;
        if let Some(id) = target.chat_id() {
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
    #[cfg(windows)]
    pub(super) fn preview_servers(&self, id: u64) -> Option<&chat::preview_server::Servers> {
        self.pages
            .iter()
            .find(|p| p.target.chat_id() == Some(id))
            .map(|p| &p.preview_servers)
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
    pub fn chat(&mut self, id: u64, title: String) {
        self.push(Target::chat(id), None, false);
        self.current_mut().unwrap().saved_title = title;
        self.dirty = true;
    }
    pub fn background_chat(&mut self, id: u64, title: String) {
        self.background_local(Target::chat(id), title, false);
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
    }
    pub fn height(&self) -> f32 {
        // On Windows the title bar already reserves this space.
        if cfg!(windows) || self.pages.is_empty() {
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
            page.commits = None;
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
        if let Some(page) = self.pages.iter().find(|p| {
            p.review.is_some() == review
                && p.target.path.eq_ignore_ascii_case(&target.path)
                && p.target.number == target.number
        }) {
            if mode == TabMode::Foreground {
                self.visit(Some(page.id));
            }
            return None;
        }
        self.add_page(target, value, review, String::new());
        self.dirty = true;
        if mode == TabMode::Foreground {
            self.visit(Some(self.next));
        }
        Some(self.next)
    }
    fn add_page(
        &mut self,
        target: Target,
        value: Option<Arc<V>>,
        review: bool,
        saved_title: String,
    ) {
        self.next += 1;
        self.pages.push(Page {
            files: None,
            commits: None,
            expanded: [false; 2],
            #[cfg(windows)]
            preview_servers: Default::default(),
            id: self.next,
            saved_title,
            target,
            review: review.then(Default::default),
            value,
            loading: false,
            reload_pending: false,
            started: None,
            error: None,
            section: None,
            scroll: Default::default(),
            fade: Default::default(),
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
            if Some(page.id) == keep {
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
        if let Some((index, page)) = self.pages.iter().enumerate().find(|(_, p)| p.id == id) {
            self.exiting = Some((index, page.title(), std::time::Instant::now()));
        }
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
    pub(crate) fn open_factory(&mut self, cx: &mut Context<Self>) {
        self.center_until = None;
        self.hover_task = None;
        if self.notifications.open {
            self.close_notifications(cx);
        }
        self.tabs.push(Target::factory(), None, false);
        if !self.feed.loading {
            self.poll_runs(cx);
        }
        cx.notify();
    }

    pub(super) fn restore_tabs(&mut self) {
        if self.tabs.session_path.is_some() {
            return;
        }
        let login = text(&self.data.viewer, "login").to_ascii_lowercase();
        if login.is_empty()
            || !login
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return;
        }
        if let Some(dir) = dirs::config_dir() {
            self.tabs = Tabs::load(dir.join("Gitboard").join(format!("tabs-{login}.json")));
            self.tab = self.tabs.sidebar;
            self.notes =
                notes::State::load(dir.join("Gitboard").join(format!("notes-{login}.sqlite3")));
            self.chat = chat::State::load(dir.join("Gitboard").join(format!("chat-{login}.json")));
            self.chat.restore_editor();
        }
    }
    pub(super) fn sync_tabs(&mut self, cx: &mut Context<Self>) {
        if self.tabs.save(self.tab).is_err() {
            self.error = Some("Could not save open tabs.");
        }
        let active = self.tabs.active;
        for id in [active, active.and_then(|id| self.tabs.partner(id))]
            .into_iter()
            .flatten()
        {
            if self.tabs.by_id(id).is_some_and(|p| {
                !p.target.local() && p.value.is_none() && !p.loading && p.error.is_none()
            }) {
                self.reload_tab(id, cx)
            }
        }
    }
    pub(super) fn open_repo(&mut self, path: &str, mode: TabMode, cx: &mut Context<Self>) {
        self.open_page(
            Target {
                path: path.to_owned(),
                number: None,
                pull: false,
            },
            None,
            mode,
            cx,
        );
    }

    pub(super) fn repo_link(
        &self,
        path: &str,
        color: u32,
        size: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + Styled + use<> {
        let path = path.to_owned();
        label(path.clone(), color, size)
            .id(gpui::SharedString::from(format!("repo-{path}")))
            .when(path.contains('/'), |el| {
                el.cursor_pointer()
                    .hover(|s| s.underline())
                    .on_tab_click(cx, move |b, mode, cx| {
                        cx.stop_propagation();
                        b.open_repo(&path, mode, cx)
                    })
            })
    }
    pub(super) fn open_review(&mut self, item: V, mode: TabMode, cx: &mut Context<Self>) {
        self.open_review_at(item, mode, None, cx)
    }
    pub(super) fn open_review_at(
        &mut self,
        item: V,
        mode: TabMode,
        file: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else {
            return;
        };
        if mode == TabMode::Foreground {
            self.panel.clear();
            self.center_until = None;
            self.error = None;
        }
        let target = Target {
            path: repo(&item).into(),
            number: Some(number(&item)),
            pull: true,
        };
        let item = Arc::new(item);
        let Some(id) = self.tabs.open(target, Some(item.clone()), true, mode) else {
            cx.notify();
            return;
        };
        if let Some(state) = self.tabs.review_by_id(id) {
            state.jump = file;
        }
        self.load_review(id, item, api, cx);
    }
    pub(super) fn retry_review(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let Some(page) = self.tabs.current_mut() else {
            return;
        };
        let (Some(item), Some(state)) = (page.value.clone(), page.review.as_mut()) else {
            return;
        };
        if state.load_error.is_none() || state.unsaved() || state.sending {
            return;
        }
        state.load_error = None;
        state.loaded = false;
        let id = page.id;
        self.load_review(id, item, api, cx);
    }
    fn load_review(
        &mut self,
        id: usize,
        item: Arc<V>,
        api: Arc<api::Backend>,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.tabs.by_id(id) {
            page.started = Some(Self::loading_started_if(cx, move |b, start| {
                b.tabs.pages.iter().any(|page| {
                    page.id == id
                        && page.started == Some(start)
                        && page.review.as_ref().is_some_and(|review| !review.loaded)
                })
            }));
        }
        let client = api.clone();
        let pull = item.clone();
        let files = cx.background_spawn(async move { pull_files(&client, &pull) });
        let client = api.clone();
        let comments = cx.background_spawn(async move { review::comments(&client, &item) });
        cx.spawn(async move |this, cx| {
            let (files, comments) = (files.await, comments.await);
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let Some(state) = b.tabs.review_by_id(id) else {
                    return;
                };
                state.loaded = true;
                match comments {
                    Ok(v) => state.comments = v,
                    Err(e) => state.load_error = Some(e),
                }
                match files {
                    Ok(v) => {
                        state.set_files(v);
                        if let Some(path) = state.jump.take() {
                            state.focus_file(&path);
                        }
                    }
                    Err(e) => state.load_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn open_item(&mut self, item: &V, mode: TabMode, cx: &mut Context<Self>) {
        self.open_page(
            Target {
                path: repo(item).into(),
                number: Some(number(item)),
                pull: pr(item),
            },
            Some(Arc::new(item.clone())),
            mode,
            cx,
        );
    }
    pub(super) fn open_target(&mut self, url: &str, mode: TabMode, cx: &mut Context<Self>) {
        if let Some(target) = Target::parse(url) {
            self.open_page(target, None, mode, cx)
        } else if mode == TabMode::Foreground {
            cx.open_url(url)
        }
    }
    fn open_page(
        &mut self,
        target: Target,
        value: Option<Arc<V>>,
        mode: TabMode,
        cx: &mut Context<Self>,
    ) {
        if mode == TabMode::Foreground {
            self.center_until = None;
            self.hover_task = None;
            self.panel.clear();
        }
        let value = match (value, self.tabs.cached(&target)) {
            (Some(current), Some(cached))
                if current["id"] == cached["id"]
                    && current["updatedAt"].is_string()
                    && current["updatedAt"] == cached["updatedAt"]
                    && current["headRefOid"] == cached["headRefOid"] =>
            {
                // Preserve full page fields while preferring live dashboard values.
                let mut merged = (*cached).clone();
                if let (Some(dest), Some(src)) = (merged.as_object_mut(), current.as_object()) {
                    dest.extend(src.clone());
                }
                Some(Arc::new(merged))
            }
            (current, cached) => current.or(cached),
        };
        let Some(id) = self.tabs.open(target, value.clone(), false, mode) else {
            if mode == TabMode::Foreground {
                self.reload_page(cx);
            }
            cx.notify();
            return;
        };
        if let Some(v) = value.filter(|v| v["id"].is_string()) {
            if mode == TabMode::Foreground {
                self.load_detail(&v, cx);
            } else {
                self.refresh_detail(&v, cx);
            }
        }
        self.reload_tab(id, cx);
    }
    pub(super) fn reload_page(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.active {
            self.reload_tab(id, cx)
        }
    }
    fn reload_tab(&mut self, id: usize, cx: &mut Context<Self>) {
        let (Some(api), Some(page)) = (self.api.clone(), self.tabs.by_id(id)) else {
            return;
        };
        if page.target.local() || (page.review.is_some() && page.value.is_some()) {
            return;
        }
        if page.loading {
            page.reload_pending = true;
            return;
        }
        page.loading = true;
        page.started = Some(Self::loading_started_if(cx, move |b, start| {
            b.tabs
                .pages
                .iter()
                .any(|page| page.id == id && page.loading && page.started == Some(start))
        }));
        page.error = None;
        let id = page.id;
        let target = page.target.clone();
        let client = api.clone();
        let task =
            cx.background_spawn(async move { page_data(&client, &target.path, target.number) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let Some(page) = b.tabs.by_id(id) else {
                    return;
                };
                page.loading = false;
                if std::mem::take(&mut page.reload_pending) {
                    b.reload_tab(id, cx);
                    return;
                }
                match result {
                    Ok(v) => {
                        let item = Arc::new(v);
                        if page.review.is_some() && !pr(&item) {
                            page.error = Some("This pull request is unavailable.");
                            cx.notify();
                            return;
                        }
                        let cache_target = page.target.clone();
                        let renamed = page.item_title() != text(&item, "title");
                        let previous = page.value.replace(item.clone());
                        if page.target.number.is_none() {
                            files::sync_root(page, &item);
                            if previous.as_ref().map(|v| commits::head(v))
                                != Some(commits::head(&item))
                            {
                                page.commits = None;
                            }
                        }
                        if page.review.is_some() {
                            b.load_review(id, item.clone(), api.clone(), cx);
                        } else if page.target.number.is_some() {
                            page.target.pull = pr(&item);
                            let files = page.section == Some(2);
                            b.refresh_detail(&item, cx);
                            if files {
                                b.load_changed_files(text(&item, "id"), cx);
                            }
                        }
                        if let Some(before) = previous.as_deref()
                            && before["id"] == item["id"]
                            && !b.data.assigned.iter().any(|p| p["id"] == item["id"])
                        {
                            b.request_stale_reviews(before, &item, cx);
                        }
                        if pr(&item) {
                            // A new commit needs a full dashboard row, including checks and reviews.
                            if previous
                                .as_deref()
                                .is_none_or(|old| !same_pull_revision(old, &item))
                                && b.data.assigned.iter().chain(&b.data.reviews).any(|row| {
                                    row["id"] == item["id"] && !same_pull_revision(row, &item)
                                })
                            {
                                b.manual_refresh(cx);
                            }
                            b.sync_merge_status(&item);
                            b.recheck_merge_status(std::iter::once(&item), cx);
                        }
                        b.tabs.remember(cache_target, item.clone());
                        b.tabs.dirty |= renamed;
                        let users = nodes(&item["assignees"]["nodes"])
                            .iter()
                            .chain(
                                nodes(&item["reviewRequests"]["nodes"])
                                    .iter()
                                    .map(|r| &r["requestedReviewer"]),
                            )
                            .chain(
                                nodes(&item["latestOpinionatedReviews"]["nodes"])
                                    .iter()
                                    .map(|r| &r["author"]),
                            );
                        b.load_user_avatars(users, cx);
                    }
                    Err(e) => page.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn tab_key(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        let cmd = k.modifiers.control || k.modifiers.platform;
        let tabs = &mut self.tabs;
        if tabs.pages.is_empty() {
            return false;
        }
        match k.key.as_str() {
            "w" if cmd && tabs.active.is_some() => tabs.close(tabs.active.unwrap()),
            "tab" if cmd => {
                let len = tabs.pages.len();
                let i = tabs.pages.iter().position(|p| Some(p.id) == tabs.active);
                let next = if k.modifiers.shift {
                    (i.unwrap_or(0) + len - 1) % len
                } else {
                    i.map_or(0, |i| (i + 1) % len)
                };
                tabs.visit(Some(tabs.pages[next].id));
            }
            "left" | "right" if k.modifiers.alt => tabs.navigate(k.key == "right"),
            "r" if tabs.active.is_some() => self.reload_page(cx),
            "escape" if tabs.active.is_some() && tabs.review().selected.is_none() => {
                tabs.navigate(false)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    pub(super) fn tab_header(&self, header: Div, cx: &mut Context<Self>) -> Div {
        if self.tabs.pages.is_empty() || !self.panel.is_empty() {
            return header;
        }
        header
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|b, e: &gpui::MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    b.tabs.menu_tab = None;
                    b.tabs.menu_position = Some(e.position);
                    cx.notify();
                }),
            )
            .when_some(self.tabs.menu_position, |el, position| {
                let menu = context_list("tab-actions")
                    .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                        b.tabs.menu_position = None;
                        cx.notify();
                    }))
                    .when_some(self.tabs.menu_tab, |menu, id| {
                        menu.child(
                            context_option("close-tab-here", "close", "Close tab").on_click(
                                cx.listener(move |b, _, _, cx| {
                                    cx.stop_propagation();
                                    b.tabs.close(id);
                                    cx.notify();
                                }),
                            ),
                        )
                        .when(self.tabs.pages.len() > 1, |menu| {
                            menu.child(
                                context_option("close-other-tabs", "close", "Close other tabs")
                                    .on_click(cx.listener(move |b, _, _, cx| {
                                        cx.stop_propagation();
                                        b.tabs.close_except(Some(id));
                                        cx.notify();
                                    })),
                            )
                        })
                    })
                    .child(
                        context_option("close-all-tabs", "close", "Close all tabs").on_click(
                            cx.listener(|b, _, _, cx| {
                                cx.stop_propagation();
                                b.tabs.close_all();
                                cx.notify();
                            }),
                        ),
                    );
                el.child(context_popup(position, menu))
            })
    }

    pub(super) fn tab_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let viewport = f32::from(window.viewport_size().width);
        let now = std::time::Instant::now();
        let hovered = self
            .tip_hover
            .as_ref()
            .and_then(|(key, _)| key.strip_prefix("peek-")?.parse().ok());
        let positions = self.tabs.positions(hovered, window, cx);
        let n = self.tabs.pages.len() as f32;
        // Interpolate the slot count so existing tabs resize smoothly even at full width.
        let count = self
            .tabs
            .count
            .get_or_insert_with(|| Slide::at(n, now))
            .progress(n, now, motion::FOLD_MS, window, cx);
        let exit = self.tabs.exiting.as_ref().map_or(1., |(_, _, start)| {
            (now.duration_since(*start).as_secs_f32() * 1000. / motion::FOLD_MS as f32).min(1.)
        });
        if cx.reduce_motion() || exit >= 1. {
            self.tabs.exiting = None;
        } else {
            window.request_animation_frame();
        }
        let tabs = &self.tabs;
        if tabs.pages.is_empty() && tabs.exiting.is_none() {
            return None;
        }
        #[cfg(windows)]
        let viewport = strip_width(viewport, count);
        let mut bar = row()
            .w(px(viewport))
            .h(px(TAB_BAR_HEIGHT))
            // Balance the inset above the main panel when centering the tabs.
            .when(cfg!(windows), |bar| bar.pt(px(CONTENT_INSET)))
            .flex_none()
            .px(px(8.))
            .gap(px(3.))
            .bg(rgb(SURFACE));
        for (forward, name, disabled) in [
            (false, "left", tabs.back.is_empty()),
            (true, "right", tabs.forward.is_empty()),
        ] {
            bar = bar.child(
                ghost()
                    .px_0()
                    .w(px(25.))
                    .id(name)
                    .child(icon(name, MUTED))
                    .when(disabled, |el| el.opacity(0.35).cursor_default())
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.tabs.navigate(forward);
                        cx.notify()
                    })),
            );
        }
        let (width, gap) = tab_geometry(viewport, count);
        let mut list = row()
            .flex_1()
            .min_w_0()
            .gap(px(gap))
            .id("tabs")
            .relative()
            .h(px(30.))
            .overflow_hidden()
            .on_drag_move(
                cx.listener(move |b, event: &gpui::DragMoveEvent<TabDrag>, _, cx| {
                    if event.bounds.contains(&event.event.position) {
                        let x = f32::from(event.event.position.x - event.bounds.origin.x);
                        b.tabs.preview(event.drag(cx).id, x, width, gap);
                    } else {
                        b.tabs.drag = None
                    }
                    cx.notify();
                }),
            )
            .on_drop(cx.listener(|b, drag: &TabDrag, _, cx| {
                b.tabs.drop_tab(drag.id);
                cx.notify()
            }));
        // Only retain a paint-only label during exit. The page and its handlers
        // are removed immediately, including when a background tab is closed.
        if let Some((index, title, _)) = &tabs.exiting {
            list = list.child(
                row()
                    .absolute()
                    .left(px(*index as f32 * (width + gap)))
                    .top(px(6. * exit))
                    .h(px(30.))
                    .w(px(width * (1. - exit)))
                    .overflow_hidden()
                    .rounded(px(7.))
                    .bg(rgb(ACTIVE))
                    .opacity((1. - exit).powi(2))
                    .child(label(title.clone(), MUTED, 13.).ml(px(8.)).truncate()),
            );
        }
        // A pair shares one frame but occupies two slots for drag hit testing.
        let mut group = None;
        for (index, page) in tabs.pages.iter().enumerate() {
            let id = page.id;
            let frame = &positions[&id];
            let shift = (frame.position - index as f32) * (width + gap);
            let highlighted = tabs.drag.as_ref().is_some_and(|drag| drag.highlights(id));
            let pair = tabs.pair(id);
            let paired = pair.is_some();
            let span = width * 2. + gap;
            let button = (span * 0.22).min(22.);
            let width = if paired {
                ((span - 2. * button - 7.) / 2.).max(0.)
            } else {
                width
            };
            let active = tabs.active == Some(id);
            let (glyph, tint) = if page.target.note_id().is_some() {
                ("note", self.accent.light)
            } else if page.target.chat_id().is_some() {
                ("discussion", self.accent.light)
            } else if page.review.is_some() {
                ("review-tab", self.accent.light)
            } else {
                page.target.symbol()
            };
            let title = page.title();
            let compact = width < 112.;
            let source = tabs.group_source(id);
            let show_close = width >= 86. || (active && width >= 50.);
            let show_title = width >= 64. && (!show_close || width >= 86.);
            let working = page
                .target
                .chat_id()
                .is_some_and(|id| self.chat.working(id));
            let done = page
                .target
                .chat_id()
                .is_some_and(|id| self.chat.completed.contains(&id));
            let item = row()
                .id(("tab", id))
                .side_tip(format!("peek-{id}"), self, cx, || {
                    let mut tip = tooltip_panel()
                        .w(px(298.))
                        .gap(px(5.))
                        .child(label(page.title(), FG, 13.).truncate());
                    if let Some(thread) = page.target.chat_id().or_else(|| page.target.changes_id())
                    {
                        tip = tip.child(self.chat.peek(thread))
                    } else if let Some(v) = page.value.as_ref().filter(|v| pr(v)) {
                        let checks = text(
                            &v["commits"]["nodes"][0]["commit"]["statusCheckRollup"],
                            "state",
                        );
                        for (name, value) in [
                            ("Checks", checks),
                            ("Review", text(v, "reviewDecision")),
                            ("Merge", text(v, "mergeStateStatus")),
                        ] {
                            tip = tip.child(label(
                                format!("{name} · {}", if value.is_empty() { "—" } else { value }),
                                MUTED,
                                12.,
                            ))
                        }
                    } else if let Some(id) = page.target.note_id()
                        && let Some((_, _, s)) = self.notes.searchable().find(|(n, _, _)| *n == id)
                    {
                        tip = tip.child(
                            label(s.chars().take(120).collect::<String>(), MUTED, 12.)
                                .whitespace_normal(),
                        )
                    }
                    tip
                })
                .when_some(page.target.chat_id(), |el, thread| {
                    el.drag_over(|s, _: &chat::flow::Source, _, _| s.bg(rgb(ACTIVE)).top(px(2.)))
                        .on_drop(cx.listener(move |b, source: &chat::flow::Source, _, cx| {
                            b.drop_source(Some(thread), source, cx)
                        }))
                })
                .on_drag(
                    TabDrag {
                        id,
                        title: title.clone(),
                        owner: cx.weak_entity(),
                    },
                    |drag, _, _, cx| cx.new(|_| drag.clone()),
                )
                .h(px(if paired { 26. } else { 30. }))
                .w(px(width))
                .when(!paired, |el| el.flex_none())
                .min_w_0()
                .overflow_hidden()
                .px(px(if width < 50. {
                    0.
                } else if compact {
                    3.
                } else {
                    6.
                }))
                .gap(px(if compact { 3. } else { 6. }))
                .justify_center()
                .rounded(px(7.))
                .bg(motion::blend(
                    if active { ACTIVE } else { SURFACE },
                    if active { ACTIVE } else { HOVER },
                    frame.hover,
                ))
                .opacity(frame.appear)
                .top(px(6. * (1. - frame.appear)))
                .when(!paired && width >= 6., |el| {
                    el.border_1().border_color(motion::blend(
                        if active { LINE } else { SURFACE },
                        CONTROL_LINE,
                        frame.hover,
                    ))
                })
                .cursor_pointer()
                .relative()
                .when(!paired, |el| el.left(px(shift)))
                .when(paired, |el| {
                    el.rounded(px(5.)).bg(motion::blend(
                        if active { self.accent.dark } else { BG },
                        HOVER,
                        frame.hover,
                    ))
                })
                .when(!paired && highlighted, |el| {
                    el.border_color(rgb(self.accent.light))
                        .bg(rgb(self.accent.dark))
                        .hover(|s| s.border_color(rgb(self.accent.light)))
                })
                .when(
                    highlighted && tabs.drag.as_ref().is_some_and(Preview::grouping),
                    |el| el.border_2(),
                )
                .when_some(
                    page.target.chat_id().and_then(|id| {
                        self.chat
                            .tab_progress(id, width, self.accent, cx.reduce_motion())
                    }),
                    |el, bar| el.child(bar),
                )
                .when(!working && active && width >= 32. && !highlighted, |el| {
                    el.child(motion::tab_light(
                        id,
                        (width * 0.46).min(68.),
                        self.accent.light,
                    ))
                })
                .when(done && width >= 18., |el| {
                    el.child(
                        dot(0x54a7ff)
                            .absolute()
                            .top(px(2.))
                            .right(px(2.))
                            .size(px(7.)),
                    )
                })
                .when(width >= 18., |el| {
                    if working && !show_title {
                        el.child(Refresh::loading(16.))
                    } else {
                        el.child(icon(glyph, tint).size(px(14.)))
                    }
                })
                .when(width < 18., |el| {
                    el.bg(rgb(if working {
                        self.accent.light
                    } else if done {
                        0x54a7ff
                    } else if active {
                        self.accent.light
                    } else {
                        CONTROL_LINE
                    }))
                })
                .when(show_title, |el| {
                    if working {
                        let available = (width - if show_close { 58. } else { 30. }).max(14.);
                        let mut short = title
                            .chars()
                            .take((available / 7.) as usize)
                            .collect::<String>();
                        if short.len() < title.len() {
                            short.pop();
                            short.push('…');
                        }
                        el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(motion::activity(&short)),
                        )
                    } else {
                        el.child(
                            label(title, if active { FG } else { MUTED }, 13.)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                    }
                })
                .when(show_close, |el| {
                    el.child(
                        dismiss()
                            .size(px(20.))
                            .opacity(if active { 1. } else { frame.hover })
                            .focus_visible(|s| s.opacity(1.))
                            .id(("close-tab", id))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                cx.stop_propagation();
                                b.tabs.close(id);
                                cx.notify()
                            })),
                    )
                })
                .on_mouse_up(
                    gpui::MouseButton::Right,
                    cx.listener(move |b, e: &gpui::MouseUpEvent, _, cx| {
                        cx.stop_propagation();
                        b.hover_tip(&format!("peek-{id}"), false, cx);
                        b.tabs.menu_tab = Some(id);
                        b.tabs.menu_position = Some(e.position);
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    gpui::MouseButton::Middle,
                    cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        b.tabs.close(id);
                        cx.notify()
                    }),
                )
                .on_click(cx.listener(move |b, event: &gpui::ClickEvent, _, cx| {
                    if let Some(from) =
                        source.filter(|_| event.modifiers().control || event.modifiers().platform)
                    {
                        b.tabs.join(from, id);
                    } else {
                        b.tabs.visit(Some(id));
                    }
                    cx.notify()
                }));
            match pair {
                None => list = list.child(item),
                Some([first, _]) if first == id => {
                    let focused = tabs.split() == pair;
                    group = Some(
                        row()
                            .relative()
                            .left(px(shift))
                            .w(px(span))
                            .h(px(30.))
                            .flex_none()
                            .overflow_hidden()
                            .rounded(px(7.))
                            .border_1()
                            .p(px(1.))
                            .border_color(rgb(if focused || highlighted {
                                self.accent.light
                            } else {
                                CONTROL_LINE
                            }))
                            .bg(rgb(BG))
                            .child(item)
                            .child(div().w(px(1.)).h(px(15.)).bg(rgb(CONTROL_LINE))),
                    );
                }
                Some([first, _]) => {
                    if let Some(frame) = group.take() {
                        list = list.child(
                            frame
                                .child(item)
                                .child(self.pair_actions(first, button, cx)),
                        );
                    }
                }
            }
        }
        let bar = bar.child(list);
        #[cfg(not(windows))]
        let bar = self.tab_header(bar, cx);
        Some(bar)
    }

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
        let assignees = nodes(&v["assignees"]["nodes"]);
        if pr(v) {
            let mut people = row()
                .gap(px(6.))
                .min_w_0()
                .ml(px(10.))
                .child(label("Assignee:", MUTED, 12.).flex_none());
            if assignees.is_empty() {
                people = people.child(label("Unassigned", MUTED, 12.));
            }
            for user in assignees {
                people = people.child(self.avatar(user)).child(
                    label(text(user, "login").to_owned(), FG, 12.)
                        .min_w_0()
                        .truncate(),
                );
            }
            info = info.child(people);
        } else if !assignees.is_empty() {
            let names = assignees
                .iter()
                .map(|u| text(u, "login"))
                .collect::<Vec<_>>()
                .join(", ");
            info = info.child(
                label(format!("Assigned to {names}"), MUTED, 12.)
                    .min_w_0()
                    .truncate(),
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
mod tests {
    use super::*;

    #[test]
    fn background_links_preserve_navigation_and_reuse_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tabs.json");
        let mut tabs = Tabs::load(path.clone());
        let target = Target::parse("https://github.com/org/project/pull/42").unwrap();
        let id = tabs
            .open(target.clone(), None, false, TabMode::Background)
            .unwrap();
        assert_eq!(tabs.active, None);
        assert!(tabs.back.is_empty());
        tabs.visit(Some(id));
        tabs.chat(1, "Chat".into());
        tabs.navigate(false);
        tabs.current_mut().unwrap().expanded = [true, false];
        tabs.save(0).unwrap();
        let history = (tabs.back.clone(), tabs.forward.clone());
        tabs.background_note(2, "Notes".into());
        tabs.background_chat(1, "Chat".into());
        assert!(
            tabs.open(target.clone(), None, false, TabMode::Background)
                .is_none()
        );
        let review = tabs.open(target, None, true, TabMode::Background).unwrap();
        assert_ne!(review, id);
        assert_eq!(tabs.active, Some(id));
        assert_eq!(tabs.current().unwrap().expanded, [true, false]);
        assert_eq!((&tabs.back, &tabs.forward), (&history.0, &history.1));
        assert!(tabs.dirty);
        tabs.save(0).unwrap();
        let restored = Tabs::load(path);
        assert_eq!(restored.pages.len(), 4);
        assert_eq!(restored.active, Some(id));
        tabs.navigate(true);
        assert_eq!(tabs.chat_id(), Some(1));
    }

    #[test]
    fn child_tabs_preserve_parent_focus_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut tabs = Tabs::load(dir.path().join("tabs.json"));
        tabs.chat(1, "Coordinator".into());
        for id in 2..=5 {
            tabs.background_chat(id, format!("PR {id}"));
        }
        assert_eq!(tabs.chat_id(), Some(1));
        assert_eq!(tabs.pages.len(), 5);
        tabs.navigate(false);
        assert_eq!(tabs.chat_id(), None);
    }
    #[test]
    fn retired_notification_page_restores_home() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tabs.json");
        Tabs::load(file.clone()).save(3).unwrap();
        assert_eq!(Tabs::load(file).sidebar, 0);
    }

    #[test]
    fn session_restores_reordered_review_and_active_page_without_drafts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tabs.json");
        let mut tabs = Tabs::load(file.clone());
        let target = Target::parse("https://github.com/o/r/pull/42").unwrap();
        let item = Some(Arc::new(json!({"title":"Fix build","body":"Private body"})));
        tabs.push(target.clone(), item.clone(), false);
        tabs.push(
            Target::parse("https://github.com/o/r").unwrap(),
            None,
            false,
        );
        tabs.push(target, item, true);
        tabs.review_mut().note = "Private note".into();
        tabs.save(1).unwrap();
        tabs.reorder(3, 1);
        tabs.save(1).unwrap();
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(!raw.contains("Private"));
        let mut restored = Tabs::load(file.clone());
        assert_eq!(restored.sidebar, 0);
        assert!(restored.current().unwrap().review.is_some());
        assert!(restored.review().note.is_empty());
        assert_eq!(
            restored.pages.iter().map(Page::title).collect::<Vec<_>>(),
            ["Review #42  Fix build", "Fix build", "o/r"]
        );
        restored.close(1);
        restored.visit(None);
        restored.save(0).unwrap();
        let mut restored = Tabs::load(file.clone());
        assert!(restored.current().is_none());
        assert_eq!(restored.pages.len(), 2);
        restored.close(1);
        restored.close(2);
        restored.save(0).unwrap();
        assert!(Tabs::load(file).pages.is_empty());
    }
    #[test]
    fn next_review_prefers_recent_ready_pr() {
        let board = Board {
        data:Arc::new(Overview{
            reviews:(1..=7).map(|n|Arc::new(json!({"number":n,"title":format!("Work {n}"),"updatedAt":format!("2026-12-0{n}"),"isDraft":n==7}))).collect(),
            ..Default::default()
        }), ..Default::default() };
        assert_eq!(board.next_review().map(number), Some(6));
    }
    #[test]
    fn factory_reuses_one_local_tab_and_preserves_chat_history() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session.json");
        let mut tabs = Tabs::load(file.clone());
        tabs.chat(42, "First".into());
        tabs.push(Target::factory(), None, false);
        tabs.push(Target::factory(), None, false);
        assert_eq!(tabs.pages.len(), 2);
        tabs.navigate(false);
        assert_eq!(tabs.chat_id(), Some(42));
        tabs.navigate(true);
        assert!(tabs.factory_open());
        tabs.save(4).unwrap();
        let restored = Tabs::load(file);
        assert!(restored.factory_open());
        let page = restored.current().unwrap();
        assert!(page.target.local());
        assert_eq!(page.title(), "Software Factory");
    }
    #[test]
    fn chat_tabs_restore_without_github_fetch() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session.json");
        let mut tabs = Tabs::load(file.clone());
        tabs.chat(42, "First".into());
        tabs.chat(42, "First".into());
        tabs.rename_chat(42, "Updated".into());
        tabs.save(4).unwrap();
        let mut restored = Tabs::load(file);
        assert_eq!(restored.chat_id(), Some(42));
        assert_eq!(restored.current().unwrap().title(), "Updated");
        assert_eq!(restored.sidebar, 4);
        restored.close_chat(42);
        assert!(restored.pages.is_empty());
    }
    #[test]
    fn links_route_by_resource() {
        for path in [
            "org/project",
            "org/project/issues/22",
            "org/project/pull/42",
        ] {
            let url = format!("https://github.com/{path}");
            assert_eq!(
                Target::parse(&format!("{url}#issuecomment-14"))
                    .unwrap()
                    .url(),
                url
            );
        }
        for url in [
            "https://example.com/o/r",
            "https://github.com/o/r/actions/runs/21",
            "https://github.com/notifications",
        ] {
            assert!(Target::parse(url).is_none());
        }
    }

    #[test]
    fn repeated_opens_reuse_state_and_history() {
        let mut tabs = Tabs::default();
        let pull = Target::parse("https://github.com/o/r/pull/1").unwrap();
        tabs.push(pull, None, false);
        tabs.current_mut().unwrap().section = Some(2);
        tabs.push(
            Target::parse("https://github.com/o/r").unwrap(),
            None,
            false,
        );
        let same = Target::parse("https://github.com/O/R/pull/1#issuecomment-1").unwrap();
        assert_eq!(tabs.push(same, None, false), None);
        assert_eq!(tabs.pages.len(), 2);
        assert_eq!(tabs.current().unwrap().section, Some(2));
        tabs.navigate(false);
        assert_eq!(tabs.active, Some(2));
        tabs.navigate(true);
        assert_eq!(tabs.active, Some(1));
        tabs.close(1);
        assert_eq!(tabs.active, Some(2));
        tabs.close(2);
        assert!(tabs.pages.is_empty() && tabs.active.is_none());
    }
    #[test]
    fn close_all_clears_groups_history_and_saved_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tabs.json");
        let mut tabs = Tabs::load(file.clone());
        for n in 1..=3 {
            tabs.open_note(n, n.to_string());
        }
        tabs.join(1, 2);
        tabs.navigate(false);
        tabs.save(0).unwrap();
        tabs.close_all();
        assert!(tabs.pages.is_empty() && tabs.active.is_none());
        assert!(tabs.pairs.is_empty() && tabs.back.is_empty() && tabs.forward.is_empty());
        tabs.save(0).unwrap();
        assert!(Tabs::load(file).pages.is_empty());
    }
    #[test]
    fn close_others_keeps_clicked_tab_and_unsent_reviews() {
        let mut tabs = Tabs::default();
        tabs.open_note(10, "keep".into());
        tabs.open_note(11, "close".into());
        tabs.push(
            Target::parse("https://github.com/o/r/pull/42").unwrap(),
            None,
            true,
        );
        tabs.review_by_id(3).unwrap().note = "draft".into();
        tabs.close_except(Some(1));
        assert_eq!(tabs.note_id(), Some(10));
        assert_eq!(tabs.pages.len(), 2);
        assert!(tabs.review_by_id(3).unwrap().close_blocked);
    }
    #[test]
    fn close_all_keeps_unsent_and_sending_reviews() {
        let mut tabs = Tabs::default();
        for n in 1..=3 {
            tabs.push(
                Target::parse(&format!("https://github.com/o/r/pull/{n}")).unwrap(),
                None,
                true,
            );
        }
        tabs.review_by_id(1).unwrap().note = "draft".into();
        tabs.review_by_id(2).unwrap().sending = true;
        tabs.close_all();
        assert_eq!(tabs.pages.len(), 2);
        assert_eq!(tabs.review().note, "draft");
        assert!(tabs.reviews().all(|review| review.close_blocked));
    }
    #[test]
    fn reorder_preserves_active_tab_and_history() {
        let mut tabs = Tabs::default();
        for n in 1..=3 {
            tabs.push(
                Target::parse(&format!("https://github.com/o/r/issues/{n}")).unwrap(),
                None,
                false,
            );
        }
        tabs.reorder(1, 3);
        assert_eq!(
            tabs.pages.iter().map(|p| p.id).collect::<Vec<_>>(),
            [2, 3, 1]
        );
        assert_eq!(tabs.active, Some(3));
        tabs.reorder(3, 2);
        assert_eq!(
            tabs.pages.iter().map(|p| p.id).collect::<Vec<_>>(),
            [3, 2, 1]
        );
        tabs.navigate(false);
        assert_eq!(tabs.active, Some(2));
    }
    #[test]
    fn reviews_keep_drafts_separate_and_protect_unsent_work() {
        let mut tabs = Tabs::default();
        let a = Target::parse("https://github.com/o/r/pull/1").unwrap();
        let b = Target::parse("https://github.com/o/r/pull/2").unwrap();
        let item = Some(Arc::new(json!({"title":"First"})));
        tabs.push(a.clone(), item.clone(), false);
        tabs.push(a.clone(), item.clone(), true);
        tabs.review_mut().note = "draft".into();
        tabs.review_mut().file = 4;
        tabs.push(b, Some(Arc::new(json!({"title":"Second"}))), true);
        assert!(tabs.review().note.is_empty());
        tabs.review_by_id(2).unwrap().loaded = true;
        assert!(!tabs.review().loaded);
        assert_eq!(tabs.push(a, item, true), None);
        assert_eq!(tabs.pages.len(), 3);
        assert_eq!(tabs.review().file, 4);
        assert_eq!(tabs.review().note, "draft");
        tabs.close(2);
        assert_eq!(tabs.active, Some(2));
        tabs.review_mut().note.clear();
        tabs.close(2);
        assert!(tabs.review_by_id(2).is_none());
    }
    #[test]
    fn late_responses_cannot_replace_a_new_page() {
        let mut tabs = Tabs::default();
        let target = Target::parse("https://github.com/o/r/issues/3").unwrap();
        tabs.push(target.clone(), None, false);
        tabs.close(1);
        tabs.push(target, None, false);
        assert!(tabs.by_id(1).is_none());
        assert_eq!(tabs.active, Some(2));
    }
}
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
