use super::*;

const PURPLE: u32 = 0xb493fa;
#[derive(Clone, Debug, PartialEq)]
struct Target {
    path: String,
    number: Option<u64>,
    pull: bool,
}
impl Target {
    fn parse(url: &str) -> Option<Self> {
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
        self.note_id().is_some() || self.chat_id().is_some() || self.changes_id().is_some()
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
        if self.number.is_none() {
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
    url: String,
    review: bool,
    title: String,
}
#[derive(Default)]
pub(super) struct Tabs {
    session_path: Option<std::path::PathBuf>,
    dirty: bool,
    sidebar: usize,
    pages: Vec<Page>,
    empty_review: review::ReviewState,
    active: Option<usize>,
    back: Vec<Option<usize>>,
    forward: Vec<Option<usize>>,
    next: usize,
}

pub(super) struct Page {
    pub id: usize,
    saved_title: String,
    target: Target,
    review: Option<Box<review::ReviewState>>,
    value: Option<Arc<V>>,
    loading: bool,
    error: Option<&'static str>,
    pub section: Option<usize>,
    pub scroll: gpui::ScrollHandle,
    pub fade: std::rc::Rc<std::cell::Cell<workspace::ScrollFade>>,
}
impl Page {
    fn item_title(&self) -> &str {
        self.value
            .as_ref()
            .map(|v| text(v, "title"))
            .filter(|t| !t.is_empty())
            .unwrap_or(&self.saved_title)
    }
    fn title(&self) -> String {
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
            for (index, saved) in session.pages.into_iter().enumerate() {
                let Some(target) = Target::parse(&saved.url) else {
                    continue;
                };
                if saved.review && !target.pull && target.changes_id().is_none() {
                    continue;
                }
                if let Some(id) = tabs.push(target, None, saved.review) {
                    tabs.by_id(id).unwrap().saved_title = saved.title;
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
            if session.sidebar < 6 {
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
    pub fn changes_id(&self) -> Option<u64> {
        self.current()?.target.changes_id()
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
        if self.pages.is_empty() { 0. } else { 42. }
    }
    pub fn current(&self) -> Option<&Page> {
        self.pages.iter().find(|p| Some(p.id) == self.active)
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
    fn reorder(&mut self, from: usize, to: usize) {
        let Some(src) = self.pages.iter().position(|p| p.id == from) else {
            return;
        };
        let Some(dest) = self.pages.iter().position(|p| p.id == to) else {
            return;
        };
        let page = self.pages.remove(src);
        self.pages.insert(dest, page);
        self.dirty = true;
    }
    fn push(&mut self, target: Target, value: Option<Arc<V>>, review: bool) -> Option<usize> {
        if let Some(page) = self.pages.iter().find(|p| {
            p.review.is_some() == review
                && p.target.path.eq_ignore_ascii_case(&target.path)
                && p.target.number == target.number
        }) {
            let id = page.id;
            self.visit(Some(id));
            return None;
        }
        self.next += 1;
        self.pages.push(Page {
            id: self.next,
            saved_title: String::new(),
            target,
            review: review.then(Default::default),
            value,
            loading: false,
            error: None,
            section: None,
            scroll: Default::default(),
            fade: Default::default(),
        });
        self.visit(Some(self.next));
        Some(self.next)
    }
    fn close(&mut self, id: usize) {
        if let Some(state) = self.review_by_id(id)
            && (state.sending || state.unsaved())
        {
            self.visit(Some(id));
            self.review_mut().close_blocked = true;
            return;
        }
        self.pages.retain(|p| p.id != id);
        for stack in [&mut self.back, &mut self.forward] {
            stack.retain(|v| *v != Some(id));
            stack.dedup();
        }
        if self.active == Some(id) {
            let next = self
                .back
                .pop()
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
// The navigation controls take 16 px of padding, two 25 px buttons and two 3 px gaps.
fn tab_geometry(viewport: f32, count: usize) -> (f32, f32) {
    let available = (viewport - 72.).max(0.);
    let n = count.max(1) as f32;
    let gap = (available / n * 0.06).min(5.);
    let width = ((available - gap * (n - 1.)) / n).min(222.);
    (width, gap)
}
#[test]
fn tabs_fit_without_horizontal_scrolling() {
    for viewport in [540., 900., 1160., 1920.] {
        for n in 1..=200 {
            let (w, gap) = tab_geometry(viewport, n);
            assert!(w > 0. && w <= 222.);
            assert!(w * n as f32 + gap * (n - 1) as f32 <= viewport - 72. + 0.01);
        }
    }
}
#[derive(Clone)]
struct TabDrag {
    width: f32,
    id: usize,
    title: String,
    glyph: &'static str,
    tint: u32,
}
impl Render for TabDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .w(px(self.width))
            .overflow_hidden()
            .h(px(30.))
            .px(px(10.))
            .gap(px(8.))
            .rounded(px(7.))
            .bg(rgb(ACTIVE))
            .border_1()
            .border_color(rgb(CONTROL_LINE))
            .shadow_md()
            .cursor(gpui::CursorStyle::ClosedHand)
            .child(icon(self.glyph, self.tint).size(px(14.)))
            .child(label(self.title.clone(), FG, 13.).min_w_0().truncate())
    }
}
impl Board {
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
        }
    }
    pub(super) fn sync_tabs(&mut self, cx: &mut Context<Self>) {
        if self.tabs.save(self.tab).is_err() {
            self.error = Some("Could not save open tabs.");
        }
        if self.tabs.current().is_some_and(|p| {
            !p.target.local() && p.value.is_none() && !p.loading && p.error.is_none()
        }) {
            self.reload_page(cx);
        }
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
                    .on_click(cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        b.open_page(
                            Target {
                                path: path.clone(),
                                number: None,
                                pull: false,
                            },
                            None,
                            cx,
                        );
                    }))
            })
    }
    pub(super) fn open_review(&mut self, item: V, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else {
            return;
        };
        self.panel.clear();
        self.center_until = None;
        self.error = None;
        let target = Target {
            path: repo(&item).into(),
            number: Some(number(&item)),
            pull: true,
        };
        let item = Arc::new(item);
        let Some(id) = self.tabs.push(target, Some(item.clone()), true) else {
            cx.notify();
            return;
        };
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
        let client = api.clone();
        let task = cx.background_spawn(async move {
            (pull_files(&client, &item), review::comments(&client, &item))
        });
        cx.spawn(async move |this, cx| {
            let (files, comments) = task.await;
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
    pub(super) fn open_item(&mut self, item: &V, cx: &mut Context<Self>) {
        self.open_page(
            Target {
                path: repo(item).into(),
                number: Some(number(item)),
                pull: pr(item),
            },
            Some(Arc::new(item.clone())),
            cx,
        );
    }
    pub(super) fn open_target(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Some(target) = Target::parse(url) {
            self.open_page(target, None, cx)
        } else {
            cx.open_url(url)
        }
    }
    fn open_page(&mut self, target: Target, value: Option<Arc<V>>, cx: &mut Context<Self>) {
        self.center_until = None;
        self.hover_task = None;
        self.panel.clear();
        if self.tabs.push(target, value.clone(), false).is_none() {
            cx.notify();
            return;
        }
        if let Some(v) = value {
            self.refresh_detail(&v, cx);
        }
        self.reload_page(cx);
    }
    pub(super) fn reload_page(&mut self, cx: &mut Context<Self>) {
        let (Some(api), Some(page)) = (self.api.clone(), self.tabs.current_mut()) else {
            return;
        };
        if page.target.local() || (page.review.is_some() && page.value.is_some()) || page.loading {
            return;
        }
        page.loading = true;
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
                match result {
                    Ok(v) => {
                        let item = Arc::new(v);
                        if page.review.is_some() && !pr(&item) {
                            page.error = Some("This pull request is unavailable.");
                            cx.notify();
                            return;
                        }
                        let renamed = page.item_title() != text(&item, "title");
                        page.value = Some(item.clone());
                        if page.review.is_some() {
                            b.load_review(id, item, api.clone(), cx);
                        } else if page.target.number.is_some() {
                            page.target.pull = pr(&item);
                            let files = page.section == Some(2);
                            b.refresh_detail(&item, cx);
                            if files {
                                b.load_changed_files(text(&item, "id"), cx);
                            }
                        }
                        b.tabs.dirty |= renamed;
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
    pub(super) fn tab_strip(&self, viewport: f32, cx: &mut Context<Self>) -> Option<Div> {
        let tabs = &self.tabs;
        if tabs.pages.is_empty() {
            return None;
        }
        let mut bar = row()
            .h(px(tabs.height()))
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
        let (width, gap) = tab_geometry(viewport, tabs.pages.len());
        let mut list = row()
            .flex_1()
            .min_w_0()
            .gap(px(gap))
            .id("tabs")
            .overflow_hidden()
            .on_drag_move(
                cx.listener(move |b, event: &gpui::DragMoveEvent<TabDrag>, _, cx| {
                    if !event.bounds.contains(&event.event.position) {
                        return;
                    }
                    let x = f32::from(event.event.position.x - event.bounds.origin.x);
                    let slot = ((x + gap / 2.) / (width + gap)) as usize;
                    if let Some(target) = b
                        .tabs
                        .pages
                        .get(slot.min(b.tabs.pages.len().saturating_sub(1)))
                    {
                        let id = event.drag(cx).id;
                        if id != target.id {
                            b.tabs.reorder(id, target.id);
                            cx.notify();
                        }
                    }
                }),
            )
            .on_drop(|_: &TabDrag, _, _| {});
        for page in &tabs.pages {
            let id = page.id;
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
            list = list.child(
                row()
                    .id(("tab", id))
                    .on_drag(
                        TabDrag {
                            id,
                            width,
                            title: title.clone(),
                            glyph,
                            tint,
                        },
                        |drag, _, _, cx| cx.new(|_| drag.clone()),
                    )
                    .h(px(30.))
                    .w(px(width))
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
                    .bg(rgb(if active { ACTIVE } else { BG }))
                    .when(width >= 6., |el| {
                        el.border_1()
                            .border_color(rgb(if active { CONTROL_LINE } else { LINE }))
                    })
                    .cursor_pointer()
                    .hover(|s| s.border_color(rgb(CONTROL_LINE)))
                    .relative()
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
                            el.child(motion::spin(icon("refresh", self.accent.light)))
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
                        el.child(dismiss().size(px(20.)).id(("close-tab", id)).on_click(
                            cx.listener(move |b, _, _, cx| {
                                cx.stop_propagation();
                                b.tabs.close(id);
                                cx.notify()
                            }),
                        ))
                    })
                    .on_mouse_down(
                        gpui::MouseButton::Middle,
                        cx.listener(move |b, _, _, cx| {
                            cx.stop_propagation();
                            b.tabs.close(id);
                            cx.notify()
                        }),
                    )
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.tabs.visit(Some(id));
                        cx.notify()
                    })),
            );
        }
        Some(bar.child(list))
    }

    pub(super) fn tab_page(&self, page: &Page, cx: &mut Context<Self>) -> Div {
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
            .when(page.loading, |el| el.child(motion::loading(dot(tint))))
            .child(
                ghost()
                    .id("reload-page")
                    .child(icon("refresh", MUTED))
                    .on_click(cx.listener(|b, _, _, cx| b.reload_page(cx))),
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
                el.child(retry_row("retry-page", e, cx, |b, cx| b.reload_page(cx)))
            });
        let Some(v) = page.value.as_ref() else {
            return body.when(page.loading, |el| {
                el.child(motion::loading(skeleton(false)))
            });
        };
        if target.number.is_none() {
            return body.child(self.repository_page(v, page, cx));
        }
        let state = match text(v, "state") {
            "CLOSED" => "Closed",
            "MERGED" => "Merged",
            _ if v["isDraft"] == true => "Draft",
            _ => "Open",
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
            info = info.child(self.reviewer_badges(v, "page-reviewers", cx));
        }
        let assignees = nodes(&v["assignees"]["nodes"])
            .iter()
            .map(|u| text(u, "login"))
            .collect::<Vec<_>>()
            .join(", ");
        if !assignees.is_empty() {
            info = info.child(
                label(format!("Assigned to {assignees}"), MUTED, 12.)
                    .min_w_0()
                    .truncate(),
            )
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
                label(text(item, "title").to_owned(), FG, 13.)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .when(item["isDraft"] == true, |el| {
                el.child(badge("Draft", MUTED))
            })
            .child(
                label(subtitle, MUTED, 12.)
                    .max_w(px(if self.compact { 105. } else { 220. }))
                    .truncate(),
            )
            .on_click(cx.listener(move |b, _, _, cx| b.open_page(target.clone(), None, cx)))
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
            .child(meta);
        for (pull, key, title) in [
            (true, "pullRequests", "Open pull requests"),
            (false, "issues", "Open issues"),
        ] {
            let items = nodes(&v[key]["nodes"]);
            let count = v[key]["totalCount"].as_u64().unwrap_or_default() as usize;
            let mut list = card().child(
                section_header(title, count).when(count > items.len(), |el| {
                    el.child(label("30 most recently updated", DIM, 12.).ml_auto())
                }),
            );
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
        assert_eq!(restored.sidebar, 1);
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
    fn suggestions_prefer_ready_recent_reviews_and_search_all() {
        let mut board = Board::default();
        board.data=Arc::new(Overview{
            reviews:(1..=7).map(|n|Arc::new(json!({"number":n,"title":format!("Work {n}"),"updatedAt":format!("2026-12-0{n}"),"isDraft":n==7}))).collect(),
            ..Default::default()
        });
        assert_eq!(
            board.matches().map(number).collect::<Vec<_>>(),
            [6, 5, 4, 3, 2]
        );
        board.query = "work 7".into();
        assert_eq!(board.matches().map(number).collect::<Vec<_>>(), [7]);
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
