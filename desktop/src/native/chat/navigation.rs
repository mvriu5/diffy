//! One conversation list per profile, independent of which tab displays the chat.
use super::*;
use std::{cell::Cell, collections::BTreeSet};

const MIN_WIDTH: f32 = 218.;
const MAX_WIDTH: f32 = 400.;

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub(super) width: u16,
    pub(super) order: Vec<String>,
    pub(super) projects: HashMap<String, ProjectStyle>,
    pub(super) last: Option<u64>,
    hidden: bool,
    // Regular groups start open, the archive starts closed.
    pub(super) toggled: BTreeSet<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            width: 260,
            order: Vec::new(),
            projects: HashMap::new(),
            last: None,
            hidden: false,
            toggled: BTreeSet::new(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ProjectStyle {
    pub(super) name: String,
    pub(super) icon: String,
    pub(super) removed: bool,
    pub(super) explicit: bool,
}

#[derive(Default)]
pub(crate) struct Rail {
    pub(crate) project_name: String,
    pub(super) project_key: String,
    pub(super) project_folder: Option<PathBuf>,
    pub(super) project_error: Option<&'static str>,
    pub(super) scroll: gpui::UniformListScrollHandle,
    pub(super) reveal: Cell<Option<u64>>,
    pub(crate) drawer: bool,
    narrow: bool,
    slide: Option<motion::Slide>,
    fraction: f32,
    selected: Option<u64>,
}

impl State {
    pub(super) fn rail_collapsed(&self, key: &str, archive: bool) -> bool {
        archive != self.store.rail.toggled.contains(key)
    }

    pub(crate) fn has_unread_chats(&self) -> bool {
        self.store
            .threads
            .iter()
            .any(|t| !t.temporary && t.unread && !t.archived)
    }

    fn resumable(&self, id: u64) -> bool {
        id == 0 || self.get(id).is_some_and(|t| !t.temporary && !t.archived)
    }
}

struct ResizeRail;
impl Render for ResizeRail {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn rail_space(available: f32, split: bool) -> f32 {
    (available - if split { 880. } else { 480. }).clamp(0., MAX_WIDTH)
}

impl Board {
    pub(crate) fn showing_chat(&self) -> bool {
        self.tabs.chat_id().is_some()
            || (self.tabs.current().is_none() && self.tab == 4)
            || self.tabs.in_chat_split()
    }

    fn rail_available(&self) -> bool {
        self.api.is_some()
    }

    // The primary rail, the palette and dropped sources distinguish resuming a
    // conversation from explicitly asking for the composer.
    pub(crate) fn resume_chat(&mut self, cx: &mut Context<Self>) {
        self.panel.clear();
        self.chat.draft.menu = "";
        if self.chat.store.rail.hidden {
            self.chat.store.rail.hidden = false;
            self.save_chat();
        }
        self.restore_chat_tab(cx);
        if self.chat.rail.narrow {
            self.chat.rail.drawer = true;
        }
    }

    pub(crate) fn restore_chat_tab(&mut self, cx: &mut Context<Self>) {
        let target = self
            .tabs
            .chat_id()
            .or_else(|| {
                self.chat
                    .store
                    .rail
                    .last
                    .filter(|id| self.chat.resumable(*id))
            })
            .or_else(|| {
                self.tabs
                    .shared_chat_id()
                    .filter(|id| self.chat.resumable(*id))
            })
            .or_else(|| self.chat.last_chat_id())
            .unwrap_or_default();
        if target != 0 && self.chat.get(target).is_some() {
            self.open_chat(target, TabMode::Foreground, cx);
        } else {
            self.new_chat(cx);
        }
    }

    pub(crate) fn new_chat(&mut self, cx: &mut Context<Self>) {
        self.panel.clear();
        self.chat.draft.menu = "";
        self.chat.rail.drawer = false;
        self.reset_rail_scroll();
        // Return to unsent text and attachments instead of discarding them.
        self.tabs.chat(0, "New chat".into());
        self.autofocus = Some(Field::Prompt);
        cx.notify();
    }

    pub(super) fn archive_chat(&mut self, id: u64, archived: bool, cx: &mut Context<Self>) {
        self.chat.draft.menu = "";
        let Some(chat) = self.chat.get_mut(id) else {
            return;
        };
        if archived && !chat.can_archive() {
            cx.notify();
            return;
        }
        chat.set_archived(archived);
        if archived {
            self.replace_shared_chat(id);
        } else {
            self.chat.rail.reveal.set(Some(id));
        }
        self.save_chat();
        cx.notify();
    }

    // Keep a shared split intact when the conversation in it disappears.
    pub(super) fn replace_shared_chat(&mut self, id: u64) {
        if self.tabs.shared_chat_id() != Some(id) || self.tabs.chat_id() != Some(id) {
            return;
        }
        if let Some(next) = self.chat.last_chat_id()
            && !self.tabs.has_chat_tab(next)
            && let Some(t) = self.chat.get(next)
        {
            self.tabs.chat(next, t.title.clone());
        } else {
            self.tabs.chat(0, "New chat".into());
        }
    }

    pub(crate) fn reset_rail_scroll(&self) {
        self.chat.rail.reveal.set(None);
        self.chat
            .rail
            .scroll
            .scroll_to_item(0, gpui::ScrollStrategy::Top);
    }

    pub(super) fn toggle_chat_group(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.chat.store.rail.toggled.remove(key) {
            self.chat.store.rail.toggled.insert(key.to_owned());
        }
        self.save_chat();
        cx.notify();
    }

    pub(crate) fn toggle_chat_rail(&mut self, cx: &mut Context<Self>) {
        self.chat.draft.menu = "";
        if self.chat.rail.narrow {
            self.chat.rail.drawer = !self.chat.rail.drawer;
        } else {
            self.chat.store.rail.hidden = !self.chat.store.rail.hidden;
            self.save_chat();
        }
        self.chat.rail.reveal.set(self.tabs.chat_id());
        cx.notify();
    }

    pub(crate) fn chat_rail_key(
        &mut self,
        key: &gpui::Keystroke,
        typing: Option<Field>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.panel.is_empty() || !self.rail_available() {
            return false;
        }
        match key.key.as_str() {
            "escape"
                if matches!(
                    self.chat.draft.menu,
                    "recent" | "rail-move" | "rail-project" | "rail-remove" | "rail-create"
                ) =>
            {
                self.chat.draft.menu = ""
            }
            "escape" if self.chat.rail.drawer => self.chat.rail.drawer = false,
            "enter"
                if typing == Some(Field::RailProjectName)
                    && matches!(self.chat.draft.menu, "rail-project" | "rail-create") =>
            {
                self.save_project_name(cx)
            }
            _ => return false,
        }
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(crate) fn sync_chat_rail(&mut self, window: &mut Window, cx: &App) {
        let narrow = rail_space(content_width(window), self.tabs.split().is_some()) < MIN_WIDTH;
        if self.chat.rail.narrow != narrow {
            self.chat.rail.slide = None;
        }
        self.chat.rail.narrow = narrow;
        if !narrow || !self.rail_available() {
            self.chat.rail.drawer = false;
        }
        if (!self.rail_available() || (narrow && !self.chat.rail.drawer))
            && matches!(
                self.chat.draft.menu,
                "recent" | "rail-move" | "rail-project" | "rail-remove" | "rail-create"
            )
        {
            self.chat.draft.menu = "";
        }
        let open = self.docked_chat_width(window) > 0. || self.chat.rail.drawer;
        let target = if open { 1. } else { 0. };
        let now = std::time::Instant::now();
        let rail = &mut self.chat.rail;
        rail.fraction = rail
            .slide
            .get_or_insert_with(|| motion::Slide::at(target, now))
            .progress(target, now, 155, window, cx);
        let id = self.tabs.chat_id();
        if self.chat.rail.selected != id {
            self.chat.rail.selected = id;
            self.chat.rail.reveal.set(id);
            if let Some(id) = id
                && (id == 0
                    || self
                        .chat
                        .get(id)
                        .is_some_and(|t| !t.temporary && !t.archived))
                && self.chat.store.rail.last != Some(id)
            {
                self.chat.store.rail.last = Some(id);
                if self.chat.db.is_some() {
                    self.save_chat();
                }
            }
        }
    }

    pub(crate) fn docked_chat_width(&self, window: &Window) -> f32 {
        let room = rail_space(content_width(window), self.tabs.split().is_some());
        if room < MIN_WIDTH || !self.rail_available() || self.chat.store.rail.hidden {
            return 0.;
        }
        (self.chat.store.rail.width as f32).clamp(MIN_WIDTH, room)
    }

    pub(crate) fn visible_chat_width(&self, window: &Window) -> f32 {
        if self.chat.rail.narrow || !self.rail_available() {
            return 0.;
        }
        let room = rail_space(content_width(window), self.tabs.split().is_some());
        if room < MIN_WIDTH {
            return 0.;
        }
        (self.chat.store.rail.width as f32).clamp(MIN_WIDTH, room) * self.chat.rail.fraction
    }

    pub(crate) fn chat_rail_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.rail_available() {
            return None;
        }
        let available = content_width(window);
        let drawer = self.chat.rail.narrow;
        let fraction = self.chat.rail.fraction;
        if fraction == 0. && !self.chat.rail.drawer && self.docked_chat_width(window) == 0. {
            return None;
        }
        let max = if drawer {
            MAX_WIDTH
        } else {
            rail_space(available, self.tabs.split().is_some())
        };
        let size = (self.chat.store.rail.width as f32)
            .clamp(MIN_WIDTH, max)
            .min(available.max(0.));
        // Slide a fixed-width list behind the main rail so titles never reflow.
        let panel = div()
            .absolute()
            .top_0()
            .left(px(size * (fraction - 1.)))
            .h_full()
            .w(px(size))
            .flex_none()
            .bg(rgb(SURFACE))
            .occlude()
            .pl(px(4.))
            .child(self.chat_rail(cx))
            .when(!drawer, |el| {
                el.on_drag_move(cx.listener(
                    move |b, e: &gpui::DragMoveEvent<ResizeRail>, _, cx| {
                        let requested = f32::from(e.event.position.x - e.bounds.left()) + 3.;
                        b.chat.store.rail.width = requested.clamp(MIN_WIDTH, max).round() as u16;
                        cx.notify();
                    },
                ))
                .child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .bottom_0()
                        .w(px(6.))
                        .id("resize-chat-list")
                        .cursor(gpui::CursorStyle::ResizeLeftRight)
                        .hover(|s| s.border_r_2().border_color(rgb(self.accent.base)))
                        .on_drag(ResizeRail, |_, _, _, cx| cx.new(|_| ResizeRail)),
                )
            });
        if drawer {
            Some(
                div()
                    .absolute()
                    .inset_0()
                    .left(px(SIDEBAR_WIDTH))
                    .overflow_hidden()
                    .occlude()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(gpui::rgba((68. * fraction).round() as u32))
                            .id("chat-list-scrim")
                            .on_click(cx.listener(|b, _, _, cx| b.toggle_chat_rail(cx))),
                    )
                    .child(panel.shadow_lg()),
            )
        } else {
            Some(
                div()
                    .relative()
                    .flex_none()
                    .h_full()
                    .w(px(size * fraction))
                    .overflow_hidden()
                    .child(panel),
            )
        }
    }

    pub(crate) fn chat_rail_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        ghost()
            .id("show-chat-list")
            .size(px(30.))
            .px_0()
            .justify_center()
            .child(icon("chat-list", MUTED).size(px(17.)))
            .side_tip("show-chat-list", self, cx, || {
                tooltip_label("Show chats", FG)
            })
            .on_click(cx.listener(|b, _, _, cx| b.toggle_chat_rail(cx)))
    }
}

#[test]
fn rail_leaves_usable_width_for_each_pane() {
    assert!(rail_space(680., false) < MIN_WIDTH);
    assert!(rail_space(1024., true) < MIN_WIDTH);
    assert_eq!(rail_space(1200., true), 320.);
    assert_eq!(rail_space(1800., true), MAX_WIDTH);
    for width in [698., 760., 930., 1110., 1366.] {
        for split in [true, false] {
            let space = rail_space(width, split);
            if space >= MIN_WIDTH {
                assert!(width - space >= if split { 880. } else { 480. });
            }
        }
    }
}

#[test]
fn rail_preferences_restore_activity_and_project_style() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("chat.json");
    let mut state = State::load(file.clone());
    state.store.rail.last = Some(14);
    state
        .store
        .rail
        .toggled
        .extend(["general".into(), "archive".into()]);
    state.store.rail.hidden = true;
    state
        .store
        .rail
        .projects
        .entry("path:test".into())
        .or_default()
        .icon = "spark".into();
    state.store.threads.push(Thread {
        id: 14,
        ..Default::default()
    });
    state.save().unwrap();
    drop(state);
    let state = State::load(file);
    assert_eq!(state.store.rail.projects["path:test"].icon, "spark");
    assert!(state.store.rail.hidden);
    assert!(state.rail_collapsed("general", false));
    assert!(!state.rail_collapsed("archive", true));
    assert_eq!(state.store.rail.last, Some(14));
    assert!(state.resumable(14) && state.resumable(0));
    assert!(!state.resumable(23));
}

#[test]
fn replacing_archived_chat_in_shared_slot_preserves_the_dedicated_tab() {
    let mut b = Board::default();
    b.chat.store.threads = (1..=3)
        .map(|id| Thread {
            id,
            ..Default::default()
        })
        .collect();
    b.tabs.dedicated_chat(3, "Separate".into());
    b.tabs.chat(1, "Shared".into());
    b.chat.get_mut(1).unwrap().set_archived(true);
    b.replace_shared_chat(1);
    assert_eq!(b.tabs.chat_id(), Some(2));
    assert!(b.tabs.has_chat_tab(3));
    b.chat.get_mut(2).unwrap().set_archived(true);
    b.replace_shared_chat(2);
    assert_eq!(b.tabs.shared_chat_id(), Some(0));
    assert!(b.tabs.has_chat_tab(3));
}
