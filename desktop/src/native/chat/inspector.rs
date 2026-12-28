use super::*;
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy, PartialEq)]
enum Tab {
    #[default]
    Changes,
    Preview,
    Workers,
    Details,
}

#[derive(Default)]
pub(crate) struct Inspector {
    pub(super) url: Option<String>,
    pub(super) navigation: u64,
    pub(super) live_components: components::Document,
    pub(super) component_tabs: HashMap<String, usize>,
    pub(super) graph_cursor: Option<(String, usize)>,
    pub(super) selections: HashMap<String, HashSet<usize>>,
    pub(super) device_width: Option<f32>,
    pub(super) commit_editors: HashMap<String, gpui::Entity<textfield::TextField>>,
    opened: HashSet<String>,
    open: bool,
    slide: Option<(Instant, f32)>,
    width: Option<f32>,
    pub(super) collapsed: HashSet<String>,
    tab: Tab,
    started: Option<Instant>,
    duration: Option<Duration>,
    pub(super) last: ai::chat_cli::RunInfo,
}

pub(super) const RESIZE_WIDTH: f32 = 8.;
struct ResizeInspector(u64);

impl gpui::Render for ResizeInspector {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn sidebar_width(available: f32, requested: Option<f32>) -> f32 {
    let (default, max) = if available < 850. {
        (410., available.max(0.))
    } else {
        ((available * 0.36).clamp(340., 580.), available - 450.)
    };
    requested.unwrap_or(default).clamp(300_f32.min(max), max)
}

#[test]
fn sidebar_fits_small_windows_and_keeps_chat_visible_when_docked() {
    assert_eq!(sidebar_width(250., Some(500.)), 250.);
    assert_eq!(sidebar_width(700., None), 410.);
    assert_eq!(sidebar_width(1100., Some(90.)), 300.);
    assert_eq!(sidebar_width(1100., Some(900.)), 650.);
    assert_eq!(sidebar_width(1400., Some(690.)), 690.);
}

#[test]
fn sidebar_reverses_without_jumping_and_finishes_at_each_edge() {
    let mut panel = Inspector::default();
    let start = Instant::now();
    let duration = Duration::from_millis(motion::DIALOG_MS);
    assert_eq!(panel.visible_fraction(start), 0.);
    panel.set_open(true, start);
    assert_eq!(panel.visible_fraction(start + duration), 1.);
    let halfway = start + duration / 2;
    let visible = panel.visible_fraction(halfway);
    assert!(visible > 0. && visible < 1.);
    panel.set_open(false, halfway);
    assert_eq!(panel.visible_fraction(halfway), visible);
    assert!(panel.visible_fraction(start + duration) < visible);
    assert_eq!(panel.visible_fraction(halfway + duration), 0.);
}

impl Inspector {
    fn visible_fraction(&self, now: Instant) -> f32 {
        let target = if self.open { 1. } else { 0. };
        let Some((start, from)) = self.slide else {
            return target;
        };
        let elapsed = now.duration_since(start).as_secs_f32() * 1000.;
        let t = (elapsed / motion::DIALOG_MS as f32).min(1.);
        target + (from - target) * (1. - t).powi(3)
    }

    fn set_open(&mut self, open: bool, now: Instant) {
        if self.open != open {
            self.slide = Some((now, self.visible_fraction(now)));
            self.open = open;
        }
    }

    pub(super) fn open_changes(&mut self) {
        self.set_open(true, Instant::now());
        self.tab = Tab::Changes;
    }
    pub(super) fn open_run(&mut self, agents: bool) {
        self.set_open(true, Instant::now());
        self.tab = if agents { Tab::Workers } else { Tab::Details };
    }
    pub(crate) fn open_url(&mut self, url: String) {
        self.device_width = None;
        self.navigation = self.navigation.wrapping_add(1);
        self.url = Some(url);
        self.set_open(true, Instant::now());
        self.tab = Tab::Preview;
    }

    pub(super) fn update_components(&mut self, text: &str, live: bool) {
        let doc = components::Document::parse(text, live);
        for (id, url) in doc.previews() {
            if self.opened.insert(id.to_owned()) {
                self.open_url(url);
            }
        }
        self.live_components = doc;
    }

    pub(super) fn start(&mut self) {
        self.opened.clear();
        self.live_components = Default::default();
        self.started = Some(Instant::now());
        self.duration = None;
        self.last = Default::default();
    }

    pub(super) fn finish(&mut self, info: &ai::chat_cli::RunInfo) {
        self.duration = self.started.take().map(|t| t.elapsed());
        self.last = info.clone();
    }
}

fn section(name: &'static str) -> Div {
    label(name, FG, 13.)
        .font_weight(FontWeight::SEMIBOLD)
        .mt(px(6.))
}

fn field(name: &'static str, value: impl Into<String>) -> Div {
    row()
        .items_start()
        .gap(px(8.))
        .flex_none()
        .child(label(name, MUTED, 12.).w(px(90.)).flex_none())
        .child(
            label(value.into(), FG, 12.)
                .flex_1()
                .min_w_0()
                .whitespace_normal(),
        )
}

fn empty(message: &'static str) -> Div {
    label(message, MUTED, 13.).whitespace_normal().p(px(16.))
}

impl Board {
    pub(super) fn inspector_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.conversation().inspector.open;
        ghost()
            .id("toggle-inspector")
            .size(px(30.))
            .px_0()
            .justify_center()
            .when(open, |el| el.bg(rgb(ACTIVE)))
            .child(icon("inspector", if open { self.accent.light } else { MUTED }).size(px(17.)))
            .side_tip("toggle-inspector", self, cx, move || {
                tooltip_label(
                    if open {
                        "Hide chat details"
                    } else {
                        "Show chat details"
                    },
                    FG,
                )
            })
            .on_click(cx.listener(move |b, _, _, cx| {
                b.chat_mut().inspector.set_open(!open, Instant::now());
                b.hover_tip("toggle-inspector", false, cx);
                cx.notify();
            }))
    }

    pub(crate) fn chat_inspector(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let t = self.conversation();
        let state = &t.inspector;
        let target = if state.open { 1. } else { 0. };
        let visible = if cx.reduce_motion() {
            target
        } else {
            state.visible_fraction(Instant::now())
        };
        if visible != target {
            window.request_animation_frame();
        }
        if visible == 0. {
            return None;
        }
        let info = if t.cancel.is_some() {
            &t.partial.info
        } else {
            &state.last
        };
        let narrow = width < 850.;
        let size = sidebar_width(width, state.width);
        // Keep the panel at full width while the chat takes up the hidden portion.
        let offset = px(size * (visible - 1.));
        let id = t.id;
        let handle = div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(RESIZE_WIDTH))
            .id("resize-chat-inspector")
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .hover(|style| style.border_l_2().border_color(rgb(self.accent.base)))
            .on_drag(ResizeInspector(id), |drag, _, _, cx| {
                cx.new(|_| ResizeInspector(drag.0))
            });
        let mut tabs = row()
            .h(px(43.))
            .flex_none()
            .px(px(if size < 390. { 4. } else { 10. }))
            .gap(px(2.))
            .border_b_1()
            .border_color(rgb(LINE));
        for (tab, caption) in [
            (Tab::Changes, "Changes"),
            (Tab::Preview, "Preview"),
            (
                Tab::Workers,
                if size < 340. { "Agents" } else { "Sub-agents" },
            ),
            (Tab::Details, "Details"),
        ] {
            let selected = state.tab == tab;
            let count = match tab {
                Tab::Changes => t.live.file_count(),
                Tab::Workers => info.workers.len(),
                Tab::Details | Tab::Preview => 0,
            };
            tabs = tabs.child(
                row()
                    .id(caption)
                    .h_full()
                    .gap(px(5.))
                    .px(px(if size < 390. { 4. } else { 7. }))
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(rgb(if selected { self.accent.base } else { SURFACE }))
                    .hover(|el| el.bg(rgb(HOVER)))
                    .child(
                        label(caption, if selected { FG } else { MUTED }, 12.)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .when(count > 0 && size >= 405., |el| {
                        el.child(
                            label(count.to_string(), MUTED, 11.)
                                .rounded_full()
                                .px(px(5.))
                                .bg(rgb(ACTIVE)),
                        )
                    })
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.chat_mut().inspector.tab = tab;
                        cx.notify()
                    })),
            );
        }
        tabs = tabs.child(div().flex_1()).child(
            ghost()
                .id("close-inspector")
                .size(px(24.))
                .px_0()
                .child(icon("close", MUTED))
                .on_click(cx.listener(|b, _, _, cx| {
                    b.chat_mut().inspector.set_open(false, Instant::now());
                    cx.notify()
                })),
        );
        let body = match state.tab {
            Tab::Preview => self.component_preview(t, cx),
            Tab::Changes => self.inspector_changes(t, cx),
            Tab::Workers => {
                let mut list = col()
                    .id(("chat-workers", t.id))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(14.))
                    .gap(px(10.));
                if info.workers.is_empty() {
                    list = list.child(empty("No sub-agents reported for this run."));
                }
                for (i, worker) in info.workers.values().enumerate() {
                    let (status, color) = match worker.status.as_str() {
                        "completed" => ("Completed", GREEN),
                        "errored" | "failed" | "notFound" => ("Failed", RED),
                        "interrupted" | "stopped" | "shutdown" => ("Stopped", MUTED),
                        _ if t.cancel.is_none() => ("No final status", MUTED),
                        "running" => ("Running", self.accent.light),
                        _ => ("Waiting", GOLD),
                    };
                    let mut entry = card().p(px(12.)).gap(px(8.)).child(
                        row()
                            .gap(px(6.))
                            .child(dot(color))
                            .child(
                                label(format!("Agent {}", i + 1), FG, 13.)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(div().flex_1())
                            .child(label(status, color, 12.)),
                    );
                    if !worker.model.is_empty() {
                        entry = entry.child(label(worker.model.clone(), DIM, 12.));
                    }
                    if !worker.task.is_empty() {
                        entry =
                            entry.child(label(worker.task.clone(), FG, 13.).whitespace_normal());
                    }
                    if !worker.activity.is_empty() {
                        entry = entry
                            .child(label(worker.activity.clone(), MUTED, 12.).whitespace_normal());
                    }
                    list = list.child(entry);
                }
                col().flex_1().min_h_0().child(list)
            }
            Tab::Details => {
                let (_, status, color) = t.agent_status();
                let (provider, model) = t
                    .followups
                    .as_ref()
                    .map(|f| (f.provider.as_str(), f.model.as_str()))
                    .or_else(|| {
                        t.turns
                            .iter()
                            .rev()
                            .find_map(|turn| turn.run.as_ref())
                            .map(|r| (r.provider.as_str(), r.model.as_str()))
                    })
                    .unwrap_or_else(|| self.chat_model(t));
                let mut list = col()
                    .id(("chat-details", t.id))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(16.))
                    .gap(px(10.))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(dot(color))
                            .child(label(status, color, 13.).font_weight(FontWeight::SEMIBOLD)),
                    )
                    .child(section("Agent"))
                    .child(field(
                        "Provider",
                        if provider.is_empty() {
                            "Not connected"
                        } else {
                            provider
                        },
                    ))
                    .child(field(
                        "Model",
                        if !info.model.is_empty() {
                            &info.model
                        } else if model.is_empty() {
                            "Default"
                        } else {
                            model
                        },
                    ))
                    .child(field(
                        "Access",
                        if t.has_full_access(self.preferences.agent_full_access) {
                            "Full access"
                        } else if t.mode == Mode::Agent && t.folder.is_some() {
                            "Local folder"
                        } else if t.mode == Mode::Agent {
                            "Worktree"
                        } else {
                            "Read only"
                        },
                    ))
                    .child(field("Messages", t.turns.len().to_string()));
                if let Some(duration) = state
                    .duration
                    .or_else(|| state.started.map(|s| s.elapsed()))
                {
                    let secs = duration.as_secs();
                    list = list.child(field(
                        "Run time",
                        format!("{}m {:02}s", secs / 60, secs % 60),
                    ));
                }
                if let Some((input, output)) = info.tokens {
                    list = list.child(field("Tokens", format!("{input} in · {output} out")));
                }
                if t.folder.is_some() || t.project.is_some() {
                    list = list.child(section("Workspace"));
                }
                if let Some(project) = &t.project {
                    list = list.child(field("Repository", project.name.clone()));
                }
                if let Some(path) = t
                    .folder
                    .as_ref()
                    .or_else(|| t.project.as_ref().map(|p| &p.path))
                {
                    let folder = path.clone();
                    list = list.child(
                        field("Local folder", path.display().to_string()).child(
                            ghost()
                                .id("open-chat-folder")
                                .size(px(24.))
                                .px_0()
                                .justify_center()
                                .child(icon("folder", MUTED))
                                .side_tip("open-chat-folder", self, cx, || {
                                    tooltip_label("Open folder", FG)
                                })
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    if folder.is_dir() {
                                        cx.open_with_system(&folder);
                                    } else {
                                        b.error = Some("The selected folder is unavailable.");
                                        cx.notify();
                                    }
                                })),
                        ),
                    );
                }
                if let Some(tree) = &t.tree {
                    let path = tree.path.clone();
                    list = list
                        .child(field("Branch", tree.branch.clone()))
                        .child(field("Base", tree.base.clone()))
                        .child(field("Worktree", path.display().to_string()))
                        .child(
                            row().child(
                                button("Open folder")
                                    .id("inspector-folder")
                                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
                            ),
                        );
                }
                if !t.links.is_empty() {
                    list = list.child(section("Sources"));
                    for link in &t.links {
                        list = list
                            .child(label(context::display(link), MUTED, 12.).whitespace_normal());
                    }
                }
                col().flex_1().min_h_0().child(list)
            }
        };
        Some(
            col()
                .flex_none()
                .w(px(size))
                .max_w_full()
                .h_full()
                .overflow_hidden()
                .occlude()
                .border_l_1()
                .border_color(rgb(LINE))
                .bg(rgb(SURFACE))
                .when(narrow, |el| el.absolute().top_0().right(offset).shadow_lg())
                .when(!narrow, |el| el.mr(offset))
                .on_drag_move(cx.listener(
                    move |b, event: &gpui::DragMoveEvent<ResizeInspector>, _, cx| {
                        if event.drag(cx).0 == id && b.conversation().id == id {
                            let requested =
                                f32::from(event.bounds.right() - event.event.position.x)
                                    + RESIZE_WIDTH / 2.;
                            b.chat_mut().inspector.width =
                                Some(sidebar_width(width, Some(requested)));
                            cx.notify();
                        }
                    },
                ))
                .child(tabs)
                .child(body)
                .child(handle),
        )
    }
}

#[test]
fn preview_opens_once_per_id_per_run_and_respects_manual_navigation() {
    let mut inspector = Inspector::default();
    let text = r#"```diffy
{"id":"test","title":"Tests","target":"preview"}
{"type":"web","url":"https://example.com"}
```"#;
    inspector.start();
    inspector.update_components(&text.replace("preview", "inline"), true);
    assert!(!inspector.open);
    inspector.update_components(text, true);
    assert!(inspector.open && inspector.tab == Tab::Preview);
    assert_eq!(inspector.url.as_deref(), Some("https://example.com/"));
    inspector.tab = Tab::Changes;
    inspector.open = false;
    inspector.update_components(text, false);
    assert!(!inspector.open && inspector.tab == Tab::Changes);
    inspector.start();
    inspector.update_components(text, false);
    assert!(inspector.open && inspector.tab == Tab::Preview);
}

#[test]
fn preview_requires_an_explicit_website_even_while_streaming() {
    let mut inspector = Inspector::default();
    let report = r#"```diffy
{"id":"report","title":"Report","target":"preview"}
{"type":"graph","labels":["A","B"],"series":[{"label":"Time","values":[1,2]}]}
{"type":"markdown","text":"[Docs](http://localhost:3000)"}
"#;
    for (end, _) in report.char_indices() {
        inspector.update_components(&report[..end], true);
        assert!(!inspector.open);
    }
    inspector.update_components(&format!("{report}```"), false);
    assert!(!inspector.open);
    let mixed = format!(
        "{report}{}\n```",
        r#"{"type":"web","url":"https://example.org"}"#
    );
    inspector.update_components(&mixed, false);
    assert_eq!(inspector.url.as_deref(), Some("https://example.org/"));
}
