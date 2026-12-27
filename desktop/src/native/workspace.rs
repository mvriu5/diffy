use super::*;

use std::{cell::Cell, rc::Rc, time::Instant};

#[derive(Default, Clone, Copy)]
pub(super) struct ScrollFade {
    offset: Option<gpui::Pixels>,
    moved: Option<Instant>,
}

impl ScrollFade {
    fn opacity(&mut self, offset: gpui::Pixels, now: Instant) -> f32 {
        if self.offset.replace(offset).is_some_and(|old| old != offset) {
            self.moved = Some(now);
        }
        let Some(last) = self.moved else { return 0. };
        let elapsed = now.duration_since(last).as_secs_f32();
        (1. - (elapsed - 0.25) / 0.25).clamp(0., 1.)
    }
}

pub(super) fn page_scroll_track(
    scroll: &gpui::ScrollHandle,
    fade: Rc<Cell<ScrollFade>>,
    cx: &mut Context<Board>,
) -> impl IntoElement + use<> {
    track(
        Scroller::Page(scroll.clone()),
        false,
        "page-track",
        Some(fade),
        cx,
    )
}

pub(super) fn scroll_track(
    scroll: &gpui::ScrollHandle,
    horizontal: bool,
    id: &'static str,
    cx: &mut Context<Board>,
) -> impl IntoElement + use<> {
    track(Scroller::Page(scroll.clone()), horizontal, id, None, cx)
}

/// The diff scrolls its rows vertically and only the code inside them horizontally.
pub(super) fn diff_track(
    list: &gpui::ListState,
    side: Option<(Rc<Cell<f32>>, f32)>,
    id: &'static str,
    cx: &mut Context<Board>,
) -> impl IntoElement + use<> {
    let horizontal = side.is_some();
    let scroll = match side {
        Some((x, max)) => Scroller::Code(list.clone(), x, max),
        None => Scroller::Rows(list.clone()),
    };
    track(scroll, horizontal, id, None, cx)
}

#[derive(Clone)]
enum Scroller {
    Page(gpui::ScrollHandle),
    Rows(gpui::ListState),
    Code(gpui::ListState, Rc<Cell<f32>>, f32),
}
impl Scroller {
    fn bounds(&self) -> Bounds<gpui::Pixels> {
        match self {
            Self::Page(s) => s.bounds(),
            Self::Rows(s) | Self::Code(s, ..) => s.viewport_bounds(),
        }
    }
    fn max_offset(&self) -> gpui::Point<gpui::Pixels> {
        match self {
            Self::Page(s) => s.max_offset(),
            Self::Rows(s) => s.max_offset_for_scrollbar(),
            Self::Code(_, _, max) => gpui::point(px(*max), px(0.)),
        }
    }
    fn offset(&self) -> gpui::Point<gpui::Pixels> {
        match self {
            Self::Page(s) => s.offset(),
            Self::Rows(s) => s.scroll_px_offset_for_scrollbar(),
            Self::Code(_, x, _) => gpui::point(px(-x.get()), px(0.)),
        }
    }
    fn set_offset(&self, offset: gpui::Point<gpui::Pixels>) {
        match self {
            Self::Page(s) => s.set_offset(offset),
            Self::Rows(s) => s.set_offset_from_scrollbar(offset),
            Self::Code(_, x, _) => x.set(-f32::from(offset.x)),
        }
    }
}

// Paint after layout so the thumb follows the scroll offset even during wheel gestures.
fn track(
    scroll: Scroller,
    horizontal: bool,
    id: &'static str,
    fade: Option<Rc<Cell<ScrollFade>>>,
    cx: &mut Context<Board>,
) -> impl IntoElement + use<> {
    let handle = scroll.clone();
    let metrics = move |s: &Scroller| {
        let bounds = s.bounds();
        let (view, max, off, origin) = if horizontal {
            (
                bounds.size.width,
                s.max_offset().x,
                s.offset().x,
                bounds.origin.x,
            )
        } else {
            (
                bounds.size.height,
                s.max_offset().y,
                s.offset().y,
                bounds.origin.y,
            )
        };
        let extra = if id == "tree-track" { 67. } else { 0. };
        let view = f32::from(view) + extra;
        let max = f32::from(max);
        let span = (view - 4.).max(1.);
        let thumb = (span * view / (view + max).max(1.)).max(20.).min(span);
        let travel = span - thumb;
        let pos = 2. + travel * (-f32::from(off) / max.max(1.)).clamp(0., 1.);
        (max, thumb, travel, pos, f32::from(origin) - extra)
    };
    let paint = gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let (max, thumb, _, pos, _) = metrics(&handle);
            if max <= 0. {
                return;
            }
            let (width, color) = if let Some(fade) = &fade {
                let mut state = fade.get();
                let alpha = state.opacity(handle.offset().y, Instant::now());
                fade.set(state);
                if alpha <= 0. {
                    return;
                }
                window.request_animation_frame();
                (
                    4.,
                    gpui::rgba((if is_white() { 0 } else { 0xffffff00 }) | (alpha * 48.) as u32),
                )
            } else {
                (6., gpui::rgba(0x555555ff))
            };
            let (x, y, w, h) = if horizontal {
                (pos, 2., thumb, 6.)
            } else {
                ((10. - width) / 2., pos, width, thumb)
            };
            window.paint_quad(
                gpui::fill(
                    Bounds::new(
                        bounds.origin + gpui::point(px(x), px(y)),
                        size(px(w), px(h)),
                    ),
                    color,
                )
                .corner_radii(px(width / 2.)),
            );
        },
    )
    .size_full();
    let seek = move |s: &Scroller, p: gpui::Point<gpui::Pixels>| {
        let (max, thumb, travel, _, origin) = metrics(s);
        let at = f32::from(if horizontal { p.x } else { p.y });
        let value = px(-max * ((at - origin - 2. - thumb / 2.) / travel.max(1.)).clamp(0., 1.));
        let mut offset = s.offset();
        if horizontal {
            offset.x = value
        } else {
            offset.y = value
        }
        s.set_offset(offset);
    };
    let down = scroll.clone();
    let drag = scroll;
    div()
        .id(id)
        .when(horizontal, |el| el.w_full().h(px(10.)).flex_none())
        .when(!horizontal, |el| {
            el.absolute()
                .right_0()
                .top(px(if id == "tree-track" { -67. } else { 0. }))
                .bottom_0()
                .w(px(10.))
        })
        .child(paint)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
                seek(&down, e.position);
                cx.notify()
            }),
        )
        .on_mouse_move(cx.listener(move |_, e: &gpui::MouseMoveEvent, _, cx| {
            if e.pressed_button == Some(gpui::MouseButton::Left) {
                seek(&drag, e.position);
                cx.notify()
            }
        }))
}

#[test]
fn page_scrollbar_only_shows_after_movement() {
    let mut fade = ScrollFade::default();
    let now = Instant::now();
    let later = |ms| now + std::time::Duration::from_millis(ms);
    assert_eq!(fade.opacity(px(0.), now), 0.);
    assert_eq!(fade.opacity(px(-12.), now), 1.);
    assert_eq!(fade.opacity(px(-12.), later(375)), 0.5);
    assert_eq!(fade.opacity(px(-24.), later(400)), 1.);
    assert_eq!(fade.opacity(px(-24.), later(901)), 0.);
}

#[derive(Default)]
struct Folder {
    children: Vec<(String, Folder)>,
    files: Vec<V>,
}
impl Folder {
    fn insert(&mut self, file: V) {
        let mut current = self;
        let mut parts = text(&file, "filename").split('/').peekable();
        while let Some(name) = parts.next() {
            if parts.peek().is_none() {
                break;
            }
            let i = current
                .children
                .iter()
                .position(|(key, _)| key == name)
                .unwrap_or_else(|| {
                    current.children.push((name.into(), Folder::default()));
                    current.children.len() - 1
                });
            current = &mut current.children[i].1;
        }
        current.files.push(file);
    }
    fn flatten(self, files: &mut Vec<V>) {
        for (_, child) in self.children {
            child.flatten(files)
        }
        files.extend(self.files);
    }
}

#[derive(Debug, PartialEq)]
struct TreeRow<'a> {
    depth: usize,
    path: &'a str,
    name: &'a str,
    file: Option<usize>,
}

const FILE_HEIGHT: f32 = 30.;

/// Rows of the file list to draw: the visible ones and a few around them.
fn visible_files(nav: &gpui::ScrollHandle) -> std::ops::Range<usize> {
    const EXTRA: usize = 6;
    let height = f32::from(nav.bounds().size.height);
    let top = (-f32::from(nav.offset().y)).clamp(0., f32::from(nav.max_offset().y).max(0.));
    let first = (top / FILE_HEIGHT) as usize;
    let last = ((top + height) / FILE_HEIGHT).ceil() as usize;
    first.saturating_sub(EXTRA)..last + EXTRA
}

fn tree<'a>(files: &'a [V], folded: &HashSet<String>) -> Vec<TreeRow<'a>> {
    // A folder can disappear into its child only if every path continues
    // through that same subfolder. A direct file always ends the chain.
    let mut only_child = HashMap::new();
    for file in files {
        let path = text(file, "filename");
        let mut separators = path.match_indices('/').map(|(i, _)| i).peekable();
        while let Some(end) = separators.next() {
            let child = separators.peek().copied();
            let child = child.map(|i| &path[..i]);
            only_child
                .entry(&path[..end])
                .and_modify(|previous| {
                    if *previous != child {
                        *previous = None;
                    }
                })
                .or_insert(child);
        }
    }
    let mut entries = vec![];
    let mut seen = HashSet::new();
    'file: for (i, f) in files.iter().enumerate() {
        let path = text(f, "filename");
        let mut depth = 0;
        let mut start = 0;
        for (end, _) in path.match_indices('/') {
            let dir = &path[..end];
            if only_child[dir].is_some() {
                continue;
            }
            if seen.insert(dir) {
                entries.push(TreeRow {
                    depth,
                    path: dir,
                    name: &path[start..end],
                    file: None,
                });
            }
            if folded.contains(dir) {
                continue 'file;
            }
            start = end + 1;
            depth += 1;
        }
        entries.push(TreeRow {
            depth,
            path,
            name: &path[start..],
            file: Some(i),
        });
    }
    entries
}
/// Folders before files, in the order of the tree.
pub(super) fn arrange(files: Vec<V>) -> Vec<V> {
    let mut root = Folder::default();
    for f in files {
        root.insert(f)
    }
    let mut sorted = vec![];
    root.flatten(&mut sorted);
    sorted
}
impl review::ReviewState {
    pub(super) fn set_files(&mut self, files: Vec<V>) {
        self.set_arranged_files(arrange(files));
    }
    pub(super) fn set_arranged_files(&mut self, files: Vec<V>) {
        self.since = None;
        self.since_error = None;
        self.merge_base = None;
        self.files = files;
        self.reset_view();
    }
    pub(super) fn reveal_file(&mut self) {
        if let Some(f) = self.files.get(self.file) {
            let path = text(f, "filename");
            for (end, _) in path.match_indices('/') {
                self.folded.remove(&path[..end]);
            }
            if let Some(i) = tree(&self.files, &self.folded)
                .iter()
                .position(|e| e.file == Some(self.file))
            {
                self.nav.scroll_to_item(i);
            }
        }
    }
}
impl Board {
    pub(super) fn file_list(&self, cx: &mut Context<Self>) -> Div {
        let n = self.tabs.review().files.len();
        let mut head = row().gap(px(ICON_GAP)).pr(px(10.)).flex_none().child(
            label(
                format!("File {} / {n}", (self.tabs.review().file + 1).min(n)),
                FG,
                13.,
            )
            .font_weight(FontWeight::SEMIBOLD),
        );
        for (name, enabled) in [
            ("left", self.tabs.review().file > 0),
            ("right", self.tabs.review().file + 1 < n),
        ] {
            head = head.child(
                button("")
                    .gap_0()
                    .px_0()
                    .id(name)
                    .w(px(36.))
                    .child(icon(name, FG))
                    .when(!enabled, |el| {
                        el.tab_stop(false).opacity(0.45).cursor_default()
                    })
                    .when(enabled, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| b.action(name, cx)))
                    })
                    .side_tip(format!("{name}-file"), self, cx, move || {
                        tooltip_label(
                            if name == "left" {
                                "Previous file (←)"
                            } else {
                                "Next file (→)"
                            },
                            FG,
                        )
                    }),
            );
        }
        let nav = self.tabs.review().nav.clone();
        let drawn = visible_files(&nav);
        let mut list = col()
            .id("files")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&nav);
        for (
            index,
            TreeRow {
                depth,
                path,
                name,
                file,
            },
        ) in tree(&self.tabs.review().files, &self.tabs.review().folded)
            .into_iter()
            .enumerate()
        {
            // Rows out of sight keep their place, so scrolling to one still works.
            if !drawn.contains(&index) {
                list = list.child(div().flex_none().h(px(FILE_HEIGHT)));
                continue;
            }
            let name = name.to_owned();
            let mut line = row().flex_none().h(px(FILE_HEIGHT)).pr(px(10.));
            for _ in 0..depth {
                line = line.child(
                    div()
                        .flex_none()
                        .w(px(16.))
                        .h_full()
                        .child(div().ml(px(12.)).w(px(1.)).h_full().bg(rgb(LINE))),
                );
            }
            let entry = row()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap(px(ICON_GAP))
                .px(px(6.))
                .rounded(px(BUTTON_RADIUS))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(self.accent.dark)));
            list = list.child(if let Some(i) = file {
                let active = i == self.tabs.review().file;
                let viewed = self.viewed_box(("viewed", i), path, false, cx);
                line.child(
                    entry
                        .id(("file", i))
                        .when(active, |el| {
                            el.bg(rgb(self.accent.dark))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .child(file_mark(text(&self.tabs.review().files[i], "status")))
                        .child(
                            label(name, if active { FG } else { MUTED }, 12.)
                                .truncate()
                                .min_w_0(),
                        )
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.tabs.review_mut().change_file(i);
                            cx.notify()
                        })),
                )
                .children(viewed)
            } else {
                let path = path.to_owned();
                let folded = self.tabs.review().folded.contains(&path);
                line.child(
                    entry
                        .id(("folder", index))
                        .child(motion::chevron(!folded, MUTED))
                        .child(label(name, MUTED, 12.).min_w_0().truncate())
                        .side_tip(format!("folder-{index}"), self, cx, || {
                            tooltip_label(path.clone(), FG)
                        })
                        .on_click(cx.listener(move |b, _, _, cx| {
                            let folders = &mut b.tabs.review_mut().folded;
                            if !folders.remove(&path) {
                                folders.insert(path.clone());
                            }
                            cx.notify()
                        })),
                )
            });
        }
        col().min_h_0().child(head.mb(px(10.))).child(
            col()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                .child(
                    gpui::canvas(
                        {
                            let nav = nav.clone();
                            // The first layout and jumps to a file only settle after rendering.
                            move |_, window, _| {
                                if visible_files(&nav) != drawn {
                                    window.request_animation_frame()
                                }
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_0(),
                )
                .child(scroll_track(&nav, false, "tree-track", cx)),
        )
    }
    pub(super) fn workspace(&self, item: &V, width: f32, cx: &mut Context<Self>) -> Div {
        let narrow = width < 980.;
        let target = item.clone();
        let chat_url = text(item, "url").to_owned();
        let n = self.tabs.review().files.len();
        let total = |key: &str| {
            self.tabs
                .review()
                .files
                .iter()
                .filter_map(|f| f[key].as_u64())
                .sum::<u64>()
        };
        let page = col().flex_1().min_h_0().overflow_hidden();
        let mut header =
            col()
                .id("review-header")
                .flex_none()
                .max_h(gpui::relative(0.42))
                .overflow_y_scroll()
                .child(
                    row()
                        .flex_none()
                        .child(ghost().child("Back").id("back").on_click(cx.listener(
                            |b, _, _, cx| {
                                b.tabs.navigate(false);
                                cx.notify()
                            },
                        )))
                        .child(div().flex_1())
                        .child(
                            button("Ask AI").id("ask-review").on_click(
                                cx.listener(move |b, _, _, cx| b.ask_about(&chat_url, cx)),
                            ),
                        ),
                )
                .child(
                    self.repo_link(repo(item), MUTED, 12., cx)
                        .mt(px(20.))
                        .line_height(px(18.)),
                )
                .child(
                    label(
                        format!("{} #{}", text(item, "title"), number(item)),
                        FG,
                        HEADING,
                    )
                    .id("review-link")
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .on_tab_click(cx, move |b, mode, cx| b.open_item(&target, mode, cx))
                    .mt(px(3.))
                    .line_height(px(27.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .flex_none(),
                );
        if !self.tabs.review().loaded {
            return page.child(header).when(
                self.tabs.current().is_some_and(|p| p.show_loading()),
                |el| el.child(motion::loading(review_skeleton(width, narrow))),
            );
        }
        header = header.child(self.summary_panel(item, true, cx)).child(
            row()
                .flex_none()
                .flex_wrap()
                .mt(px(20.))
                .mb(px(12.))
                .gap(px(CONTROL_GAP))
                .child(label(format!("{n} files changed"), MUTED, 13.))
                .child(label(format!("+{}", total("additions")), GREEN, 13.))
                .child(label(format!("−{}", total("deletions")), RED, 13.))
                .children(self.viewed_progress().map(|el| el.ml(px(8.))))
                .child(div().flex_1())
                .child(self.since_button(cx))
                .when(self.tabs.review().selected.is_none(), |el| {
                    el.child(button("Submit review").id("finish").on_click(cx.listener(
                        |b, _, _, cx| {
                            b.panel = "finish".into();
                            b.autofocus = Some(Field::Summary);
                            b.error = None;
                            cx.notify()
                        },
                    )))
                }),
        );
        let state = self.tabs.review();
        let page = page.child(header).children(self.since_notices()).when(
            state.submitted && !state.unsaved() && state.selected.is_none(),
            |el| el.child(success_notice("Review submitted to GitHub").mb(px(10.))),
        );
        let Some(f) = self.tabs.review().files.get(self.tabs.review().file) else {
            return page.child("No files available.");
        };
        let files = self.file_list(cx);
        let body = div().flex().flex_1().min_h_0().overflow_hidden();
        let diff = motion::file(self.diff(f, cx), self.tabs.review().file);
        page.child(if narrow {
            body.flex_col()
                .gap(px(8.))
                .child(files.h(gpui::relative(0.28)).max_h(px(170.)).flex_none())
                .child(diff)
        } else {
            body.gap(px(20.))
                .child(files.w(px((width * 0.18).clamp(180., 320.))).flex_none())
                .child(diff)
        })
    }
}
/// The review page's shape while it loads: summary row, file tree and diff.
fn review_skeleton(width: f32, narrow: bool) -> Div {
    let summary = row()
        .flex_none()
        .mt(px(20.))
        .mb(px(12.))
        .gap(px(CONTROL_GAP))
        .h(px(28.))
        .child(bone(110., 13.))
        .child(bone(28., 13.))
        .child(bone(28., 13.))
        .child(div().flex_1())
        .child(bone(128., 28.).rounded(px(BUTTON_RADIUS)));
    let mut tree = col().gap(px(0.));
    for (i, (depth, w)) in [
        (0, 54.),
        (1, 120.),
        (1, 96.),
        (1, 140.),
        (0, 70.),
        (1, 110.),
        (1, 88.),
    ]
    .into_iter()
    .enumerate()
    {
        tree = tree.child(
            row()
                .h(px(30.))
                .gap(px(ICON_GAP))
                .pl(px(6. + 16. * depth as f32))
                .child(if i == 0 || i == 4 {
                    bone(12., 12.)
                } else {
                    bone(13., 13.).rounded(px(3.))
                })
                .child(bone(w, 11.)),
        )
    }
    let files = col()
        .flex_none()
        .child(
            row()
                .mb(px(10.))
                .gap(px(ICON_GAP))
                .child(bone(82., 13.))
                .child(div().flex_1())
                .child(bone(36., 28.).rounded(px(BUTTON_RADIUS)))
                .child(bone(36., 28.).rounded(px(BUTTON_RADIUS))),
        )
        .child(tree);
    let mut lines = col().py(px(6.));
    for i in 0..16 {
        let w = [0.62, 0.48, 0.71, 0.35, 0.55, 0.8, 0.42, 0.66][i % 8];
        lines = lines.child(
            row()
                .h(px(20.))
                .gap(px(10.))
                .px(px(10.))
                .child(bone(22., 10.))
                .child(bone(22., 10.))
                .child(div().flex_1().child(bone(320. * w, 10.))),
        )
    }
    let diff = col()
        .flex_1()
        .min_w_0()
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(CARD_RADIUS))
        .overflow_hidden()
        .child(
            row()
                .h(px(37.))
                .px(px(10.))
                .gap(px(CONTROL_GAP))
                .bg(rgb(SURFACE))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(bone(13., 13.).rounded(px(3.)))
                .child(bone(150., 12.))
                .child(div().flex_1())
                .child(bone(26., 12.))
                .child(bone(26., 12.)),
        )
        .child(lines);
    let body = div().flex().gap(px(20.));
    col().child(summary).child(if narrow {
        body.flex_col()
            .child(files.h(px(170.)).overflow_hidden())
            .child(diff)
    } else {
        body.child(files.w(px((width * 0.18).clamp(180., 320.))))
            .child(diff)
    })
}
#[test]
fn folders_precede_files_and_fold_as_a_group() {
    let mut root = Folder::default();
    for path in ["a", "src/b", "src/utils/c", "src/d"] {
        root.insert(json!({"filename":path}))
    }
    let mut files = vec![];
    root.flatten(&mut files);
    assert_eq!(
        files
            .iter()
            .map(|f| text(f, "filename"))
            .collect::<Vec<_>>(),
        ["src/utils/c", "src/b", "src/d", "a"]
    );
    assert_eq!(tree(&files, &HashSet::from(["src".into()])).len(), 2);
}

#[test]
fn compact_folders_stop_at_files_and_forks() {
    let files = [
        "src/packages/ce/a",
        "src/packages/ce/b",
        "test/e2e/login",
        "test/unit/user",
        "test/config",
    ]
    .map(|filename| json!({"filename":filename}));
    let rows = tree(&files, &HashSet::new());
    assert_eq!(
        rows.iter().map(|r| (r.depth, r.name)).collect::<Vec<_>>(),
        [
            (0, "src/packages/ce"),
            (1, "a"),
            (1, "b"),
            (0, "test"),
            (1, "e2e"),
            (2, "login"),
            (1, "unit"),
            (2, "user"),
            (1, "config")
        ]
    );
    let folded = tree(&files, &HashSet::from(["src/packages/ce".into()]));
    assert_eq!(folded[1].name, "test");
    assert_eq!(folded[3].file, Some(2));
    let mixed = ["a/b/c/d", "a/b/file"].map(|filename| json!({"filename":filename}));
    assert_eq!(tree(&mixed, &HashSet::new())[0].name, "a/b");
}
