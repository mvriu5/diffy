#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[path = "../ai.rs"]
mod ai;
mod ambient;
#[path = "../api.rs"]
mod api;
#[path = "../cache.rs"]
mod cache;
mod chat;
mod compose;
mod data;
mod details;
mod editors;
#[path = "../github.rs"]
mod github;
mod insights;
mod item_action;
mod login;
mod lookups;
mod markdown;
mod media;
mod notifications;
mod panels;
mod pipeline;
mod preferences;
mod profile;
mod pushes;
mod settings;
mod tabs;
mod textfield;
mod tips;
use tips::SideTip;
mod ui;
use ui::*;
mod workflows;
fn radio(accent: settings::Accent, selected: bool) -> Div {
    row()
        .flex_none()
        .size(px(13.))
        .rounded_full()
        .justify_center()
        .border_1()
        .border_color(rgb(if selected { accent.light } else { DIM }))
        .bg(rgb(if selected { accent.dark } else { CONTROL_LINE }))
        .when(selected, |el| el.child(dot(accent.light)))
}
/// Leading file icon as in the review file tree: green plus, yellow dot, red minus.
fn file_mark(status: &str) -> Div {
    let (mark, color) = match status {
        "added" => ("+", GREEN),
        "removed" => ("−", RED),
        _ => ("•", GOLD),
    };
    row()
        .size(px(13.))
        .flex_none()
        .justify_center()
        .rounded(px(2.))
        .border_1()
        .border_color(rgb(color))
        .child(label(mark, color, 11.).line_height(px(11.)))
}
fn bone(width: f32, height: f32) -> Div {
    div()
        .w(px(width))
        .h(px(height))
        .rounded(px(SMALL_RADIUS))
        .bg(rgb(ACTIVE))
}
fn skeleton(actions: bool) -> Div {
    let mut list = col().gap(px(GROUP_GAP)).child(
        row()
            .h(px(BUTTON_HEIGHT))
            .gap(px(CONTROL_GAP))
            .child(bone(if actions { 52. } else { 58. }, 12.))
            .when(!actions, |el| {
                el.child(bone(104., 12.)).child(bone(66., 12.))
            }),
    );
    let mut at = 0;
    for count in if actions { [3, 6, 4] } else { [4, 3, 2] } {
        let mut group = card();
        if !actions {
            group = group.child(
                row()
                    .h(px(ROW_HEIGHT))
                    .px(px(INSET))
                    .bg(rgb(SURFACE))
                    .gap(px(10.))
                    .child(bone(12., 12.))
                    .child(bone(142., 13.))
                    .child(div().flex_1())
                    .child(bone(78., 11.)),
            )
        }
        for i in 0..count {
            let width = [398., 308., 455., 354., 256., 422., 334.][at % 7];
            at += 1;
            group = group.child(
                row()
                    .h(px(if actions { 60. } else { ROW_HEIGHT }))
                    .px(px(INSET))
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .gap(px(10.))
                    .child(bone(16., 16.).rounded_full())
                    .when(!actions, |el| el.child(bone(30., 12.)))
                    .child(
                        col()
                            .gap(px(ICON_GAP))
                            .child(bone(
                                if actions {
                                    [230., 342., 270.][i % 3]
                                } else {
                                    width
                                },
                                12.,
                            ))
                            .when(actions, |el| el.child(bone(170., 10.))),
                    )
                    .child(div().flex_1())
                    .child(bone(86., 20.).rounded_full())
                    .when(!actions, |el| el.child(bone(8., 8.).rounded_full()))
                    .child(bone(12., 12.)),
            )
        }
        list = list.child(group)
    }
    list
}
mod review;
mod workspace;
use data::*;
use gpui::{
    App, Bounds, Div, FocusHandle, FontWeight, KeyDownEvent, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, img, prelude::*, px, rgb, size, svg,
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
const SIDEBAR_WIDTH: f32 = 48.;
const CONTENT_INSET: f32 = 8.;
const CONTENT_BORDER: f32 = 1.;

fn sidebar_icon(name: &str, color: u32) -> gpui::Svg {
    let path = match name {
        "home" => {
            "M2 10.1 10.7 2.8a2 2 0 0 1 2.6 0L22 10.1a1.2 1.2 0 0 1-.8 2.1H20v7.3a2 2 0 0 1-2 2h-4V15a1 1 0 0 0-1-1h-2a1 1 0 0 0-1 1v6.5H6a2 2 0 0 1-2-2v-7.3H2.8a1.2 1.2 0 0 1-.8-2.1Z"
        }
        "review" => {
            "M5 3h14a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3h-8l-5 4v-4H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Z M9 7l-4 4 4 4 1.4-1.4L7.8 11l2.6-2.6Z M15 7l4 4-4 4-1.4-1.4 2.6-2.6-2.6-2.6Z"
        }
        "chat" => {
            "M5 3h14a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3h-8l-5 4v-4H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Z M6 8v2h12V8Z M6 12v2h8v-2Z"
        }
        "notifications" => {
            "M12 1a2 2 0 0 1 2 2v.35A7 7 0 0 1 19 10v3.2l2.1 3.2A1.35 1.35 0 0 1 20 18.5H4a1.35 1.35 0 0 1-1.1-2.1L5 13.2V10a7 7 0 0 1 5-6.65V3a2 2 0 0 1 2-2ZM9 20a3 3 0 0 0 6 0Z"
        }
        "actions" => "M12 1.5a10.5 10.5 0 1 0 0 21 10.5 10.5 0 1 0 0-21Z M9.5 7v10l8-5Z",
        "settings" => {
            "M9.6 1.5h4.8l.7 2.7 2.2 1.3 2.7-.7 2.4 4.1-2 2v2.2l2 2-2.4 4.1-2.7-.7-2.2 1.3-.7 2.7H9.6l-.7-2.7-2.2-1.3-2.7.7-2.4-4.1 2-2v-2.2l-2-2L4 4.8l2.7.7 2.2-1.3Z M12 8a4 4 0 1 0 0 8 4 4 0 1 0 0-8Z"
        }
        _ => unreachable!("unknown sidebar icon"),
    };
    svg().size(px(18.)).flex_none().text_color(rgb(color)).data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="black" fill-rule="evenodd" d="{path}"/></svg>"#).as_bytes())
}

fn icon(name: &str, color: u32) -> gpui::Svg {
    let path = match name {
        "check" => r#"<path d="M2.5 8.5 6 12 13.5 4.5"/>"#,
        "copy" => {
            r#"<rect x="5" y="5" width="9" height="9" rx="2"/><path d="M3 11H2V3q0-1 1-1h7v1"/>"#
        }
        "workflow" => r#"<circle cx="8" cy="8" r="6.25"/><path d="M6.5 5.5l4 2.5-4 2.5Z"/>"#,
        "release" => r#"<path d="M2.5 8.5l6-6h5v5l-6 6Z"/><circle cx="10.75" cy="5.25" r=".75"/>"#,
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
        "microphone" => {
            r#"<rect x="5.5" y="1" width="5" height="9" rx="2.5"/><path d="M3 7a5 5 0 0 0 10 0M8 12v3M5.5 15h5"/>"#
        }
        "send" => r#"<path d="M8 14V2M2.5 7.5 8 2l5.5 5.5" stroke-width="2"/>"#,
        "review-tab" => {
            r#"<path d="M3 2h10q1.5 0 1.5 1.5v7Q14.5 12 13 12H7l-3.5 2.5V12H3q-1.5 0-1.5-1.5v-7Q1.5 2 3 2Z M6 5 4 7l2 2 M10 5l2 2-2 2"/>"#
        }
        "repo" => {
            r#"<rect x="2.5" y="1.5" width="11" height="13" rx="1.5"/><path d="M5.5 2v12M8 5h3"/>"#
        }
        "issue" => r#"<circle cx="8" cy="8" r="6.25"/><circle cx="8" cy="8" r="1" fill="black"/>"#,
        "pr" => {
            r#"<circle cx="4" cy="3" r="1.7"/><circle cx="4" cy="13" r="1.7"/><circle cx="12" cy="13" r="1.7"/><path d="M4 5v6M12 11V6q0-3-3-3H8m2-2L8 3l2 2"/>"#
        }
        "right" => r#"<path d="m6 4 4 4-4 4"/>"#,
        "arrow-down" => r#"<path d="M8 2v12M2.5 8.5 8 14l5.5-5.5"/>"#,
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
}

/// The app's text fields; each mirrors one string of the board's state.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Field {
    Title,
    Body,
    Comment,
    Summary,
    Note,
    Query,
    Blocker,
    IssueBlocker,
    Prompt,
    ChatSearch,
    ChatTitle,
    GitMessage,
    CommitMessage,
    BaseBranch,
    RepoName,
}
const FIELDS: [(Field, &str, bool); 15] = [
    (
        Field::Prompt,
        "Ask about your work...  @ to attach context",
        true,
    ),
    (Field::ChatTitle, "Chat name", false),
    (Field::ChatSearch, "Search...", false),
    (Field::GitMessage, "Pull request title", false),
    (Field::CommitMessage, "Write a commit message…", true),
    (
        Field::BaseBranch,
        "Base branch (default: current local branch)",
        false,
    ),
    (Field::RepoName, "owner/repository", false),
    (Field::Title, "Title", false),
    (Field::Body, "Description · Markdown", true),
    (Field::Comment, "Write a comment … · Markdown", true),
    (Field::Summary, "Summary (optional) · Markdown", true),
    (Field::Note, "Write a comment …", true),
    (Field::Query, "PR link, org/repo#42 or title", false),
    (Field::Blocker, "Issue suchen, auch owner/repo#12", false),
    (Field::IssueBlocker, "Search issues in all repos …", false),
];

#[derive(Default)]
struct Board {
    chat: chat::State,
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
    rows: std::cell::RefCell<(Vec<(String, Arc<V>)>, Vec<(String, Arc<V>)>)>,
    row_bounds: std::rc::Rc<std::cell::RefCell<HashMap<String, Bounds<gpui::Pixels>>>>,
    cursor: Option<String>,
    center_until: Option<std::time::Instant>,
    leaving: Option<(String, std::time::Instant)>,
    hover: ambient::Hover,
    comment: details::Comment,
    item_action: item_action::Action,
    open_row: Option<String>,
    hover_task: Option<gpui::Task<()>>,
    tip_hover: Option<(String, gpui::Task<()>)>,
    active_tip: Option<String>,
    page_scroll: [std::rc::Rc<std::cell::Cell<workspace::ScrollFade>>; 5],
    unread: Option<HashMap<String, String>>,
    bell_time: Option<std::time::Instant>,
    notification_request: usize,
    api: Option<Arc<api::Backend>>,
    data: Arc<Overview>,
    runs: Vec<V>,
    busy: bool,
    auth_code: Option<String>,
    signed_out: bool,
    loading_runs: bool,
    settings_pending: bool,
    settings_tab: settings::Tab,
    settings_loaded: bool,
    usage: HashMap<String, Result<ai::usage::Usage>>,
    media: media::State,
    usage_request: usize,
    usage_loading: HashSet<String>,
    saved: bool,
    scroll: [gpui::ScrollHandle; 5],
    error: Option<&'static str>,
    tab: usize,
    filter: usize,
    compact: bool,
    collapsed: HashSet<String>,
    expanded: HashSet<String>,
    details: HashMap<String, details::Detail>,
    query: String,
    result_index: usize,
    search_active: bool,
    panel: String,
    profile: profile::State,
    panel_data: V,
    panel_error: Option<&'static str>,
    request_id: usize,
    jobs: workflows::Jobs,
    notifications: notifications::Menu,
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
}
#[test]
fn linked_rows_share_one_editable_status_across_filters() {
    let issue = Arc::new(json!({"id":"I","number":1}));
    let pull = Arc::new(json!({"__typename":"PullRequest","id":"P",
        "closingIssuesReferences":{"nodes":[{"id":"I"}]},
        "projectItems":{"nodes":[{"status":{"name":"Ready"}}]}}));
    let mut board = Board::default();
    board.data = Arc::new(Overview {
        assigned: vec![issue.clone(), pull.clone()],
        ..Default::default()
    });
    assert_eq!(board.status_sources()["I"], Some(&pull));
    assert_eq!(board.status_sources()["P"], None);
    board
        .edits
        .status
        .insert("I".into(), (1, json!({"name":"Done"})));
    assert_eq!(board.status_sources()["I"], Some(&issue));
    board.filter = 2;
    assert_eq!(board.status_sources()["P"], Some(&issue));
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
                        .child(self.1.clone()),
                ),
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

fn load_avatars<'a>(
    api: &api::Backend,
    urls: impl IntoIterator<Item = &'a str>,
) -> HashMap<String, Arc<gpui::Image>> {
    let queue = std::sync::Mutex::new(
        urls.into_iter()
            .filter(|url| url.starts_with("https://avatars.githubusercontent.com/"))
            .collect::<HashSet<_>>()
            .into_iter(),
    );
    let count = queue.lock().unwrap().len().min(4);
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
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut board = Self {
            preferences: preferences::Preferences::load(),
            accent: settings::Accent::load(),
            signed_out: github::signed_out(),
            focus: Some(focus),
            ..Default::default()
        };
        board.init_fields(cx);
        board.refresh(cx);
        board.init_usage(cx);
        let mut ticks = 0;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            loop {
                executor.timer(std::time::Duration::from_secs(60)).await;
                if this
                    .update(cx, |b, cx| {
                        ticks += 1;
                        if ticks % 5 == 0
                            && b.usage_loading.is_empty()
                            && b.api.is_some()
                            && b.settings["active"].is_string()
                        {
                            b.load_usage(cx);
                        }
                        if b.panel.is_empty()
                            && b.api.is_some()
                            && !b.busy
                            && !b.tabs.review().sending
                        {
                            if b.tab == 2 || b.tabs.review_item().is_some() {
                                b.refresh_notifications(cx)
                            }
                            if b.tab == 2 {
                                b.load_runs(cx)
                            } else if b.tabs.review_item().is_none() {
                                b.refresh(cx)
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        board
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
        let task = cx.background_spawn(async move {
            if github::token()?.is_none() {
                github::login(sender)?;
            }
            if reconnect {
                github::set_signed_out(false)?;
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
                        b.refresh(cx)
                    }
                    Err(e) => b.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn manual_refresh(&mut self, cx: &mut Context<Self>) {
        self.lookups = Default::default();
        self.refresh(cx)
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.signed_out || self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let seq = self.edits.seq;
        cx.notify();
        let current = self.api.clone();
        let previous = self.data.clone();
        let started = std::time::Instant::now();
        let (sender, receiver) = async_channel::bounded::<(Arc<api::Backend>, Arc<Overview>)>(1);
        let preview = cx.spawn(async move |this, cx| {
            let Ok((api, snapshot)) = receiver.recv().await else {
                return;
            };
            let check = cx.background_spawn(async move {
                snapshot.validate(&api).then(|| {
                    let avatar = cached_viewer_avatar(&api, &snapshot);
                    (api, snapshot, avatar)
                })
            });
            if let Some((api, data, avatar)) = check.await {
                let _ = this.update(cx, |b, cx| {
                    if b.busy && b.api.is_none() {
                        if std::env::var_os("GITBOARD_TIMINGS").is_some() {
                            eprintln!("Gitboard: validated preview {:?}", started.elapsed());
                        }
                        b.api = Some(api);
                        b.avatars.extend(avatar);
                        b.data = data;
                        b.restore_tabs();
                        cx.notify();
                    }
                });
            }
        });
        let task = cx.background_spawn(async move {
            let Some(token) = github::token()? else {
                return Ok(None);
            };
            let (api, previous, new_session) = match current {
                Some(api) if api.uses_token(&token) => (api, Some(previous), false),
                _ => {
                    let api = Arc::new(api::Backend::new(token)?);
                    let snapshot = Overview::cached(&api).map(Arc::new);
                    if current.is_none()
                        && let Some(data) = &snapshot
                    {
                        let _ = sender.try_send((api.clone(), data.clone()));
                    }
                    (api, snapshot, true)
                }
            };
            drop(sender);
            let ready = started.elapsed();
            let data = overview(&api, previous.as_deref())?;
            if std::env::var_os("GITBOARD_TIMINGS").is_some() {
                eprintln!(
                    "Gitboard: auth/client {:?}, overview {:?}, total {:?}",
                    ready,
                    started.elapsed() - ready,
                    started.elapsed()
                );
            }
            let avatar = if new_session {
                cached_viewer_avatar(&api, &data)
            } else {
                None
            };
            Ok::<_, &'static str>(Some((api, data, avatar)))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            drop(preview);
            let _ = this.update(cx, |b, cx| {
                b.busy = false;
                match result {
                    Ok(None) => {
                        // Missing credentials are a normal first launch, not an error.
                        b.api = None;
                        b.tabs = Default::default();
                        b.chat = Default::default();
                        b.reset_notifications();
                        b.insights = Default::default();
                        b.reset_media(cx);
                        b.profile = Default::default();
                        b.data = Default::default();
                        b.tab = 0;
                        b.panel.clear();
                        b.details.clear();
                        b.avatars.clear();
                        b.open_row = None;
                    }
                    Ok(Some((api, mut data, avatar))) => {
                        if b.api.as_ref().is_some_and(|old| !Arc::ptr_eq(old, &api)) {
                            b.tabs = Default::default();
                            b.chat = Default::default();
                            b.reset_notifications();
                            b.insights = Default::default();
                            b.reset_media(cx);
                            b.lookups = Default::default();
                            b.profile = Default::default();
                            b.meta_generation += 1;
                            b.edits = Default::default();
                            b.pending_pulls = Default::default();
                            b.avatars.clear();
                            b.details.clear();
                            b.open_row = None;
                            b.form = Default::default();
                            b.panel.clear();
                        }
                        if !data.unchanged(&b.data) {
                            let snapshot = data.clone();
                            let cache_api = api.clone();
                            cx.background_spawn(async move { snapshot.save(&cache_api) })
                                .detach();
                        }
                        if let Some((url, image)) = avatar {
                            b.avatars.entry(url).or_insert(image);
                        }
                        b.observe_pulls(&data);
                        b.pending_pulls.reconcile(&mut data);
                        b.api = Some(api.clone());
                        b.refresh_notifications(cx);
                        b.load_pushes(cx);
                        let data = Arc::new(data);
                        b.data = data.clone();
                        b.restore_tabs();
                        b.edits.settle(seq);
                        b.sync_details(cx);
                        b.reload_page(cx);
                        let viewer_url = avatar_url(&data.viewer).to_owned();
                        let known = b.avatars.keys().cloned().collect();
                        cx.spawn(async move |this, cx| {
                            let urls = cx
                                .background_spawn(async move { avatar_urls(&data, known) })
                                .await;
                            // Show a newly downloaded profile picture without waiting for other users.
                            let first = usize::from(urls.first() == Some(&viewer_url));
                            let (viewer, others) = urls.split_at(first);
                            for chunk in viewer.chunks(1).chain(others.chunks(12)) {
                                let owner = api.clone();
                                let batch = chunk.to_vec();
                                let images = cx
                                    .background_spawn(async move {
                                        load_avatars(&owner, batch.iter().map(String::as_str))
                                    })
                                    .await;
                                if !this
                                    .update(cx, |b, cx| {
                                        if !b
                                            .api
                                            .as_ref()
                                            .is_some_and(|current| Arc::ptr_eq(current, &api))
                                        {
                                            return false;
                                        }
                                        if !images.is_empty() {
                                            b.avatars.extend(images);
                                            cx.notify();
                                        }
                                        true
                                    })
                                    .unwrap_or(false)
                                {
                                    break;
                                }
                            }
                        })
                        .detach();
                        if b.tab == 2 {
                            b.load_runs(cx)
                        }
                    }
                    Err(e) => b.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn load_runs(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if self.loading_runs {
            return;
        }
        self.loading_runs = true;
        let login = text(&self.data.viewer, "login").to_owned();
        let task = cx.background_spawn(async move { runs(&api, &login) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.loading_runs = false;
                match result {
                    Ok(v) => {
                        b.runs = v;
                        b.sync_jobs(cx)
                    }
                    Err(e) => b.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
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
    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let mut rail = col()
            .absolute()
            .left_0()
            .top_0()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .items_center()
            .py(px(14.))
            .gap(px(6.))
            .bg(rgb(SURFACE));
        let count = nodes(&self.notifications.items).len();
        // Page IDs also index scroll state and keyboard navigation.
        for (index, name, title) in [
            (0, "home", "Home"),
            (1, "review", "Review"),
            (2, "actions", "Actions"),
            (4, "chat", "Chat"),
            (3, "notifications", "Notifications"),
            (5, "settings", "Settings"),
            (6, "profile", "Profile"),
        ] {
            if name == "notifications" {
                rail = rail.child(div().flex_1());
                for provider in ["codex", "claude"] {
                    if self.connected(provider) {
                        rail = rail.child(self.usage_circle(provider, cx));
                    }
                }
            }
            let active = self.tabs.current().is_none() && self.tab == index;
            let control = row()
                .id(("sidebar", index))
                .group(name)
                .relative()
                .size(px(32.))
                .flex_none()
                .justify_center()
                .cursor_pointer()
                .rounded(px(BUTTON_RADIUS))
                .when(active, |el| el.bg(rgb(self.accent.dark)))
                .when(!active, |el| el.hover(|s| s.bg(rgb(ACTIVE))))
                .when(name == "profile", |el| {
                    el.child(self.avatar(&self.data.viewer).size(px(21.)))
                })
                .when(name != "profile", |el| {
                    let image = sidebar_icon(name, if active { self.accent.light } else { MUTED })
                        .when(!active, |icon| {
                            icon.group_hover(name, |s| s.text_color(rgb(FG)))
                        });
                    if name == "notifications"
                        && self
                            .bell_time
                            .is_some_and(|time| time.elapsed().as_millis() < 520)
                    {
                        el.child(motion::bell(image, self.notification_request))
                    } else {
                        el.child(image)
                    }
                })
                .when(name == "notifications" && count > 0, |el| {
                    el.child(
                        label(
                            if count >= 50 {
                                "50+".into()
                            } else {
                                count.to_string()
                            },
                            0xffffff,
                            9.5,
                        )
                        .absolute()
                        .top(px(-5.))
                        .right(px(-6.))
                        .text_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .min_w(px(18.))
                        .line_height(px(15.))
                        .px(px(3.))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(BG))
                        .bg(rgb(0x4493f8)),
                    )
                })
                .side_tip(name, self, cx, || tooltip_label(title, FG))
                .on_click(cx.listener(move |b, _, _, cx| {
                    b.hover_tip(name, false, cx);
                    if index < 5 {
                        b.tabs.visit(None);
                        b.tab = index;
                        b.panel.clear();
                        if index == 3 {
                            b.refresh_notifications(cx)
                        } else if index == 2 {
                            b.load_runs(cx)
                        }
                        cx.notify()
                    } else {
                        b.action(name, cx)
                    }
                }));
            rail = rail.child(control);
        }
        rail
    }

    // A missing entry uses the row itself. None hides the PR chip when its issue is visible.
    fn status_sources(&self) -> HashMap<&str, Option<&Arc<V>>> {
        let items: Vec<_> = self
            .data
            .assigned
            .iter()
            .filter(|i| {
                self.preferences
                    .assigned_visible(i, text(&self.data.viewer, "login"))
            })
            .chain(
                self.data
                    .reviews
                    .iter()
                    .filter(|i| self.preferences.review_visible(i)),
            )
            .filter(|i| !self.preferences.group_bots() || !dependency(i))
            .collect();
        let (children, _) = links(&items);
        let mut sources = HashMap::new();
        for issue in items.into_iter().filter(|item| !pr(item)) {
            let id = text(issue, "id");
            let Some(pulls) = children.get(id) else {
                continue;
            };
            let source = std::iter::once(issue)
                .chain(pulls.iter().copied())
                .find(|item| self.status_of(item)["name"].is_string())
                .unwrap_or(issue);
            sources.insert(id, Some(source));
            for pull in pulls {
                sources
                    .entry(text(pull, "id"))
                    .or_insert(if matches!(self.filter, 2 | 3) {
                        Some(source)
                    } else {
                        None
                    });
            }
        }
        sources
    }
    fn item(
        &self,
        item: &Arc<V>,
        review: bool,
        parent_issue: Option<&V>,
        parent: bool,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = text(item, "id").to_owned();
        let sub = parent_issue.is_some();
        let row_id = match parent_issue {
            Some(issue) => format!(
                "{review}-child:{}-{id}",
                text(issue, "id").replace('-', "%2D")
            ),
            None => format!("{review}-false-{id}"),
        };
        let open = self.open_row.as_ref() == Some(&row_id);
        let unfolded = open || self.folding.contains_key(&row_id);
        let chosen = self.cursor.as_ref() == Some(&row_id);
        self.rows
            .borrow_mut()
            .0
            .push((row_id.clone(), item.clone()));
        let bounds = self.row_bounds.clone();
        let measured = row_id.clone();
        // Preserve the exact layout and keyboard order while omitting expensive
        // controls outside the viewport. Expanded/animating rows keep their real height.
        let scroll = self.scroll[0].clone();
        let virtualize =
            !unfolded && !chosen && self.data.assigned.len() + self.data.reviews.len() > 80;
        let in_range = |bounds: Bounds<gpui::Pixels>, view: Bounds<gpui::Pixels>| {
            bounds.bottom() >= view.top() - px(400.) && bounds.top() <= view.bottom() + px(400.)
        };
        let visible = !virtualize
            || bounds.borrow().get(&row_id).map_or_else(
                || self.rows.borrow().0.len() <= 60,
                |b| in_range(*b, scroll.bounds()),
            );
        let measure = gpui::canvas(
            move |b, window, _| {
                bounds.borrow_mut().insert(measured.clone(), b);
                if virtualize && visible != in_range(b, scroll.bounds()) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        if !visible {
            return div()
                .relative()
                .flex_none()
                .h(px(if sub { CHILD_HEIGHT } else { ROW_HEIGHT }))
                .child(measure);
        }
        let mut line = row()
            .relative()
            .group(gpui::SharedString::from(format!("row-{row_id}")))
            .child(measure)
            .when(chosen && !open, |el| {
                el.bg(rgb(self.accent.dark)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.))
                        .bg(rgb(self.accent.light)),
                )
            })
            // A parent that is unfolded: the line to its sub-items starts under its icon.
            .when(parent && unfolded, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(INSET + 8.))
                        .top(px(29.))
                        .bottom_0()
                        .w(px(1.))
                        .bg(rgb(CONTROL_LINE)),
                )
            })
            .when(open, |el| {
                el.bg(rgb(self.accent.dark)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.))
                        .bg(rgb(self.accent.light)),
                )
            })
            .when(self.panel.is_empty(), |el| {
                el.child(self.hover.spot(open, self.accent))
            })
            .w_full()
            .h(px(if sub { CHILD_HEIGHT } else { ROW_HEIGHT - 1. }))
            .px(px(INSET))
            .gap(px(ICON_GAP));
        if sub {
            line = line.child(
                div()
                    .w(px(12.))
                    .h(px(26.))
                    .relative()
                    .ml(px(8.))
                    .top(px(-13.))
                    .border_l_1()
                    .border_b_1()
                    .border_color(rgb(CONTROL_LINE))
                    .rounded_bl(px(SMALL_RADIUS)),
            )
        }
        line = line.child(div().mr(px(4.)).child(icon(
            if pr(item) { "pr" } else { "issue" },
            if item["isDraft"] == true {
                DIM
            } else if chosen || open {
                self.accent.light
            } else {
                MUTED
            },
        )));
        if review
            || parent_issue.is_some_and(|issue| repo(issue) != repo(item))
            || (!pr(item) && !assigned_to(item, text(&self.data.viewer, "login")))
        {
            line = line.child(
                self.repo_link(repo(item), DIM, META, cx)
                    .max_w(px(if self.compact { 62. } else { 150. }))
                    .truncate(),
            )
        }
        let target = item.clone();
        line = line
            .child(label(format!("#{}", number(item)), DIM, META).flex_none())
            .child(
                label(
                    text(item, "title").to_owned(),
                    if sub { MUTED } else { FG },
                    TITLE,
                )
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .id(gpui::SharedString::from(format!("title-{row_id}")))
                .hover(|s| s.underline())
                .cursor_pointer()
                .on_click(cx.listener(move |b, _, _, cx| {
                    cx.stop_propagation();
                    b.open_item(&target, cx)
                })),
            );
        line = line.child(div().flex_1());
        let badges = self.reviewer_badges(item, &row_id, cx);
        let open_issue = !pr(item) && !review;
        line = line.child(badges).child(
            row()
                .flex_none()
                .w(px(if self.compact { 110. } else { 136. }))
                .gap(px(ICON_GAP))
                .justify_end()
                .when(open_issue, |el| {
                    el.child(self.blocked_icon(item, &row_id, cx))
                })
                .when_some(
                    statuses.get(id.as_str()).copied().unwrap_or(Some(item)),
                    |el, source| el.child(self.status_chip(source, &row_id, cx)),
                ),
        );
        let state = text(
            &item["commits"]["nodes"][0]["commit"]["statusCheckRollup"],
            "state",
        );
        line = line
            .child(
                row()
                    .flex_none()
                    .w(px(if self.compact { 32. } else { 44. }))
                    .justify_end()
                    .gap(px(10.))
                    .when(item["mergeable"] == "CONFLICTING", |el| {
                        el.child(self.conflict_badge(item, cx))
                    })
                    .when(!state.is_empty(), |el| {
                        el.child(self.pipeline_dot(item, "row-pipeline", cx))
                    }),
            )
            .child(
                div()
                    .ml(px(if self.compact { 0. } else { 6. }))
                    .opacity(if open || chosen { 1. } else { 0.6 })
                    .group_hover(format!("row-{row_id}"), |s| s.opacity(1.))
                    .child(motion::chevron(open, DIM)),
            );
        let data = item.clone();
        let hovered = item.clone();
        let fold_key = row_id.clone();
        let result = col()
            .flex_none()
            .when(!sub, |el| el.border_t_1().border_color(rgb(LINE)))
            .child(
                line.id(gpui::SharedString::from(row_id.clone()))
                    .cursor_pointer()
                    .on_mouse_move(|_, window, _| window.refresh())
                    .on_hover(cx.listener(move |b, inside: &bool, window, cx| {
                        window.refresh();
                        b.hover_task = None;
                        if *inside && !open && b.panel.is_empty() {
                            b.prefetch_detail(hovered.clone(), cx);
                        }
                    }))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.cursor = Some(row_id.clone());
                        if open {
                            b.open_row = None;
                            b.fold(&row_id, cx);
                        } else {
                            if let Some(previous) = b.open_row.take() {
                                b.fold(&previous, cx)
                            }
                            b.open_row = Some(row_id.clone());
                            b.load_detail(&data, cx);
                        }
                        cx.notify()
                    })),
            );
        result.children(self.foldable(&fold_key, open, || {
            div()
                .relative()
                .child(self.item_detail(item, review, sub, cx))
                .when(parent, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(INSET + 8.))
                            .top_0()
                            .bottom_0()
                            .w(px(1.))
                            .bg(rgb(CONTROL_LINE)),
                    )
                })
        }))
    }
    fn group(
        &self,
        name: &str,
        items: Vec<&Arc<V>>,
        review: bool,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = name.to_string();
        let closed = self.collapsed.contains(name);
        let prs = items.iter().filter(|v| pr(v)).count();
        let issues = items.len() - prs;
        let group = card().child(
            row()
                .id(gpui::SharedString::from(key.clone()))
                .cursor_pointer()
                .bg(rgb(SURFACE))
                .px(px(INSET))
                .gap(px(7.))
                .h(px(ROW_HEIGHT))
                .child(motion::chevron(!closed, DIM))
                .child(
                    self.repo_link(&key, FG, 14., cx)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(div().flex_1())
                .when(issues > 0, |el| {
                    el.child(label(format!("{issues} Issues"), MUTED, 12.))
                })
                .when(prs > 0, |el| {
                    el.child(label(format!("{prs} PRs"), MUTED, 12.))
                })
                .on_click(cx.listener(move |b, _, _, cx| {
                    if !b.collapsed.contains(&key) {
                        b.fold(&format!("group-{key}"), cx)
                    }
                    toggle(&mut b.collapsed, &key);
                    cx.notify()
                })),
        );
        let body = self.foldable(&format!("group-{name}"), !closed, || {
            self.group_body(name, &items, review, statuses, cx)
        });
        group.children(body)
    }
    fn group_body(
        &self,
        name: &str,
        items: &[&Arc<V>],
        review: bool,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut group = col().w_full();
        let grouped = self.preferences.group_bots();
        let (children, nested) = if review {
            Default::default()
        } else {
            links(
                &items
                    .iter()
                    .copied()
                    .filter(|i| !grouped || !dependency(i))
                    .collect::<Vec<_>>(),
            )
        };
        for item in items {
            let id = text(item, "id");
            if (grouped && dependency(item)) || nested.contains(id) {
                continue;
            }
            let pulls = children.get(id);
            group = group.child(self.item(item, review, None, pulls.is_some(), statuses, cx));
            if let Some(pulls) = pulls {
                for child in pulls {
                    group = group.child(self.item(child, false, Some(item), false, statuses, cx))
                }
                group = group.child(div().h(px(1.)))
            }
        }
        let deps: Vec<_> = items.iter().filter(|i| dependency(i)).collect();
        if grouped && !deps.is_empty() {
            let key = format!("deps{name}");
            let shown = self.expanded.contains(&key);
            let failures = deps
                .iter()
                .filter(|v| {
                    v["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] == "FAILURE"
                })
                .count();
            group = group.child(
                row()
                    .id(gpui::SharedString::from(key.clone()))
                    .cursor_pointer()
                    .bg(rgb(HOVER))
                    .h(px(40.))
                    .px(px(INSET))
                    .gap(px(10.))
                    .child(icon("package", MUTED))
                    .child("Dependency Updates")
                    .child(div().flex_1())
                    .when(failures > 0, |el| {
                        el.child(label(format!("{failures} failed"), RED, 12.))
                    })
                    .child(label(format!("{} PRs", deps.len()), MUTED, 12.))
                    .child(motion::chevron(shown, DIM))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if b.expanded.contains(&key) {
                            b.fold(&key, cx)
                        }
                        toggle(&mut b.expanded, &key);
                        cx.notify()
                    })),
            );
            group = group.children(self.foldable(&format!("deps{name}"), shown, || {
                let mut list = col().w_full();
                for item in &deps {
                    list = list.child(self.item(item, review, None, false, statuses, cx))
                }
                list
            }));
        }
        group
    }
    fn home(&self, cx: &mut Context<Self>) -> Div {
        let data = &self.dashboard_data();
        let prs = data.assigned.iter().filter(|i| pr(i)).count();
        let mut filters = row().h(px(BUTTON_HEIGHT)).gap(px(ICON_GAP));
        for (idx, count) in [
            format!("{} Issues", data.assigned.len() - prs),
            format!("{prs} Pull Requests"),
            format!("{} Reviews", data.reviews.len()),
        ]
        .into_iter()
        .enumerate()
        {
            if idx > 0 {
                filters = filters.child(label("·", DIM, 13.))
            }
            filters = filters.child(
                div()
                    .child(motion::count(
                        label(
                            count,
                            if self.filter == idx + 1 { FG } else { MUTED },
                            CONTROL,
                        )
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|s| s.text_color(rgb(FG))),
                        idx,
                        [data.assigned.len() - prs, prs, data.reviews.len()][idx],
                    ))
                    .id(("filter", idx))
                    .cursor_pointer()
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.filter = if b.filter == idx + 1 { 0 } else { idx + 1 };
                        cx.notify()
                    })),
            );
        }
        // Page actions sit on the todo page itself, right of the filters.
        let reloading = self.busy && self.api.is_some();
        let refresh = ghost()
            .id("refresh")
            .when(reloading, |el| {
                el.tab_stop(false)
                    .cursor_default()
                    .child(motion::spin(icon("refresh", MUTED)))
            })
            .when(!reloading, |el| el.child(icon("refresh", MUTED)))
            .w(px(BUTTON_HEIGHT))
            .px_0()
            .justify_center()
            .side_tip("refresh", self, cx, || tooltip_label("Refresh", FG))
            .when(!reloading && self.api.is_some(), |el| {
                el.on_click(cx.listener(|b, _, _, cx| b.action("refresh", cx)))
            });
        let actions = row()
            .gap(px(CONTROL_GAP))
            .child(
                button("New issue")
                    .id("plus")
                    .when(self.api.is_some(), |el| {
                        el.on_click(cx.listener(|b, _, _, cx| b.action("plus", cx)))
                    }),
            )
            .child(refresh);
        let mut body = col().gap(px(GROUP_GAP)).child(
            row()
                .mb(px(4.))
                .child(filters)
                .child(div().flex_1())
                .child(actions),
        );
        let statuses = self.status_sources();
        let grouped = filtered_groups(data, self.filter, self.preferences.group_bots());
        for section in self.preferences.order {
            use preferences::Section::*;
            match section {
                Reviews if matches!(self.filter, 0 | 3) && !data.reviews.is_empty() => {
                    body = body.child(self.group(
                        "Review requested",
                        data.reviews.iter().collect(),
                        true,
                        &statuses,
                        cx,
                    ));
                }
                Assigned | Other if self.filter != 3 => {
                    for ((other, name), rows) in &grouped {
                        if *other != (section == Other) {
                            continue;
                        }
                        let items = rows.clone();
                        if !items.is_empty() {
                            body = body.child(self.group(name, items, false, &statuses, cx));
                        }
                    }
                }
                _ => {}
            }
        }
        body
    }
    fn review_page(&self, width: f32, cx: &mut Context<Self>) -> Div {
        if let Some(item) = self.tabs.review_item() {
            return self.workspace(item, width, cx);
        }
        let mut area = col()
            .mt(px(48.))
            .w_full()
            .max_w(px(500.))
            .mx_auto()
            .items_center()
            .child(
                label("Start review", FG, 24.)
                    .font_weight(FontWeight::BOLD)
                    .line_height(px(36.)),
            )
            .child(label("Search pull requests awaiting your review.", MUTED, 14.).mt(px(12.)))
            .child(
                row()
                    .w_full()
                    .h(px(46.))
                    .mt(px(22.))
                    .bg(rgb(BG))
                    .border_1()
                    .border_color(rgb(if self.search_active {
                        self.accent.base
                    } else {
                        CONTROL_LINE
                    }))
                    .rounded(px(BUTTON_RADIUS))
                    .px(px(INSET))
                    .when(self.search_active, |el| {
                        el.shadow(vec![gpui::BoxShadow {
                            inset: false,
                            color: gpui::rgba((self.accent.base << 8) | 0x35).into(),
                            offset: Default::default(),
                            blur_radius: px(0.),
                            spread_radius: px(3.),
                        }])
                    })
                    .id("review-input")
                    .cursor_text()
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.search_active = true;
                        b.autofocus = Some(Field::Query);
                        cx.notify()
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .child(self.input(Field::Query)),
                    ),
            );
        let suggested = self.query.trim().is_empty();
        let matches = self.matches();
        if suggested && matches.len() > 0 {
            area = area.child(
                row()
                    .w_full()
                    .mt(px(18.))
                    .gap(px(7.))
                    .child(icon("review-tab", MUTED))
                    .child(label("Suggested reviews", MUTED, 13.).font_weight(FontWeight::MEDIUM)),
            );
        }
        {
            let empty = matches.len() == 0;
            let mut results = card()
                .mt(px(6.))
                .w_full()
                .p(px(4.))
                .border_color(rgb(CONTROL_LINE));
            for (idx, item) in matches.enumerate() {
                let v = item.clone();
                results = results.child(
                    row()
                        .id(("result", idx))
                        .cursor_pointer()
                        .rounded(px(SMALL_RADIUS))
                        .h(px(62.))
                        .px(px(10.))
                        .gap(px(10.))
                        .when(idx == self.result_index, |el| el.bg(rgb(self.accent.dark)))
                        .hover(|s| s.bg(rgb(self.accent.dark)))
                        .child(self.avatar(&item["author"]).size(px(30.)))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    label(text(item, "title").to_string(), FG, 13.)
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(
                                    label(
                                        format!(
                                            "{} #{} · @{}",
                                            repo(item),
                                            number(item),
                                            text(&item["author"], "login")
                                        ),
                                        MUTED,
                                        12.,
                                    )
                                    .truncate(),
                                ),
                        )
                        .on_click(cx.listener(move |b, _, _, cx| b.open_review(v.clone(), cx))),
                )
            }
            if empty {
                results = results.child(
                    label(
                        if self.busy {
                            "Loading pull requests …"
                        } else if suggested {
                            "No pending review requests"
                        } else {
                            "No results"
                        },
                        MUTED,
                        13.,
                    )
                    .p(px(12.)),
                )
            }
            area = area.child(results)
        }
        area
    }
    fn matches(&self) -> impl ExactSizeIterator<Item = &V> {
        let query = self.query.trim().to_lowercase();
        let mut results: Vec<_> = self
            .data
            .reviews
            .iter()
            .map(Arc::as_ref)
            .filter(|i| {
                query.is_empty()
                    || format!(
                        "{}#{} {} {} {}",
                        repo(i),
                        number(i),
                        text(i, "title"),
                        text(i, "url"),
                        text(&i["author"], "login")
                    )
                    .to_lowercase()
                    .contains(&query)
            })
            .collect();
        if query.is_empty() {
            results.sort_by(|a, b| {
                (a["isDraft"] == true)
                    .cmp(&(b["isDraft"] == true))
                    .then_with(|| text(b, "updatedAt").cmp(text(a, "updatedAt")))
            });
            results.truncate(5);
        }
        results.into_iter()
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
                if self.panel.is_empty() {
                    self.result_index = 0;
                    self.search_active = false;
                    self.query.clear()
                } else {
                    self.panel.clear()
                }
            }
            "plus" => {
                self.form = Default::default();
                self.options_open = false;
                self.autofocus = Some(Field::Title);
                self.load_panel(
                    "issue",
                    "/user/repos?sort=pushed&per_page=100".into(),
                    None,
                    cx,
                )
            }
            "profile" => self.open_profile(cx),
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
                    Ok(_) => {}
                    Err(e) => b.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn select_model(&mut self, cx: &mut Context<Self>) {
        self.model = text(&self.settings["models"], &self.provider).into();
        if self.provider == "claude" && self.settings["options"]["claude"].is_null() {
            self.setting_request(json!({"action":"claudemodels"}), cx)
        }
    }
    fn overlay(&self, viewport: gpui::Size<gpui::Pixels>, cx: &mut Context<Self>) -> Div {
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

        self.settings_drawer(cx)
    }
    fn init_fields(&mut self, cx: &mut Context<Self>) {
        for (field, placeholder, multiline) in FIELDS {
            let entity = cx.new(|cx| {
                let mut t = textfield::TextField::new(placeholder, multiline, cx);
                t.plain = matches!(field, Field::Query | Field::Prompt);
                t.max_height = matches!(field, Field::Body | Field::Prompt | Field::CommitMessage)
                    .then_some(px(200.));
                t.min_height = match field {
                    Field::Body | Field::Comment | Field::CommitMessage => 120.,
                    Field::Summary => 96.,
                    Field::Prompt => chat::PROMPT_HEIGHT,
                    _ => 72.,
                };
                t
            });
            cx.observe(&entity, move |b, e, cx| {
                let text = e.read(cx).text().to_owned();
                if *b.slot(field) != text {
                    *b.slot(field) = text;
                    b.field_changed(field, cx);
                    cx.notify()
                }
            })
            .detach();
            self.fields.insert(field, entity);
        }
    }
    fn slot(&mut self, field: Field) -> &mut String {
        match field {
            Field::Prompt => &mut self.chat_mut().prompt,
            Field::ChatTitle => &mut self.chat.rename,
            Field::ChatSearch => &mut self.chat_mut().search,
            Field::CommitMessage => &mut self.chat_mut().commit_message,
            Field::GitMessage => &mut self.chat_mut().message,
            Field::BaseBranch => &mut self.chat_mut().base,
            Field::RepoName => &mut self.chat.repo_name,
            Field::Title => &mut self.form.title,
            Field::Body => &mut self.form.body,
            Field::Comment => &mut self.comment.body,
            Field::Summary => &mut self.tabs.review_mut().summary,
            Field::Note => &mut self.tabs.review_mut().note,
            Field::Query => &mut self.query,
            Field::Blocker => match self.edits.open.as_mut() {
                Some(e) => &mut e.query,
                None => &mut self.scratch,
            },
            Field::IssueBlocker => &mut self.form.blocked_query,
        }
    }
    fn field_changed(&mut self, field: Field, cx: &mut Context<Self>) {
        match field {
            Field::CommitMessage => self.chat_mut().edit_commit_message(),
            Field::Prompt if self.chat_mut().prompt.ends_with('@') => {
                self.chat_mut().prompt.pop();
                self.chat_mut().search.clear();
                self.chat_mut().menu = "context";
                self.autofocus = Some(Field::ChatSearch);
            }
            Field::Query => {
                self.search_active = true;
                self.result_index = 0
            }
            Field::Blocker => {
                if let Some(e) = self.edits.open.as_mut() {
                    e.loaded = None;
                    self.load_editor(cx)
                }
            }
            Field::IssueBlocker => self.search_blockers(cx),
            _ => {}
        }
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
            (nav.drawn.len(), nav.index)
        };
        if len == 0 {
            return false;
        }
        match key {
            "down" => self.nav.borrow_mut().index = Some(index.map_or(0, |i| (i + 1).min(len - 1))),
            "up" => self.nav.borrow_mut().index = Some(index.map_or(0, |i| i.saturating_sub(1))),
            "enter" => {
                let Some(i) = index else { return false };
                let act = self.nav.borrow().drawn.get(i).cloned();
                if let Some(act) = act {
                    act(self, cx)
                }
            }
            _ => return false,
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
        let rows = &guard.1;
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
                self.open_item(&item, cx)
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
        if self.tabs.current().is_none()
            && self.tab == 1
            && self.tabs.review_item().is_none()
            && self.panel.is_empty()
            && self.autofocus.is_none()
            && self.focus.as_ref().is_some_and(|f| f.is_focused(window))
        {
            self.autofocus = Some(Field::Query)
        }
        if let Some(field) = self.autofocus.take() {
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
        if self.media.viewer.is_some() {
            self.image_key(&e.keystroke.key, cx);
            cx.stop_propagation();
            return;
        }
        let typing = self.field_focused(window, cx);
        let k = &e.keystroke;
        if typing.is_none()
            && k.key == "c"
            && (k.modifiers.control || k.modifiers.platform)
            && let Some(s) = &self.text_sel
        {
            let text = s.text();
            if !text.is_empty() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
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
            self.send_chat(false, cx);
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
                    | Field::Prompt
                    | Field::ChatTitle
                    | Field::ChatSearch
                    | Field::CommitMessage
                    | Field::GitMessage
                    | Field::BaseBranch
                    | Field::RepoName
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
                (Field::Query, "up" | "down" | "enter") | (_, "escape") => {}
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
        if self.tab == 1 && self.tabs.review_item().is_none() {
            self.search_active = true;
            if !matches!(k.key.as_str(), "up" | "down" | "enter") {
                self.result_index = 0;
            }
            match k.key.as_str() {
                "up" => self.result_index = self.result_index.saturating_sub(1),
                "down" => {
                    self.result_index =
                        (self.result_index + 1).min(self.matches().count().saturating_sub(1))
                }
                "backspace" => {
                    self.query.pop();
                }
                "enter" => {
                    let item = self.matches().nth(self.result_index).cloned();
                    if let Some(item) = item {
                        self.open_review(item, cx)
                    }
                }
                "space" => self.query.push(' '),
                "v" if k.modifiers.control => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                        self.query.push_str(t.trim())
                    }
                }
                _ => {
                    if let Some(c) = &k.key_char {
                        self.query.push_str(c)
                    } else if k.key.len() == 1 {
                        self.query.push_str(&k.key)
                    }
                }
            }
        } else {
            if self.tab == 0 && self.list_key(&k.key, cx) {
                return;
            }
            match k.key.as_str() {
                "n" if self.tab == 0 => self.action("plus", cx),
                "r" => self.manual_refresh(cx),
                "?" => self.action("help", cx),
                "left" | "right" => self.action(&k.key, cx),
                _ => {}
            }
        }
        cx.notify()
    }
}
fn toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_owned());
    }
}
impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = 2. * (CONTENT_INSET + CONTENT_BORDER);
        let content_width = f32::from(window.viewport_size().width)
            - SIDEBAR_WIDTH
            - CONTENT_INSET
            - 2. * CONTENT_BORDER;
        self.compact = content_width < 800.;
        let root = col()
            .relative()
            .track_focus(self.focus.as_ref().unwrap())
            .on_key_down(cx.listener(Self::key))
            // A click anywhere drops a text selection; selectable text sets a new one.
            .capture_any_mouse_down(cx.listener(|b, _, _, cx| {
                if b.text_sel.take().is_some() {
                    cx.notify()
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|b, _, _, _| {
                    if let Some(s) = b.text_sel.as_mut() {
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
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(FG))
            .font_family("Geist")
            .text_size(px(14.))
            .line_height(px(20.));
        if self.api.is_none() {
            return root
                .child(ambient::scene(false, self.accent))
                .child(self.login_screen(window, cx));
        }
        self.sync_tabs(cx);
        self.sync_worktree(cx);
        self.media.next_frame();
        self.sync_fields(window, cx);
        {
            let menu = self.open_menu();
            let nav = self.nav.get_mut();
            nav.drawn = std::mem::take(&mut nav.picks);
            if nav.menu != menu {
                nav.menu = menu;
                nav.index = None;
                nav.drawn.clear()
            }
        }
        {
            let rows = self.rows.get_mut();
            rows.1 = std::mem::take(&mut rows.0);
        }
        if self.tabs.current().is_none() {
            self.follow_cursor(window);
        }
        if window.is_window_active()
            && let Some(id) = self.tabs.chat_id()
        {
            self.read_chat(id, cx);
        }
        let closing = self.closing_layer(window, cx);
        let detail = self.tabs.current();
        let page_id = detail.map_or(self.tab, |t| t.id + 5);
        let (scroll, fade) = detail.map_or(
            (&self.scroll[self.tab], self.page_scroll[self.tab].clone()),
            |t| (&t.scroll, t.fade.clone()),
        );
        if self.tabs.chat_id().is_some() && scroll.max_offset().y + scroll.offset().y <= px(1.) {
            scroll.scroll_to_bottom();
        }
        let wide = self.tabs.review_item().is_some() || self.tabs.changes_id().is_some();
        let chat_open = self.tabs.chat_id().is_some() || (detail.is_none() && self.tab == 4);
        let mut main = col()
            .w_full()
            .when(wide, |el| {
                el.h(window.viewport_size().height + px(132. - frame - self.tabs.height()))
            })
            .max_w(px(if wide {
                1752.
            } else if detail.is_some() {
                1192.
            } else {
                912.
            }))
            .mx_auto()
            .py(px(32.))
            .gap(px(GROUP_GAP));
        if let Some(e) = self.error {
            main = main.child(label(e, RED, 13.))
        }
        if self.tabs.changes_id().is_some() {
            main = main.child(self.changes_page(content_width, cx));
        } else if wide {
            let state = self.tabs.review();
            if state.close_blocked && (state.unsaved() || state.sending) {
                main = main.child(label(
                    "Finish or clear your review drafts before closing this tab.",
                    GOLD,
                    13.,
                ));
            }
            if let Some(msg) = state.warning {
                main = main.child(label(msg, RED, 13.));
            }
            main = main.child(self.review_page(content_width, cx));
        } else if chat_open {
            main = main.child(self.chat_page(cx));
        } else if let Some(t) = detail {
            main = main.child(self.tab_page(t, cx));
        } else if self.tab == 2 && self.loading_runs && self.runs.is_empty() {
            main = main.child(motion::loading(skeleton(true)));
        } else {
            main = main.child(motion::reveal(match self.tab {
                1 => self.review_page(content_width, cx),
                2 => self.actions(cx),
                3 => self.notifications_page(cx),
                _ => self.home(cx),
            }))
        }
        let content = col()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(rgb(BG))
            .border(px(CONTENT_BORDER))
            .border_color(rgb(LINE))
            .rounded(px(DIALOG_RADIUS))
            .child(ambient::scene(
                wide || (detail.is_none() && self.tab == 1),
                self.accent,
            ))
            .when(detail.is_none() && self.tab == 0, |el| {
                el.children(self.push_banners(cx).map(|banners| {
                    col()
                        .flex_none()
                        .pl(px(24.))
                        .pr(px(38.))
                        .pt(px(20.))
                        .child(banners.w_full().max_w(px(912.)).mx_auto())
                }))
            })
            .when(self.tabs.chat_id().is_some(), |el| {
                el.child(self.chat_header(cx))
            })
            .child(
                div()
                    .id(("page", page_id))
                    .track_scroll(scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pl(px(24.))
                    .pr(px(if wide { 34. } else { 38. }))
                    .child(motion::page(main, page_id)),
            )
            .when(chat_open, |el| {
                el.child(self.chat_footer(
                    f32::from(window.viewport_size().height) - self.tabs.height(),
                    cx,
                ))
            })
            .when(detail.is_some() || self.tab != 1 || wide, |el| {
                el.child(workspace::page_scroll_track(scroll, fade, cx))
            });
        root.children(self.tab_strip(f32::from(window.viewport_size().width), cx))
            .child(
                row()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(rgb(SURFACE))
                    .p(px(CONTENT_INSET))
                    .pl(px(SIDEBAR_WIDTH))
                    .child(content)
                    .child(self.sidebar(cx)),
            )
            .when(!self.panel.is_empty(), |el| {
                el.child(self.overlay_layer(window, cx))
            })
            .children(closing)
            .children(self.lightbox(window.viewport_size(), cx))
    }
}
impl Board {
    /// Starts closing a foldable section and redraws until it is shut.
    fn fold(&mut self, key: &str, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        self.folding
            .insert(key.to_owned(), std::time::Instant::now());
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            for _ in 0..16 {
                executor.timer(std::time::Duration::from_millis(16)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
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
        if matches!(self.panel.as_str(), "profile" | "finish") {
            self.overlay(window.viewport_size(), cx).into_any_element()
        } else {
            motion::backdrop(self.overlay(window.viewport_size(), cx)).into_any_element()
        }
    }
    /// A panel that just closed fades and slides out instead of vanishing.
    fn closing_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.panel != self.last_panel {
            self.leaving = if self.panel.is_empty() && !self.last_panel.is_empty() {
                Some((self.last_panel.clone(), std::time::Instant::now()))
            } else {
                None
            };
            self.last_panel = self.panel.clone();
        }
        let (name, start) = self.leaving.clone()?;
        let p = if cx.reduce_motion() {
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
    gpui_platform::application().run(|cx: &mut App| {
        let _ = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("Geist400.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("Geist500.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("Geist600.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("Geist700.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("GeistMono400.ttf")),
            std::borrow::Cow::Borrowed(include_bytes!("GeistMono600.ttf")),
        ]);
        textfield::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1160.), px(800.)), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(540.), px(360.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Gitboard".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Board::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true)
    })
}
