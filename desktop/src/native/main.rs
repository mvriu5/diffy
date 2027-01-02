#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[path = "../ai.rs"]
mod ai;
mod ambient;
#[path = "../api.rs"]
mod api;
#[cfg(any(windows, target_os = "macos"))]
mod background;
#[path = "../cache.rs"]
mod cache;
mod chat;
mod compose;
mod dashboard;
mod data;
mod details;
mod editors;
mod factory;
mod focus;
#[cfg(test)]
mod frames;
#[path = "../github.rs"]
mod github;
mod insights;
mod instance;
mod item_action;
mod login;
mod lookups;
mod markdown;
mod media;
mod notes;
mod notifications;
mod pagination;
mod palette;
mod panels;
mod parts;
mod pip;
mod pipeline;
mod placement;
mod portable;
mod preferences;
mod profile;
mod pulse;
mod pushes;
use pulse::Press;
mod settings;
mod settings_search;
mod tabs;
use tabs::{TabLink, TabMode};
mod textfield;
mod tips;
use tips::SideTip;
mod toasts;
mod ui;
mod updates;
use ui::*;
mod actions;
mod docker;
mod fields;
mod review;
mod sidebar;
mod sync;
mod workflows;
mod workspace;
use data::*;
use gpui::{
    App, Bounds, Div, FocusHandle, FontWeight, KeyDownEvent, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, img, prelude::*, px, size, svg,
};
use motion::FOLD_MS;
use serde_json::{Value as V, json};
use std::collections::BTreeMap;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
const SIDEBAR_WIDTH: f32 = 40.;
const CONTENT_INSET: f32 = 8.;
const CONTENT_BORDER: f32 = 1.;
const PAGE_TOP: f32 = 32.;
const PAGE_LEFT: f32 = 24.;
const PAGE_RIGHT: f32 = 38.;

impl Board {
    // Mirror the space above the message below it, including tabs and the page toolbar.
    fn empty_state(&self, window: &Window, gap: f32) -> Div {
        let top =
            self.tabs.height() + CONTENT_INSET + CONTENT_BORDER + PAGE_TOP + BUTTON_HEIGHT + gap;
        let offset = SIDEBAR_WIDTH + PAGE_LEFT - CONTENT_INSET - PAGE_RIGHT;
        col()
            .flex_none()
            .h((content_size(window).height - px(2. * top)).max(px(112.)))
            .pr(px(offset))
            .items_center()
            .justify_center()
    }
}

fn sidebar_icon(name: &str, color: u32) -> gpui::Svg {
    let path = match name {
        "home" => "M3 10 12 2.8 21 10v10a1 1 0 0 1-1 1h-5v-7H9v7H4a1 1 0 0 1-1-1Z",
        "docker" => {
            "M2 13h14q2 0 2-4 2 .5 2.5 3H23l-3.5 3Q17 21 10 21 3 21 2 13ZM4 13V9h12v4M8 13V5h4v8"
        }
        "settings" => {
            "M9.6 1.5h4.8l.7 2.7 2.2 1.3 2.7-.7 2.4 4.1-2 2v2.2l2 2-2.4 4.1-2.7-.7-2.2 1.3-.7 2.7H9.6l-.7-2.7-2.2-1.3-2.7.7-2.4-4.1 2-2v-2.2l-2-2L4 4.8l2.7.7 2.2-1.3Z M12 8a4 4 0 1 0 0 8 4 4 0 1 0 0-8Z"
        }
        _ => unreachable!("unknown sidebar icon"),
    };
    svg().size(px(18.)).flex_none().text_color(rgb(color)).data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" d="{path}"/></svg>"#).as_bytes())
}

fn icon(name: &str, color: u32) -> gpui::Svg {
    let path = match name {
        "factory" => r#"<path d="M1.5 14V2h3v6l5-3v3l5-3v9ZM4 11h1m2.5 0h1m2.5 0h1"/>"#,
        "alert" => r#"<circle cx="8" cy="8" r="6.25"/><path d="M8 4.5V9M8 11.5v.1"/>"#,
        "appearance" => {
            r#"<circle cx="8" cy="8" r="6.25"/><path d="M8 1.75a6.25 6.25 0 0 0 0 12.5Z" fill="black"/>"#
        }
        "spark" => {
            r#"<path d="M6 3Q6.5 8 11 9Q6.5 10 6 15Q5.5 10 1 9Q5.5 8 6 3ZM12 1v5M9.5 3.5h5"/>"#
        }
        "search" => r#"<circle cx="6.8" cy="6.8" r="4.9"/><path d="M10.5 10.5 14 14"/>"#,
        "command" => r#"<path d="m2 4 4 4-4 4M8 12h6"/>"#,
        "check" => r#"<path d="M2.5 8.5 6 12 13.5 4.5"/>"#,
        "clock" => r#"<circle cx="8" cy="8" r="6.25"/><path d="M8 4.5V8l2.5 1.5"/>"#,
        "minus" => r#"<path d="M3 8h10"/>"#,
        "folder" => {
            r#"<path d="M1.5 4a1.5 1.5 0 0 1 1.5-1.5h3l2 2h5A1.5 1.5 0 0 1 14.5 6v6a1.5 1.5 0 0 1-1.5 1.5H3A1.5 1.5 0 0 1 1.5 12Z"/>"#
        }
        "reply" => r#"<path d="M6 2.5 1.75 6.75 6 11M2 6.75h5.5c4.6 0 6.5 2.5 6.5 6.75"/>"#,
        "copy" => {
            r#"<rect x="5" y="5" width="9" height="9" rx="2"/><path d="M3 11H2V3q0-1 1-1h7v1"/>"#
        }
        "workflow" => r#"<circle cx="8" cy="8" r="6.25"/><path d="M6.5 5.5l4 2.5-4 2.5Z"/>"#,
        "release" => r#"<path d="M2.5 8.5l6-6h5v5l-6 6Z"/><circle cx="10.75" cy="5.25" r=".75"/>"#,
        "note" => r#"<path d="M3 1.5h7l3 3v10H3ZM9.5 2v3h3M6 8h4M6 11h3"/>"#,
        "discussion" => r#"<path d="M2.5 3.5h8v6h-5l-3 2.5Z M10.5 6h3v6l-2-1.5h-4.5"/>"#,
        "pencil" => {
            r#"<path d="M2 14l3.5-.8L14 4.7a1.2 1.2 0 0 0 0-1.7l-1-1a1.2 1.2 0 0 0-1.7 0l-8.5 8.5L2 14ZM10 3.5l2.5 2.5"/>"#
        }
        "trash" => {
            r#"<path d="M2 4h12M6 4V2h4v2M3.5 4l.7 9q0 1 1 1h5.6q1 0 1-1l.7-9M6.5 7v4M9.5 7v4"/>"#
        }
        "shield" => {
            r#"<path d="M8 1.5l5.5 2v4Q13.5 12 8 14.5 2.5 12 2.5 7.5v-4zM5.5 7.5l2 2 3-3.5"/>"#
        }
        "swap-panes" => r#"<path d="M1.5 8h13M5.5 4l-4 4 4 4M10.5 4l4 4-4 4"/>"#,
        "ungroup" => {
            r#"<path d="M7 4.5l2-2a3.18 3.18 0 0 1 4.5 4.5l-2 2M9 11.5l-2 2A3.18 3.18 0 0 1 2.5 9l2-2M1.5 4.5h2M4.5 1.5v2M12.5 11.5h2M11.5 12.5v2"/>"#
        }
        "microphone" => {
            r#"<rect x="5.5" y="1" width="5" height="9" rx="2.5"/><path d="M3 7a5 5 0 0 0 10 0M8 12v3M5.5 15h5"/>"#
        }
        "pause-agent" => r#"<path d="M5 3.5v9M11 3.5v9" stroke-width="3"/>"#,
        "resume-agent" => r#"<path d="M4.5 2.5 13 8l-8.5 5.5Z" fill="black"/>"#,
        "send" => r#"<path d="M8 14V2M2.5 7.5 8 2l5.5 5.5" stroke-width="2"/>"#,
        "review-tab" => {
            r#"<path d="M3 2h10q1.5 0 1.5 1.5v7Q14.5 12 13 12H7l-3.5 2.5V12H3q-1.5 0-1.5-1.5v-7Q1.5 2 3 2Z M6 5 4 7l2 2 M10 5l2 2-2 2"/>"#
        }
        "repo" => {
            r#"<rect x="2.5" y="1.5" width="11" height="13" rx="1.5"/><path d="M5.5 2v12M8 5h3"/>"#
        }
        "todo" => r#"<circle cx="8" cy="8" r="6.25"/>"#,
        "review-eye" => r#"<path d="M1 8Q8-3 15 8Q8 19 1 8Z"/><circle cx="8" cy="8" r="2"/>"#,
        "issue" => r#"<circle cx="8" cy="8" r="6.25"/><circle cx="8" cy="8" r="1" fill="black"/>"#,
        "pr" => {
            r#"<circle cx="4" cy="3" r="1.7"/><circle cx="4" cy="13" r="1.7"/><circle cx="12" cy="13" r="1.7"/><path d="M4 5v6M12 11V6q0-3-3-3H8m2-2L8 3l2 2"/>"#
        }
        "right" => r#"<path d="m6 4 4 4-4 4"/>"#,
        "arrow-up" => r#"<path d="M8 14V2M2.5 7.5 8 2l5.5 5.5"/>"#,
        "arrow-down" => r#"<path d="M8 2v12M2.5 8.5 8 14l5.5-5.5"/>"#,
        "arrow-left" => r#"<path d="M13.5 8h-11M7.5 3l-5 5 5 5"/>"#,
        "arrow-right" => r#"<path d="M2.5 8h11M8.5 3l5 5-5 5"/>"#,
        "open-external" => {
            r#"<path d="M9 2h5v5M14 2 7.5 8.5M6 3H3.5A1.5 1.5 0 0 0 2 4.5v8A1.5 1.5 0 0 0 3.5 14h8a1.5 1.5 0 0 0 1.5-1.5V10"/>"#
        }
        "down" => r#"<path d="m4 6 4 4 4-4"/>"#,
        "left" => r#"<path d="m10 4-4 4 4 4"/>"#,
        "close" => r#"<path d="M4 4l8 8m0-8-8 8"/>"#,
        "pin" => r#"<path d="m8 2 6 6M9 3 5 7l-3 1 6 6 1-3 4-4M2 14l3-3"/>"#,
        "paperclip" => {
            r#"<path d="m13.5 7.5-6 6a3.75 3.75 0 0 1-5.3-5.3l6.3-6.3a2.5 2.5 0 0 1 3.54 3.54l-6.3 6.3a1.25 1.25 0 0 1-1.77-1.77l5.8-5.8"/>"#
        }
        "unlink" => {
            r#"<path d="M9 3.5l.8-.8a2.5 2.5 0 0 1 3.54 3.54l-.8.8M7 12.5l-.8.8a2.5 2.5 0 0 1-3.54-3.54l.8-.8M5 1.5v3H2M11 14.5v-3h3"/>"#
        }
        "plus" => r#"<path d="M2 8h12M8 2v12"/>"#,
        "refresh" => r#"<path d="M14 8a6 6 0 1 1-2-4l1 1M13 1v4H9"/>"#,
        "package" => {
            r#"<path d="M8 1.75 13.75 5v6L8 14.25 2.25 11V5Z M2.25 5 8 8.25 13.75 5 M8 8.25v6 M5.1 3.4l5.8 3.25"/>"#
        }
        "branch" => {
            r#"<circle cx="4.5" cy="3.5" r="1.75"/><circle cx="4.5" cy="12.5" r="1.75"/><circle cx="11.5" cy="5" r="1.75"/><path d="M4.5 5.25v5.5M11.5 6.75c0 3-7 2-7 4"/>"#
        }
        "archive" => {
            r#"<rect x="1.5" y="2" width="13" height="3" rx="0.75"/><path d="M2.5 5V13q0 1 1 1h9q1 0 1-1V5M6 8h4"/>"#
        }
        "chat-list" => {
            r#"<rect x="1.5" y="2.5" width="13" height="11" rx="2"/><path d="M6 3v10"/>"#
        }
        "inspector" => {
            r#"<rect x="1.5" y="2.5" width="13" height="11" rx="2"/><path d="M10 3v10"/>"#
        }
        "commit" => r#"<circle cx="8" cy="8" r="2.75"/><path d="M1.5 8h3.75M10.75 8h3.75"/>"#,
        "open" => {
            r#"<path d="M9.5 2.5h4v4M13.5 2.5 7.5 8.5M12 9.5v3q0 1-1 1H3.5q-1 0-1-1V5q0-1 1-1h3"/>"#
        }
        "blocked" => r#"<circle cx="8" cy="8" r="6.25"/><path d="M3.6 12.4l8.8-8.8"/>"#,
        "bell" => r#"<path d="M2 12h12l-1.6-3V6a4.4 4.4 0 0 0-8.8 0v3zM6.5 14q1.5 2 3 0"/>"#,
        _ => r#"<circle cx="8" cy="8" r="6.7"/><path d="M6 6a2 2 0 1 1 3 2l-1 1v.5M8 12v.1"/>"#,
    };
    let n = if matches!(name, "right" | "down" | "left") {
        12.
    } else {
        16.
    };
    svg().size(px(n)).flex_none().text_color(rgb(color)).data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" stroke="black" stroke-width="1.35" fill="none" stroke-linecap="round" stroke-linejoin="round">{path}</svg>"#).as_bytes())
}

type Act = std::rc::Rc<dyn Fn(&mut Board, &mut Context<Board>)>;
#[derive(Default)]
struct Nav {
    menu: String,
    index: Option<usize>,
    picks: Vec<Act>,
    drawn: Vec<Act>,
    list: Option<(usize, panels::Choose)>,
    scroll: gpui::UniformListScrollHandle,
}

/// The app's text fields; each mirrors one string of the board's state.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Field {
    Palette,
    Title,
    Body,
    Comment,
    Summary,
    AgentSummary,
    Note,
    Blocker,
    IssueBlocker,
    ReviewerSearch,
    Prompt,
    ChatSearch,
    RailProjectName,
    FindTurn,
    CardValue,
    ChatTitle,
    GitMessage,
    CommitMessage,
    BaseBranch,
    RepoName,
    DockerImage,
    DockerFilter,
    HatchName,
    HatchPath,
    NotesSearch,
    SettingsSearch,
    DiffSearch,
}
const FIELDS: [(Field, &str, bool); 27] = [
    (Field::SettingsSearch, "Search settings", false),
    (Field::Palette, "Search work or type > for commands", false),
    (
        Field::Prompt,
        "Ask about your work...  @ to attach context",
        true,
    ),
    (Field::ChatTitle, "Chat name", false),
    (Field::FindTurn, "Search messages, code and tools", false),
    (Field::CardValue, "Enter value", false),
    (Field::ChatSearch, "Search...", false),
    (Field::RailProjectName, "Project name", false),
    (Field::GitMessage, "Pull request title", false),
    (Field::CommitMessage, "Write a commit message…", true),
    (
        Field::BaseBranch,
        "Base branch (default: origin/HEAD)",
        false,
    ),
    (Field::RepoName, "owner/repository", false),
    (Field::DockerImage, "Image name and tag", false),
    (Field::HatchName, "New network or volume name", false),
    (
        Field::HatchPath,
        "Directory inside container, e.g. /app",
        false,
    ),
    (
        Field::DockerFilter,
        "Filter by name, image or project",
        false,
    ),
    (Field::NotesSearch, "Search titles and notes…", false),
    (Field::DiffSearch, "Search in the diff…", false),
    (Field::Title, "Title", false),
    (Field::Body, "Description · Markdown", true),
    (Field::Comment, "Write a comment … · Markdown", true),
    (Field::AgentSummary, "Review summary · Markdown", true),
    (Field::Summary, "Summary (optional) · Markdown", true),
    (Field::Note, "Write a comment …", true),
    (
        Field::Blocker,
        "Search issues or enter owner/repo#12",
        false,
    ),
    (Field::ReviewerSearch, "Search GitHub username…", false),
    (Field::IssueBlocker, "Search issues in all repos …", false),
];

type DashboardRows = Vec<(String, Arc<V>)>;
#[derive(Default)]
struct Board {
    navigation: sidebar::Indicator,
    parts: Option<parts::Parts>,
    #[cfg(any(windows, target_os = "macos"))]
    backgrounded: bool,
    #[cfg(any(windows, target_os = "macos"))]
    tray: Option<tray_icon::TrayIcon>,
    #[cfg(windows)]
    browsers: chat::browser::Browsers,
    palette: palette::State,
    notes: notes::State,
    life: pip::life::Life,
    pulse: pulse::Pulse,
    chat: chat::State,
    factory: factory::State,
    docker: docker::State,
    tabs: tabs::Tabs,
    lookups: lookups::Lookups,
    meta_generation: usize,
    insights: insights::State,
    preference_changed: Option<(String, std::time::Instant)>,
    preferences: preferences::Preferences,
    accent: settings::Accent,
    fields: HashMap<Field, gpui::Entity<textfield::TextField>>,
    autofocus: Option<Field>,
    scratch: String,
    /// The menu that a click outside just closed, so the same click does not reopen it.
    closed: Option<(String, std::time::Instant)>,
    /// The panel that was open last frame, and one that is fading out.
    last_panel: String,
    /// Measured heights of foldable sections, and the ones closing right now.
    heights: std::rc::Rc<std::cell::RefCell<HashMap<String, f32>>>,
    folding: HashMap<String, std::time::Instant>,
    /// Keyboard choice in the open menu: the options drawn last frame and the highlighted one.
    nav: std::cell::RefCell<Nav>,
    pending_pulls: PendingPulls,
    push_generation: usize,
    push_scan: Arc<()>,
    pushes: Vec<pushes::Push>,
    /// Text selected with the mouse in a comment or description.
    text_sel: Option<markdown::Selection>,
    /// Issue dialog: stay open for the next issue after creating one.
    create_more: bool,
    create_more_changed: Option<std::time::Instant>,
    /// Reviews asked for again ("item id:login"), so the button shows it at once.
    rerequested: HashSet<String>,
    dismissed_pushes: HashSet<String>,
    /// Keyboard cursor in the todo list: the rows drawn (in order), where they were, and the chosen one.
    rows: std::cell::RefCell<DashboardRows>,
    row_bounds: std::rc::Rc<std::cell::RefCell<HashMap<String, Bounds<gpui::Pixels>>>>,
    /// Scroll offset of the list when `row_bounds` was measured.
    row_offset: std::rc::Rc<std::cell::Cell<gpui::Pixels>>,
    cursor: Option<String>,
    center_until: Option<std::time::Instant>,
    leaving: Option<(String, std::time::Instant)>,
    hover: ambient::Hover,
    comment: details::Comment,
    item_action: item_action::Action,
    open_row: Option<String>,
    hover_task: Option<gpui::Task<()>>,
    tip_hover: Option<(String, gpui::Task<()>)>,
    active_tip: Option<(String, Option<gpui::AnyView>)>,
    page_scroll: [std::rc::Rc<std::cell::Cell<workspace::ScrollFade>>; 7],
    unread: Option<HashMap<String, String>>,
    bell_time: Option<std::time::Instant>,
    notification_request: usize,
    api: Option<Arc<api::Backend>>,
    data: Arc<Overview>,
    runs: Vec<V>,
    busy: bool,
    auth_code: Option<String>,
    signed_out: bool,
    feed: actions::Feed,
    polling: sync::Polling,
    access: login::Access,
    dashboard: dashboard::Cache,
    settings_pending: bool,
    settings_tab: settings::Tab,
    settings_loaded: bool,
    settings_search: settings_search::State,
    toasts: toasts::State,
    placement: placement::State,
    usage: HashMap<String, Result<ai::usage::Usage>>,
    media: media::State,
    usage_request: usize,
    usage_loading: HashSet<String>,
    saved: bool,
    scroll: [gpui::ScrollHandle; 7],
    error: Option<&'static str>,
    cleanup_alert: Option<(&'static str, gpui::Task<()>)>,
    tab: usize,
    filter: usize,
    compact: bool,
    collapsed: HashSet<String>,
    expanded: HashSet<String>,
    details: HashMap<String, details::Detail>,
    row_menu: Option<(Arc<V>, gpui::Point<gpui::Pixels>)>,
    item_menu: Option<String>,
    panel: String,
    profile: profile::State,
    panel_data: V,
    choices: panels::Choices,
    panel_error: Option<&'static str>,
    request_id: usize,
    jobs: workflows::Jobs,
    notifications: notifications::Menu,
    updates: updates::Updates,
    copied: Option<(String, usize)>,
    copy_seq: usize,
    form: compose::Compose,
    edits: editors::Edits,
    settings: V,
    provider: String,
    model: String,
    options_open: bool,
    models_scroll: gpui::ScrollHandle,
    focus: Option<FocusHandle>,
    avatars: HashMap<String, Arc<gpui::Image>>,
    pending_avatars: HashSet<String>,
}
fn tooltip_panel() -> Div {
    col()
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(CONTROL_LINE))
        .rounded(px(BUTTON_RADIUS))
        .shadow_md()
        .font_family("Geist")
        .line_height(px(20.))
        .px(px(10.))
        .py(px(4.))
}
fn tooltip_label(title: impl Into<gpui::SharedString>, color: u32) -> Div {
    tooltip_panel().child(label(title, color, 13.).line_height(px(20.)))
}
fn keycap(key: &'static str) -> Div {
    label(key, MUTED, 11.)
        .flex_none()
        .line_height(px(17.))
        .min_w(px(19.))
        .text_center()
        .bg(rgb(BG))
        .border_1()
        .border_color(rgb(CONTROL_LINE))
        .rounded(px(SMALL_RADIUS))
        .px(px(5.))
}
fn shortcut_tip(title: &'static str, key: &'static str) -> Div {
    tooltip_panel().child(
        row()
            .gap(px(12.))
            .child(label(title, FG, CONTROL))
            .child(keycap(key)),
    )
}
struct ReviewTip(String, String, u32);
impl Render for ReviewTip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let width = (f32::from(size.width) - 36.).min(420.);
        let height = (f32::from(size.height) * 0.45).min(380.);
        if self.1.is_empty() {
            return tooltip_panel().max_w(px(width)).child(
                label(self.0.clone(), self.2, 13.)
                    .whitespace_normal()
                    .line_height(px(20.)),
            );
        }
        let panel = tooltip_panel().gap(px(7.)).w(px(width)).child(
            label(self.0.clone(), self.2, 13.)
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_normal()
                .line_height(px(19.)),
        );
        let loading = self.1.strip_suffix("Loading …");
        let body = loading.unwrap_or(&self.1).trim_end();
        panel.child(
            col()
                .w_full()
                .id("tip-content")
                .max_h(px(height))
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .flex_none()
                        .whitespace_normal()
                        .line_height(px(19.))
                        .text_size(px(13.))
                        .text_color(rgb(FG))
                        .child(body.to_owned()),
                )
                .when(loading.is_some(), |el| el.child(loading_lines(2))),
        )
    }
}
fn review_problem(review: &V) -> String {
    let mut parts = vec![text(review, "body").trim().to_owned()];
    for c in nodes(&review["comments"]["nodes"]) {
        if !text(c, "body").trim().is_empty() {
            parts.push(format!("{} — {}", text(c, "path"), text(c, "body").trim()));
        }
    }
    let message = parts.join("\n").trim().to_owned();
    if message.is_empty() {
        return "No comment left.".into();
    }
    message
}
#[test]
fn review_tip_includes_inline_feedback() {
    let long = "ü".repeat(900);
    assert_eq!(review_problem(&json!({"body":long})), long);
    let review = json!({"body":"Please change","comments":{"nodes":[{"path":"lib.rs","body":"Handle errors"}]}});
    assert_eq!(
        review_problem(&review),
        "Please change\nlib.rs — Handle errors"
    );
    assert_eq!(review_problem(&V::Null), "No comment left.");
}
fn avatar_url(user: &V) -> &str {
    text(user, "avatarUrl")
}
fn avatar_urls(data: &Overview, mut known: HashSet<String>) -> Vec<String> {
    let mut urls = Vec::new();
    let mut add = |user: &V| {
        let url = avatar_url(user);
        if !url.is_empty() && known.insert(url.to_owned()) {
            urls.push(url.to_owned());
        }
    };
    add(&data.viewer);
    for v in data.reviews.iter().chain(&data.assigned) {
        for r in nodes(&v["reviewRequests"]["nodes"]) {
            add(&r["requestedReviewer"]);
        }
        for r in nodes(&v["latestOpinionatedReviews"]["nodes"]) {
            add(&r["author"]);
        }
    }
    for v in data.reviews.iter().chain(&data.assigned) {
        add(&v["author"]);
        for r in nodes(&v["assignees"]["nodes"]) {
            add(r);
        }
    }
    urls
}
fn avatar_image(bytes: Vec<u8>) -> Arc<gpui::Image> {
    let format = if bytes.starts_with(&[137, 80, 78, 71]) {
        gpui::ImageFormat::Png
    } else {
        gpui::ImageFormat::Jpeg
    };
    Arc::new(gpui::Image::from_bytes(format, bytes))
}

fn cached_viewer_avatar(api: &api::Backend, data: &Overview) -> Option<(String, Arc<gpui::Image>)> {
    let url = avatar_url(&data.viewer);
    let bytes = api.cache.as_ref()?.viewer_avatar(url)?;
    Some((url.to_owned(), avatar_image(bytes)))
}

// Reserve only the current batch so a visible comment can jump ahead of queued avatars.
impl Board {
    fn reserve_avatars(&mut self, urls: &[String]) -> Vec<String> {
        urls.iter()
            .filter(|url| url.starts_with("https://avatars.githubusercontent.com/"))
            .filter(|url| !self.avatars.contains_key(*url))
            .filter(|url| self.pending_avatars.insert((*url).clone()))
            .cloned()
            .collect()
    }
}

async fn avatar_batch(
    board: &gpui::WeakEntity<Board>,
    cx: &mut gpui::AsyncApp,
    api: &Arc<api::Backend>,
    urls: &[String],
) -> bool {
    let current = |b: &Board| b.api.as_ref().is_some_and(|owner| Arc::ptr_eq(owner, api));
    let Ok(Some(batch)) = board.update(cx, |b, _| current(b).then(|| b.reserve_avatars(urls)))
    else {
        return false;
    };
    if batch.is_empty() {
        return true;
    }
    let owner = api.clone();
    let (batch, images) = cx
        .background_spawn(async move {
            let images = load_avatars(&owner, &batch);
            (batch, images)
        })
        .await;
    board
        .update(cx, |b, cx| {
            if !current(b) {
                return false;
            }
            for url in batch {
                b.pending_avatars.remove(&url);
            }
            if !images.is_empty() {
                b.avatars.extend(images);
                cx.notify();
            }
            true
        })
        .unwrap_or(false)
}

#[test]
fn avatar_batches_skip_duplicates_cached_and_external_urls() {
    let mut board = Board::default();
    let url = "https://avatars.githubusercontent.com/u/123".to_owned();
    let urls = vec![
        url.clone(),
        url.clone(),
        "https://example.com/avatar".into(),
    ];
    assert_eq!(board.reserve_avatars(&urls), vec![url.clone()]);
    assert!(board.reserve_avatars(&urls).is_empty());
    board.pending_avatars.remove(&url);
    assert_eq!(board.reserve_avatars(&urls), vec![url.clone()]);
    board.pending_avatars.clear();
    board.avatars.insert(url, avatar_image(vec![]));
    assert!(board.reserve_avatars(&urls).is_empty());
}

fn load_avatars(api: &api::Backend, urls: &[String]) -> HashMap<String, Arc<gpui::Image>> {
    let queue = std::sync::Mutex::new(urls.iter().map(String::as_str));
    let count = urls.len().min(4);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..count)
            .map(|_| {
                scope.spawn(|| {
                    let mut images = vec![];
                    loop {
                        let Some(url) = queue.lock().unwrap().next() else {
                            break;
                        };
                        let Some(bytes) = api.avatar(url) else {
                            continue;
                        };
                        images.push((url.to_owned(), avatar_image(bytes)));
                    }
                    images
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|job| job.join().unwrap_or_default())
            .collect()
    })
}
impl Board {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::watch_schedules(cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let config = portable::load();
        let accent = settings::Accent::named(&config.accent);
        let session = github::Session::load();
        pip::set_window_icon(window, accent);
        let mut board = Self {
            accent,
            preferences: config.preferences.normalized(),
            signed_out: session != github::Session::Connected,
            focus: Some(focus),
            ..Default::default()
        };
        cx.observe_window_appearance(window, |board, _, cx| {
            if board.preferences.theme == Theme::System {
                cx.notify()
            }
        })
        .detach();
        #[cfg(any(windows, target_os = "macos"))]
        board.install_tray(window, cx);
        board.watch_instance(window, cx);
        board.watch_placement(window, cx);
        board.watch_toasts(window, cx);
        board.schedule_updates(cx);
        board.init_fields(cx);
        if session == github::Session::Local {
            board.api = Some(Arc::new(api::Backend::local()));
            Arc::make_mut(&mut board.data).viewer =
                json!({"login":"local", "name":"Local profile"});
            board.tab = 4;
            board.restore_tabs(cx);
            if board.tab == 4 || board.tabs.chat_id().is_some() {
                board.autofocus = Some(Field::Prompt);
            }
        } else {
            board.refresh(cx);
        }
        // Give the first frame and GitHub authentication priority over auxiliary services.
        cx.on_next_frame(window, |board, _, cx| {
            board.init_usage(cx);
            board.watch_docker(cx);
        });
        let owner = cx.weak_entity();
        window.on_window_should_close(cx, move |_window, cx| {
            owner
                .update(cx, |b, cx| {
                    if b.tabs.reviews().any(|r| r.sending) {
                        b.error = Some("Wait for the review to finish sending before closing.");
                        cx.notify();
                        return false;
                    }
                    if b.notes.flush() && b.chat.flush() && b.tabs.save(b.tab).is_ok() {
                        #[cfg(any(windows, target_os = "macos"))]
                        if b.chat.has_running_session() || b.keep_in_tray() {
                            b.run_in_background(_window, cx);
                            return false;
                        }
                        #[cfg(windows)]
                        pip::taskbar::clear(_window);
                        return true;
                    }
                    b.error =
                        Some("Could not save notes, chats or review drafts. Retry before closing.");
                    cx.notify();
                    false
                })
                .unwrap_or(true)
        });
        board.watch_chat_input(window, cx);
        board.start_polling(window, cx);
        board
    }
    fn local_profile(&self) -> bool {
        self.api.as_ref().is_some_and(|api| api.is_local())
    }
    fn login(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (sender, receiver) = async_channel::bounded(1);
        let reconnect = self.signed_out;
        // gh still hands out a revoked token, so it has to be replaced.
        let expired = self.access.expired;
        let task = cx.background_spawn(async move {
            if expired || github::token()?.is_none() {
                github::login(sender)?;
            }
            if reconnect {
                github::Session::Connected.save()?;
            }
            Ok::<_, &'static str>(())
        });
        cx.spawn(async move |this, cx| {
            if let Ok(code) = receiver.recv().await {
                let _ = this.update(cx, |b, cx| {
                    b.auth_code = Some(code);
                    cx.notify()
                });
            }
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.auth_code = None;
                b.busy = false;
                match result {
                    Ok(()) => {
                        b.signed_out = false;
                        b.access = Default::default();
                        b.refresh(cx)
                    }
                    Err(e) => b.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn avatar(&self, user: &V) -> Div {
        let mut view = row()
            .size(px(20.))
            .flex_none()
            .rounded_full()
            .overflow_hidden()
            .bg(rgb(LINE));
        if let Some(image) = self.avatars.get(avatar_url(user)) {
            view = view.child(img(image.clone()).size_full().rounded_full())
        } else if let Some(initial) = text(user, "login").chars().next() {
            view = view
                .justify_center()
                .child(label(initial.to_uppercase().to_string(), FG, 11.))
        }
        view
    }
    fn next_review(&self) -> Option<&V> {
        self.data.reviews.iter().map(Arc::as_ref).min_by(|a, b| {
            (a["isDraft"] == true)
                .cmp(&(b["isDraft"] == true))
                .then_with(|| text(b, "updatedAt").cmp(text(a, "updatedAt")))
        })
    }
    fn link(&self, title: &str, url: &str, id: usize) -> impl IntoElement + use<> {
        let url = url.to_owned();
        label(title.to_owned(), MUTED, 13.)
            .id(("link", id))
            .cursor_pointer()
            .hover(|s| s.text_color(rgb(FG)))
            .on_click(move |_, _, cx| cx.open_url(&url))
    }
    fn action(&mut self, name: &str, cx: &mut Context<Self>) {
        match name {
            "refresh" => self.manual_refresh(cx),
            "left" => {
                let idx = self.tabs.review().file.saturating_sub(1);
                self.tabs.review_mut().change_file(idx)
            }
            "right" => {
                let r = self.tabs.review_mut();
                r.change_file((r.file + 1).min(r.files.len().saturating_sub(1)))
            }
            "close" => {
                if self.form.busy || self.tabs.review().sending || self.item_action.busy {
                    return;
                }
                self.panel.clear()
            }
            "plus" => {
                self.form = Default::default();
                self.options_open = false;
                self.autofocus = Some(Field::Title);
                self.load_panel("issue", "/user/repos?sort=pushed".into(), None, cx)
            }
            "help" => self.load_panel(
                "help",
                "/graphql".into(),
                Some(json!({"query":"query {rateLimit {remaining limit resetAt}}"})),
                cx,
            ),
            "settings" => {
                self.panel = name.into();
                self.options_open = false;
                self.settings_loaded = false;
                self.settings_tab = settings::Tab::Appearance;
                self.settings_search = Default::default();
                self.autofocus = Some(Field::SettingsSearch);
                self.check_disk(false, cx);
            }
            _ => self.panel = name.into(),
        }
        cx.notify()
    }
    fn setting_request(&mut self, req: V, cx: &mut Context<Self>) {
        if self.settings_pending {
            return;
        }
        let saving = req["action"] == "save";
        self.settings_pending = true;
        self.saved = false;
        self.error = None;
        cx.notify();
        let task = cx.background_spawn(async move {
            #[cfg(windows)]
            if req["action"] == "install-claude" {
                return ai::install_claude().map(|_| json!({"claudeInstalled":true}));
            }
            if req["action"] == "install-grok" {
                return ai::grok::install().map(|_| json!({"grokInstalled":true}));
            }
            ai::handle(&req.to_string())
                .and_then(|s| serde_json::from_str::<V>(&s).map_err(|_| "Settings not available."))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.settings_pending = false;
                b.saved = saving && result.is_ok();
                match result {
                    Ok(v) if v.is_array() => b.settings["options"]["claude"] = v,
                    Ok(v) if v.get("active").is_some() => {
                        if b.provider.is_empty() {
                            b.provider = v["active"].as_str().unwrap_or("codex").into();
                        }
                        b.settings = v;
                        b.load_usage(cx);
                        b.select_model(cx)
                    }
                    Ok(v) if v["grokInstalled"] == true => {
                        b.settings["grokInstalled"] = json!(true);
                    }
                    Ok(v) if v["claudeInstalled"] == true => {
                        b.settings["claudeInstalled"] = json!(true);
                    }
                    Ok(_) => {}
                    Err(ai::CLAUDE_MISSING) => b.settings["claudeInstalled"] = json!(false),
                    Err(e) => b.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn select_model(&mut self, cx: &mut Context<Self>) {
        self.model = text(&self.settings["models"], &self.provider).into();
        if (self.provider == "claude" || self.connected("claude"))
            && self.settings["claudeInstalled"] != false
            && self.settings["options"]["claude"].is_null()
        {
            self.setting_request(json!({"action":"claudemodels"}), cx)
        }
    }
    fn overlay(&self, viewport: gpui::Size<gpui::Pixels>, cx: &mut Context<Self>) -> Div {
        if self.panel == "docker" {
            return self.docker_confirm(cx);
        }
        if self.panel == "palette" {
            return self.palette_panel(viewport, cx);
        }
        if self.panel == "insight" {
            return self.insight_drawer(cx);
        }
        if self.panel == "full-access" {
            return self.full_access_panel(cx);
        }
        if self.panel == "rename-chat" {
            return self.rename_chat_panel(cx);
        }
        if self.panel == "delete-chat" {
            return self.delete_chat_panel(cx);
        }
        if self.panel == "item-action" {
            return self.item_action_panel(cx);
        }
        if self.panel == "comment" {
            return self.comment_panel(cx);
        }
        if matches!(self.panel.as_str(), "issue" | "pr") {
            return self.compose(cx);
        }
        if self.panel == "finish" {
            return self.finish_panel(viewport, cx);
        }
        if self.panel != "settings" {
            return self.info(cx);
        }

        self.settings_drawer(viewport.width, cx)
    }
    /// Registers an option of the open menu; true when the arrow keys highlight it.
    fn nav_pick(&self, act: Act) -> bool {
        let mut nav = self.nav.borrow_mut();
        nav.picks.push(act);
        nav.index == Some(nav.picks.len() - 1)
    }
    fn open_menu(&self) -> String {
        let editor = self
            .edits
            .open
            .as_ref()
            .map(|e| format!("{}{}", e.row, e.kind as u8))
            .unwrap_or_default();
        if !matches!(self.panel.as_str(), "issue" | "pr" | "") {
            return String::new();
        }
        format!("{}|{}|{editor}", self.form.menu, self.options_open)
    }
    /// Up, down and enter in an open menu.
    fn nav_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let (len, index) = {
            let nav = self.nav.borrow();
            let len = nav.list.as_ref().map_or(nav.drawn.len(), |(n, _)| *n);
            (len, nav.index.filter(|i| *i < len))
        };
        if len == 0 {
            return false;
        }
        match key {
            "down" => self.nav.borrow_mut().index = Some(index.map_or(0, |i| (i + 1).min(len - 1))),
            "up" => self.nav.borrow_mut().index = Some(index.map_or(0, |i| i.saturating_sub(1))),
            "enter" => {
                let Some(i) = index else { return false };
                let choose = self.nav.borrow().list.clone();
                if let Some((_, choose)) = choose {
                    choose(i, self, cx);
                    cx.notify();
                    return true;
                }
                let act = self.nav.borrow().drawn.get(i).cloned();
                if let Some(act) = act {
                    act(self, cx)
                }
            }
            _ => return false,
        }
        let nav = self.nav.borrow();
        if nav.list.is_some()
            && let Some(i) = nav.index
        {
            nav.scroll.scroll_to_item(i, gpui::ScrollStrategy::Nearest);
        }
        cx.notify();
        true
    }
    /// Keeps the chosen row in the middle of the page while it moves.
    fn follow_cursor(&mut self, window: &mut Window) {
        let Some(until) = self.center_until else {
            return;
        };
        if std::time::Instant::now() > until {
            self.center_until = None;
            return;
        }
        window.request_animation_frame();
        let Some(id) = &self.cursor else { return };
        let Some(row) = self.row_bounds.borrow().get(id).copied() else {
            return;
        };
        let scroll = &self.scroll[self.tab];
        let view = scroll.bounds();
        let delta = f32::from(row.center().y) - f32::from(view.center().y);
        let offset = scroll.offset();
        let max = f32::from(scroll.max_offset().y);
        let target = (f32::from(offset.y) - delta).clamp(-max, 0.);
        let next = f32::from(offset.y) + (target - f32::from(offset.y)) * 0.35;
        scroll.set_offset(gpui::point(offset.x, px(next)));
    }
    /// Arrow keys, enter and "o" in the todo list.
    fn list_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let guard = self.rows.borrow();
        let rows = &*guard;
        if rows.is_empty() {
            return false;
        }
        let at = self
            .cursor
            .as_ref()
            .and_then(|c| rows.iter().position(|(id, _)| id == c));
        match key {
            "down" | "up" => {
                let next = match (at, key) {
                    (None, _) => 0,
                    (Some(i), "down") => (i + 1).min(rows.len() - 1),
                    (Some(i), _) => i.saturating_sub(1),
                };
                let id = rows[next].0.clone();
                drop(guard);
                if Some(next) != at
                    && let Some(open) = self.open_row.take()
                {
                    self.fold(&open, cx)
                }
                self.cursor = Some(id);
                self.center_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(450));
            }
            "enter" => {
                let Some(i) = at else { return false };
                let (id, item) = rows[i].clone();
                drop(guard);
                if self.open_row.as_ref() == Some(&id) {
                    self.open_row = None;
                    self.fold(&id, cx)
                } else {
                    if let Some(previous) = self.open_row.take() {
                        self.fold(&previous, cx)
                    }
                    self.open_row = Some(id);
                    self.load_detail(&item, cx)
                }
                self.center_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(450));
            }
            "o" => {
                let Some(i) = at else { return false };
                let item = rows[i].1.clone();
                drop(guard);
                self.open_item(&item, TabMode::Foreground, cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    fn note_closed(&mut self, key: String) {
        self.closed = Some((key, std::time::Instant::now()))
    }
    fn just_closed(&mut self, key: &str) -> bool {
        let hit = self
            .closed
            .as_ref()
            .is_some_and(|(k, t)| k == key && t.elapsed().as_millis() < 700);
        if hit {
            self.closed = None
        }
        hit
    }
    fn input(&self, field: Field) -> gpui::Entity<textfield::TextField> {
        self.fields[&field].clone()
    }
    /// The text field that has the focus, if it is on screen.
    fn field_focused(&self, window: &Window, cx: &App) -> Option<Field> {
        if !self
            .focus
            .as_ref()
            .is_some_and(|f| f.contains_focused(window, cx))
        {
            return None;
        }
        self.fields
            .iter()
            .find(|(_, e)| e.read(cx).focus_handle().is_focused(window))
            .map(|(f, _)| *f)
    }
    /// Brings the text fields in line with the state and moves the focus where it belongs.
    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (field, _, _) in FIELDS {
            let want = self.slot(field).clone();
            let disabled = match field {
                Field::Title | Field::Body => self.form.busy,
                Field::Comment => self.comment.posting,
                Field::AgentSummary => self.chat_mut().review_locked(),
                Field::Summary => self.tabs.review().sending,
                _ => false,
            };
            let entity = self.fields[&field].clone();
            let (text, was) = {
                let t = entity.read(cx);
                (t.text() != want, t.disabled)
            };
            if text || was != disabled {
                entity.update(cx, |t, cx| {
                    t.disabled = disabled;
                    t.set_text(&want, cx)
                })
            }
        }
        if self.apply_focus(window, cx) {
        } else if let Some(field) = self.autofocus.take() {
            let handle = self.fields[&field].read(cx).focus_handle().clone();
            handle.focus(window, cx)
        } else if let Some(f) = &self.focus
            && !f.contains_focused(window, cx)
        {
            // Nothing focused, or a field that is no longer shown: back to the board.
            f.focus(window, cx)
        }
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.flow_key(&e.keystroke, window, cx) {
            return;
        }
        if self.row_menu.take().is_some() || self.tabs.menu_position.take().is_some() {
            cx.notify();
            if e.keystroke.key == "escape" {
                cx.stop_propagation();
                return;
            }
        }
        if (self.item_menu.is_some() || self.feed.menu)
            && matches!(
                e.keystroke.key.as_str(),
                "escape" | "tab" | "w" | "k" | "left" | "right"
            )
        {
            self.item_menu = None;
            self.feed.menu = false;
            cx.notify();
            if e.keystroke.key == "escape" {
                cx.stop_propagation();
                return;
            }
        }
        if self.notifications.open && e.keystroke.key == "escape" {
            self.close_notifications(cx);
            cx.stop_propagation();
            return;
        }
        if self.media.viewer.is_some() {
            self.image_key(&e.keystroke.key, cx);
            cx.stop_propagation();
            return;
        }
        let k = &e.keystroke;
        if self.panel.is_empty()
            && k.key == "e"
            && k.modifiers.shift
            && (k.modifiers.control || k.modifiers.platform)
        {
            let selected = self
                .note_selection(cx)
                .or_else(|| {
                    let field = self.fields.get(&self.field_focused(window, cx)?)?.read(cx);
                    Some(field.text().get(field.selection()?)?.to_owned())
                })
                .or_else(|| self.text_sel.as_ref().map(|s| s.text()));
            if let Some(text) = selected {
                self.explain(text, cx);
                cx.stop_propagation();
                return;
            }
        }
        if self.panel.is_empty() && self.note_key(e, window, cx) {
            return;
        }
        if self.palette_key(&e.keystroke, content_size(window).height, cx) {
            return;
        }
        if self.review_key(e, window, cx) {
            return;
        }
        let typing = self.field_focused(window, cx);
        let k = &e.keystroke;
        if self.chat_rail_key(k, typing, cx) || self.chat_find_key(k, typing, cx) {
            return;
        }
        if self.settings_search_key(k, typing == Some(Field::SettingsSearch), cx) {
            return;
        }

        if typing.is_none()
            && k.key == "c"
            && (k.modifiers.control || k.modifiers.platform)
            && let Some(s) = &self.text_sel
        {
            let text = s.text();
            if !text.is_empty() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.pulse.confirm("Copied");
                cx.notify();
                return;
            }
        }
        if k.key == "escape" && self.dismiss_chat_popup(cx) {
            cx.stop_propagation();
            return;
        }
        if typing == Some(Field::Prompt)
            && self.panel.is_empty()
            && k.key == "enter"
            && (k.modifiers.control || k.modifiers.platform)
        {
            self.send_chat(cx);
            cx.stop_propagation();
            return;
        }
        if typing.is_none() && self.panel.is_empty() && self.edits.open.is_none() {
            if self.tab_key(k, cx) {
                cx.stop_propagation();
                return;
            }
            if e.keystroke.key == "tab" {
                if e.keystroke.modifiers.shift {
                    window.focus_prev(cx)
                } else {
                    window.focus_next(cx)
                }
                cx.stop_propagation();
                return;
            }
            // GPUI activates the focused button on key-up. Avoid opening a list row as well.
            if self
                .focus
                .as_ref()
                .is_some_and(|root| !root.is_focused(window))
            {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    return;
                }
                if matches!(e.keystroke.key.as_str(), "up" | "down" | "escape")
                    && let Some(root) = &self.focus
                {
                    root.focus(window, cx);
                }
            }
        }
        if self.api.is_none() {
            if e.keystroke.key == "enter" && self.auth_code.is_none() {
                self.login(cx)
            }
            return;
        }
        if !matches!(
            typing,
            Some(
                Field::Body
                    | Field::Comment
                    | Field::Note
                    | Field::Summary
                    | Field::AgentSummary
                    | Field::Prompt
                    | Field::ChatTitle
                    | Field::ChatSearch
                    | Field::RailProjectName
                    | Field::FindTurn
                    | Field::CardValue
                    | Field::CommitMessage
                    | Field::GitMessage
                    | Field::BaseBranch
                    | Field::ReviewerSearch
                    | Field::RepoName
                    | Field::DockerImage
                    | Field::DockerFilter
                    | Field::HatchName
                    | Field::HatchPath
                    | Field::NotesSearch
            )
        ) && self.nav_key(&e.keystroke.key, cx)
        {
            return;
        }
        if let Some(field) = typing {
            match (field, e.keystroke.key.as_str()) {
                (Field::ChatTitle, "enter") if self.panel == "rename-chat" => {
                    self.confirm_chat_name(cx);
                    cx.stop_propagation();
                    return;
                }
                (Field::Title, "tab" | "enter") => {
                    self.autofocus = Some(Field::Body);
                    cx.notify();
                    return;
                }
                (Field::Body, "tab") => {
                    self.autofocus = Some(Field::Title);
                    cx.notify();
                    return;
                }
                (_, "escape") => {}
                _ => return,
            }
        }
        let before = (
            self.panel.clone(),
            self.edits.open.is_some(),
            self.tabs.review().selected.is_some(),
            self.form.menu,
        );
        self.key_inner(e, cx);
        let after = (
            self.panel.clone(),
            self.edits.open.is_some(),
            self.tabs.review().selected.is_some(),
            self.form.menu,
        );
        if typing.is_some()
            && e.keystroke.key == "escape"
            && before != after
            && before.3 == after.3
            && let Some(f) = &self.focus
        {
            f.focus(window, cx)
        }
    }
    fn key_inner(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if self.edits.open.is_some() && self.editor_key(k, cx) {
            return;
        }
        if self.panel == "comment" {
            self.comment_key(k, cx);
            return;
        }
        if self.panel == "finish" && k.key != "escape" {
            if self.tabs.review().sending {
                return;
            }
            let summary = &mut self.tabs.review_mut().summary;
            match k.key.as_str() {
                "backspace" => {
                    summary.pop();
                }
                "space" => summary.push(' '),
                "enter" => summary.push('\n'),
                "v" if k.modifiers.control => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                        summary.push_str(&t)
                    }
                }
                _ => {
                    if let Some(c) = &k.key_char {
                        summary.push_str(c)
                    } else if k.key.len() == 1 {
                        summary.push_str(&k.key)
                    }
                }
            }
            cx.notify();
            return;
        }
        if k.key == "escape"
            && matches!(self.panel.as_str(), "issue" | "pr")
            && (self.form.menu != 0 || self.options_open)
        {
            self.form.menu = 0;
            self.options_open = false;
            cx.notify();
            return;
        }
        if k.key == "escape" && self.panel == "settings" && self.options_open {
            self.options_open = false;
            cx.notify();
            return;
        }
        if self.tabs.current().is_some()
            && self.panel.is_empty()
            && self.tabs.review_item().is_none()
            && self.tabs.changes_id().is_none()
        {
            return;
        }
        if k.key == "escape"
            && self.panel.is_empty()
            && self.tabs.review_item().is_some()
            && self.tabs.review().selected.is_some()
        {
            self.tabs.review_mut().selected = None;
            self.tabs.review_mut().note.clear();
            self.tabs.review_mut().dragging = false;
            cx.notify();
            return;
        }
        if k.key == "escape" {
            self.action("close", cx);
            return;
        }
        if matches!(self.panel.as_str(), "issue" | "pr") {
            if !self.form.busy {
                self.compose_key(k, cx)
            }
            return;
        }
        if !self.panel.is_empty() {
            return;
        }
        if self.tabs.review_item().is_some() && self.tabs.review().selected.is_some() {
            let note = &mut self.tabs.review_mut().note;
            match k.key.as_str() {
                "backspace" => {
                    note.pop();
                }
                "space" => note.push(' '),
                "enter" => note.push('\n'),
                "v" if k.modifiers.control => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                        note.push_str(&t)
                    }
                }
                _ => {
                    if let Some(c) = &k.key_char {
                        note.push_str(c)
                    } else if k.key.len() == 1 {
                        note.push_str(&k.key)
                    }
                }
            }
            cx.notify();
            return;
        }
        if self.tabs.review_item().is_some() || self.tabs.changes_id().is_some() {
            if matches!(k.key.as_str(), "left" | "right") {
                self.action(&k.key, cx);
            }
            return;
        }
        if self.tab == 0 && self.list_key(&k.key, cx) {
            return;
        }
        match k.key.as_str() {
            "n" if self.tab == 0 => self.action("plus", cx),
            "r" if self.tab == 2 && self.tabs.current().is_none() => self.load_runs(cx),
            "r" if self.tab == profile::PAGE && self.tabs.current().is_none() => {
                self.load_profile(true, cx)
            }
            "r" if self.docker_visible() => self.refresh_docker(cx),
            "r" => self.manual_refresh(cx),
            "?" => self.action("help", cx),
            "left" | "right" => self.action(&k.key, cx),
            _ => {}
        }
        cx.notify()
    }
}
fn toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_owned());
    }
}
const TAB_BAR_HEIGHT: f32 = 42.;
const TITLEBAR_HEIGHT: f32 = if cfg!(windows) { TAB_BAR_HEIGHT } else { 0. };
#[cfg(windows)]
const WINDOW_BUTTON_WIDTH: f32 = 46.;

/// The room for the page, or for both sides of a split.
fn content_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - CONTENT_INSET - 2. * CONTENT_BORDER
}

fn content_size(window: &Window) -> gpui::Size<gpui::Pixels> {
    let mut viewport = window.viewport_size();
    viewport.height -= px(TITLEBAR_HEIGHT);
    viewport
}

#[cfg(windows)]
fn titlebar(
    window: &Window,
    tabs: Option<gpui::Entity<parts::Part>>,
    mascot: gpui::Entity<parts::Part>,
) -> Div {
    use gpui::WindowControlArea::{Close, Drag, Max, Min};

    // GPUI maps these regions to native Windows hit tests, including Snap Layouts.
    let maximize = if window.is_maximized() {
        "\u{e923}"
    } else {
        "\u{e922}"
    };
    row()
        .flex_none()
        .h(px(TITLEBAR_HEIGHT))
        .bg(rgb(SURFACE))
        .child(
            row()
                .w(px(SIDEBAR_WIDTH))
                .flex_none()
                .h_full()
                .pt(px(CONTENT_INSET))
                .justify_center()
                .child(mascot),
        )
        .children(tabs)
        .child(div().flex_1().h_full().window_control_area(Drag))
        .children(
            [
                ("minimize", Min, "\u{e921}", CONTROL_LINE),
                ("maximize", Max, maximize, CONTROL_LINE),
                ("close", Close, "\u{e8bb}", 0xc42b1c),
            ]
            .map(|(id, area, glyph, hover)| {
                row()
                    .id(id)
                    .w(px(WINDOW_BUTTON_WIDTH))
                    .flex_none()
                    .h_full()
                    .justify_center()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(10.))
                    .text_color(rgb(FG))
                    .hover(move |el| el.bg(rgb(hover)))
                    .window_control_area(area)
                    .child(glyph)
            }),
        )
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.life.born.get_or_insert_with(std::time::Instant::now);
        self.life
            .last_input
            .get_or_insert_with(std::time::Instant::now);
        self.animate_palette(window, cx);
        if !cx.reduce_motion()
            && (self
                .pulse
                .pressed
                .is_some_and(|(_, at)| at.elapsed().as_millis() < 120)
                || self.chat.animating()
                || self
                    .pulse
                    .highlights
                    .values()
                    .any(|at| at.elapsed().as_millis() < 1600))
        {
            window.request_animation_frame()
        }
        #[cfg(windows)]
        if !self.browsers.is_empty() {
            self.browsers.begin_frame();
            // The page is drawn after this function returns.
            cx.defer_in(window, |b, _, _| b.browsers.end_frame());
        }
        let content = self.render_content(window, cx);
        #[cfg(windows)]
        let content = {
            let parts = self.parts(cx);
            let tabs = self.api.is_some().then_some(parts.strip);
            // Not a cached view: GPUI would lose the areas that move and close the window.
            col()
                .size_full()
                .child(self.tab_header(titlebar(window, tabs, parts.mascot), cx))
                .child(content)
        };
        content.relative()
    }
}

impl Board {
    fn workspace_row(&mut self, content: Div, window: &Window, cx: &mut Context<Self>) -> Div {
        let divider = self.visible_chat_width(window) > 0. || self.chat.rail.drawer;
        let mut rail = self.chat_rail_panel(window, cx);
        let docked = self.visible_chat_width(window) > 0. || self.docked_chat_width(window) > 0.;
        row()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(rgb(SURFACE))
            .p(px(CONTENT_INSET))
            .pl(px(SIDEBAR_WIDTH))
            .when(docked, |el| el.children(rail.take()))
            .child(content)
            .children(rail)
            .child(self.parts(cx).sidebar)
            // Paint the rail boundary with the workspace, below dialogs and popovers.
            .when(divider, |row| {
                row.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(SIDEBAR_WIDTH - 1.))
                        .w(px(1.))
                        .bg(rgb(LINE)),
                )
            })
    }

    fn page_frame(&self) -> Div {
        col()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(rgb(BG))
            .border(px(CONTENT_BORDER))
            .border_color(rgb(LINE))
            .rounded(px(DIALOG_RADIUS))
    }

    fn page_content(
        &mut self,
        content_width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let secondary = self.tabs.rendering.is_some();
        let split = self.tabs.split().is_some();
        let detail = self.tabs.current();
        let has_detail = detail.is_some();
        let page_id = detail.map_or(self.tab, |t| t.id + 7);
        let frame = || col().relative().size_full().overflow_hidden();
        if self.tabs.factory_open() {
            return frame().child(self.factory_view(content_width, window, cx));
        }
        let (scroll, fade) = detail.map_or_else(
            || {
                (
                    self.scroll[self.tab].clone(),
                    self.page_scroll[self.tab].clone(),
                )
            },
            |t| (t.scroll.clone(), t.fade.clone()),
        );
        if self.tabs.chat_id().is_some() {
            self.follow_stream(&scroll, window, cx);
        }
        let wide = self.tabs.review_item().is_some() || self.tabs.changes_id().is_some();
        let chat_open = self.tabs.chat_id().is_some() || (!has_detail && self.tab == 4);
        let mut main = col()
            .w_full()
            .when(wide, |el| el.h_full().min_h_0().overflow_hidden())
            .max_w(px(if wide {
                1752.
            } else if has_detail {
                1192.
            } else {
                912.
            }))
            .mx_auto()
            .py(px(if wide { 12. } else { PAGE_TOP }))
            .gap(px(GROUP_GAP));
        main = main.children(self.sync_notice(cx));
        if let Some(e) = self.error {
            main = main.child(error_notice(e))
        }
        if self.tabs.changes_id().is_some() {
            main = main.child(self.changes_page(content_width, cx));
        } else if let Some(item) = self.tabs.review_item() {
            let state = self.tabs.review();
            if state.close_blocked && (state.unsaved() || state.sending) {
                main = main.child(label(
                    "Finish or clear your review drafts before closing this tab.",
                    GOLD,
                    13.,
                ));
            }
            if let Some(msg) = state.load_error {
                main = main.child(if state.unsaved() || state.sending {
                    error_notice(msg)
                } else {
                    retry_row("retry-review", msg, cx, |b, cx| b.retry_review(cx))
                });
            }
            if let Some(msg) = state.warning {
                main = main.child(error_notice(msg));
            }
            main = main.child(self.workspace(item, content_width, cx));
        } else if let Some(id) = self.tabs.note_id() {
            main = main.child(self.note_page(id, window, cx));
        } else if chat_open {
            main = main.child(self.chat_page(cx));
        } else if let Some(t) = detail {
            main = main.child(self.tab_page(t, cx));
        } else if self.tab == 2
            && self.feed.loading
            && self.runs.is_empty()
            && self.feed.error.is_none()
        {
            if self.feed.show_loading() {
                main = main.child(motion::loading(skeleton(true)));
            }
        } else {
            main = main.child(motion::reveal(match self.tab {
                profile::PAGE => self.profile_page(content_width, cx),
                2 => self.actions(cx),
                5 => self.notes_page(window, content_width, cx),
                docker::PAGE => self.docker_page(cx),
                _ => self.home(cx),
            }))
        }
        let frame = frame()
            .when(!has_detail && self.tab == 0, |el| {
                el.children(self.update_banner(cx))
                    .children(self.push_banners(cx).map(|banners| {
                        col()
                            .flex_none()
                            .pl(px(24.))
                            .pr(px(38.))
                            .pt(px(20.))
                            .child(banners.w_full().max_w(px(912.)).mx_auto())
                    }))
            })
            .when(chat_open, |el| {
                let header = self.chat_header(cx);
                if self.docked_chat_width(window) == 0. && !secondary {
                    el.child(
                        row()
                            .flex_none()
                            .pl(px(8.))
                            .min_h(px(40.))
                            .child(self.chat_rail_button(cx))
                            .child(header.flex_1().min_w_0()),
                    )
                } else {
                    el.child(header)
                }
            });
        let inspector = if chat_open {
            self.chat_inspector(content_width, window, cx)
        } else if self.docker_visible() {
            self.docker_inspector(content_width, cx)
        } else {
            None
        };
        let (outer, body) = if inspector.is_some() {
            (
                Some(frame),
                col()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden(),
            )
        } else {
            (None, frame)
        };
        let body = body
            .child(
                div()
                    .id(("page", page_id))
                    .flex_1()
                    .min_h_0()
                    .when(wide, |el| el.overflow_hidden())
                    .when(!wide, |el| el.track_scroll(&scroll).overflow_y_scroll())
                    .pl(px(if split { 14. } else { PAGE_LEFT }))
                    .pr(px(if split {
                        18.
                    } else if wide {
                        34.
                    } else {
                        PAGE_RIGHT
                    }))
                    .child(motion::page(main, page_id)),
            )
            .when(chat_open && !secondary, |el| {
                el.child(self.chat_footer(
                    f32::from(content_size(window).height) - self.tabs.height(),
                    window,
                    cx,
                ))
            })
            .when(!wide, |el| {
                el.child(workspace::page_scroll_track(&scroll, fade, cx))
                    .when(self.tabs.chat_id().is_some(), |el| {
                        el.children(self.chat_map(&scroll, cx))
                    })
            })
            .when_some(self.tabs.note_id(), |el, id| {
                el.child(self.note_options_button(id, cx))
            })
            .when(!secondary, |el| el.children(self.note_actions(cx)));
        if let Some((frame, side)) = outer.zip(inspector) {
            frame.child(row().relative().flex_1().min_h_0().child(body).child(side))
        } else {
            body
        }
    }
    fn render_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.sync_chat_rail(window, cx);
        let content_width = content_width(window) - self.visible_chat_width(window);
        self.compact = if self.tabs.split().is_some() {
            content_width < 1608.
        } else {
            content_width < 800.
        };
        let root = col()
            .relative()
            .track_focus(self.focus.as_ref().unwrap())
            .capture_key_down(cx.listener(|b, e: &KeyDownEvent, _, cx| {
                if b.chat_picker_key(&e.keystroke, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|b, _, _, cx| {
                if b.life.input() {
                    cx.notify()
                }
            }))
            .on_key_down(cx.listener(|b, e, window, cx| {
                b.life.input();
                b.key(e, window, cx)
            }))
            // A click anywhere drops a text selection; selectable text sets a new one.
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|b, _, _, cx| {
                    if b.panel.is_empty()
                        && let Some(s) = &b.text_sel
                        && !s.text().is_empty()
                    {
                        b.explain(s.text(), cx);
                        cx.stop_propagation()
                    }
                }),
            )
            .capture_any_mouse_down(cx.listener(|b, e: &gpui::MouseDownEvent, _, cx| {
                b.life.input();
                if matches!(
                    e.button,
                    gpui::MouseButton::Right | gpui::MouseButton::Middle
                ) {
                    return;
                }
                if b.text_sel.take().is_some() {
                    cx.notify()
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|b, _, _, cx| {
                    if let Some(s) = b.text_sel.as_mut() {
                        cx.notify();
                        s.dragging = false
                    }
                    if b.text_sel.as_ref().is_some_and(|s| s.anchor == s.head) {
                        b.text_sel = None
                    }
                }),
            )
            // A click outside every text field takes the focus away from them.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|b, _, window, cx| {
                    if let Some(f) = &b.focus
                        && b.autofocus.is_none()
                    {
                        f.focus(window, cx)
                    }
                }),
            )
            .w_full()
            .h(content_size(window).height)
            .bg(rgb(BG))
            .text_color(rgb(FG))
            .font_family("Geist")
            .text_size(px(14.))
            .line_height(px(20.));
        if self.api.is_none() && self.polling.refreshing {
            let content = self
                .page_frame()
                .child(ambient::scene(false, self.accent, None))
                .pl(px(PAGE_LEFT))
                .pr(px(PAGE_RIGHT))
                .when(self.polling.show_loading(), |el| {
                    el.child(
                        col()
                            .w_full()
                            .max_w(px(912.))
                            .mx_auto()
                            .pt(px(PAGE_TOP))
                            .child(motion::loading(skeleton(false))),
                    )
                });
            return root.child(self.workspace_row(
                content.child(ambient::page_corners()),
                window,
                cx,
            ));
        }
        if self.api.is_none() {
            return root
                .child(ambient::scene(false, self.accent, None))
                .child(self.login_screen(window, cx));
        }
        self.sync_tabs(cx);
        #[cfg(windows)]
        self.sync_dictation(cx);
        self.sync_worktree(cx);
        self.sync_fields(window, cx);
        self.sync_note(window, cx);
        let split = self.tabs.split();
        // Open menus register their options and browsers their position on every frame.
        let reuse = split.is_none()
            && self.nav.get_mut().picks.is_empty()
            && self.nav.get_mut().list.is_none();
        #[cfg(windows)]
        let reuse = reuse && self.browsers.is_empty();
        {
            let menu = self.open_menu();
            let nav = self.nav.get_mut();
            nav.list = None;
            nav.drawn = std::mem::take(&mut nav.picks);
            if nav.menu != menu {
                nav.scroll = Default::default();
                nav.menu = menu;
                nav.index = None;
                nav.drawn.clear()
            }
        }
        if self.tabs.current().is_none() {
            self.follow_cursor(window);
        }
        if window.is_window_active()
            && let Some(id) = self.tabs.chat_id()
        {
            self.read_chat(id, cx);
        }
        let content = if let Some(pair) = split {
            let mut panes = row().flex_1().min_h_0().gap(px(8.));
            for (slot, id) in pair.into_iter().enumerate() {
                let secondary = self.tabs.current().is_some_and(|p| p.id != id);
                if secondary {
                    self.tabs.rendering = Some(id);
                }
                let pane = self.page_view(slot, reuse, cx);
                self.tabs.rendering = None;
                panes = panes.child(
                    col()
                        .id(("pane", id))
                        .h_full()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .capture_any_mouse_down(cx.listener(
                            move |b, event: &gpui::MouseDownEvent, _, cx| {
                                if event.button != gpui::MouseButton::Middle
                                    && b.tabs.current().is_some_and(|p| p.id != id)
                                {
                                    b.tabs.visit(Some(id));
                                    cx.notify()
                                }
                            },
                        ))
                        .child(pane),
                );
            }
            panes.min_w_0().h_full()
        } else {
            self.page_view(0, reuse, cx)
        };
        let parts = self.parts(cx);
        #[cfg(not(windows))]
        let root = root.child(parts.strip);
        root.child(
            self.workspace_row(content, window, cx)
                .when(self.notifications.open && self.panel.is_empty(), |row| {
                    row.child(self.notification_popover(window, cx))
                }),
        )
        .child(parts.overlay)
    }

    /// Dialogs, menus and messages above the page.
    fn overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let closing = self.closing_layer(window, cx);
        let layer = col().absolute().inset_0();
        layer
            .when(!self.panel.is_empty(), |el| {
                el.child(self.overlay_layer(window, cx))
            })
            .children(self.row_popup(cx))
            .children(self.input_alert(cx))
            .children(self.feedback_overlay(window, cx))
            .children(closing)
            .children(self.lightbox(content_size(window), cx))
            .children(self.cleanup_alert.as_ref().map(|(message, _)| {
                row()
                    .absolute()
                    .bottom(px(24.))
                    .left(px(16.))
                    .right(px(16.))
                    .justify_center()
                    .child(
                        div()
                            .min_w_0()
                            .text_color(rgb(GOLD))
                            .text_size(px(13.))
                            .child(*message)
                            .bg(rgb(BG))
                            .border_1()
                            .border_color(rgb(LINE))
                            .rounded(px(10.))
                            .px(px(16.))
                            .py(px(10.))
                            .shadow_md(),
                    )
            }))
    }
}
impl Board {
    /// Starts closing a foldable section and redraws until it is shut.
    fn fold(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.polling.inactive() || cx.reduce_motion() {
            return;
        }
        self.folding
            .insert(key.to_owned(), std::time::Instant::now());
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            for _ in 0..16 {
                executor.timer(std::time::Duration::from_millis(16)).await;
                if !this
                    .update(cx, |b, cx| {
                        if b.polling.inactive() {
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
            let _ = this.update(cx, |b, cx| {
                b.folding
                    .retain(|_, t| t.elapsed().as_millis() < FOLD_MS as u128);
                cx.notify()
            });
        })
        .detach();
    }
    /// A section that opens with a height animation and closes the same way.
    fn foldable(
        &self,
        key: &str,
        open: bool,
        body: impl FnOnce() -> Div,
    ) -> Option<gpui::AnyElement> {
        let closing = (!open)
            .then(|| self.folding.get(key))
            .flatten()
            .map(|t| t.elapsed().as_secs_f32() * 1000. / FOLD_MS as f32)
            .filter(|p| *p < 1.);
        if !open && closing.is_none() {
            return None;
        }
        let heights = self.heights.clone();
        let name = key.to_owned();
        let height = heights.borrow().get(key).copied().unwrap_or(360.);
        let measured = body().relative().child(
            gpui::canvas(
                move |bounds, _, _| {
                    heights
                        .borrow_mut()
                        .insert(name.clone(), f32::from(bounds.size.height));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        Some(match closing {
            Some(p) => motion::fold(measured, height, p).into_any_element(),
            None => div()
                .id(gpui::SharedString::from(format!("fold-{key}")))
                .child(motion::unfold(measured, height))
                .into_any_element(),
        })
    }
    fn overlay_layer(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.panel == "finish" {
            self.overlay(content_size(window), cx).into_any_element()
        } else {
            motion::backdrop(self.trap_focus(self.overlay(content_size(window), cx)))
                .into_any_element()
        }
    }
    /// A panel that just closed fades and slides out instead of vanishing.
    fn closing_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.panel != self.last_panel {
            self.leaving = if self.panel.is_empty()
                && !self.last_panel.is_empty()
                && self.last_panel != "palette"
            {
                Some((self.last_panel.clone(), std::time::Instant::now()))
            } else {
                None
            };
            self.last_panel = self.panel.clone();
        }
        let (name, start) = self.leaving.clone()?;
        let p = if !window.is_window_active() || cx.reduce_motion() {
            1.
        } else {
            start.elapsed().as_secs_f32() * 1000. / motion::DIALOG_MS as f32
        };
        if p >= 1. {
            self.leaving = None;
            return None;
        }
        let e = 1. - (1. - p).powi(2);
        self.panel = name.clone();
        let layer = self.overlay_layer(window, cx);
        self.panel.clear();
        self.nav.get_mut().list = None;
        window.request_animation_frame();
        let (dx, dy) = match name.as_str() {
            "settings" => (-80. * e, 0.),
            "insight" => (80. * e, 0.),
            "comment" => (0., 120. * e),
            _ => (0., 8. * e),
        };
        Some(
            div()
                .absolute()
                .top(px(dy))
                .left(px(dx))
                .size_full()
                .opacity(1. - e)
                .child(layer),
        )
    }
}
fn main() {
    if !instance::claim() {
        return;
    }
    github::prepare();
    launch(Board::new, 1160., 800.);
}

fn launch(create: fn(&mut Window, &mut Context<Board>) -> Board, width: f32, height: f32) {
    gpui_platform::application().run(move |cx: &mut App| {
        let _ = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("Geist400.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("Geist500.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("Geist600.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("Geist700.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("GeistMono400.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("GeistMono600.ttf")),
        ]);
        textfield::bind_keys(cx);
        #[cfg(windows)]
        if !cfg!(test) {
            cx.set_app_identity(&pip::taskbar::identity(), "Diffy");
        }
        let (display_id, window_bounds) = match placement::restore(cx) {
            Some((display, bounds)) => (Some(display), bounds),
            None => (
                None,
                WindowBounds::centered(None, size(px(width), px(height)), cx),
            ),
        };
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                display_id,
                window_min_size: Some(size(px(placement::MIN_SIZE.0), px(placement::MIN_SIZE.1))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Diffy".into()),
                    appears_transparent: cfg!(windows),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| create(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true)
    })
}

// Keep existing accounts, notes and conversations in place on upgrades.
fn config_root() -> Option<std::path::PathBuf> {
    let root = dirs::config_dir()?;
    let current = root.join("Diffy");
    let legacy = root.join("Gitboard");
    Some(if !current.exists() && legacy.is_dir() {
        legacy
    } else {
        current
    })
}
