//! The diff itself: toolbar, rows, comment buttons and inline notes.
use super::*;
use gpui::{MouseButton, StyledText};
use patch::{Code, Gap, Kind, Line, Model, Options, Row, Shown};
use std::{cell::RefCell, ops::Range, rc::Rc};
use syntax::{Span, Token};
use view::{Item, LINE_HEIGHT, Layout, MIN_SPLIT, Note, View};

const GUTTER: f32 = 40.;
const SIGN: f32 = 16.;
const CHAR: f32 = 7.2;
/// Lines revealed by one click.
const STEP: usize = 20;
const FOUND: u32 = 0xd2992259;
const CURRENT: u32 = 0xf0883eb3;

pub(crate) fn token_color(token: Token) -> u32 {
    match token {
        Token::Comment => 0x8b949e,
        Token::String => 0xa5d6ff,
        Token::Keyword => 0xff7b72,
        Token::Constant | Token::Property => 0x79c0ff,
        Token::Type => 0xffa65b,
        Token::Function => 0xd2a8ff,
        Token::Tag => GREEN,
    }
}

/// Colors `text`. Marks are search matches, `true` for the current one.
fn styled(text: String, spans: &[Span], marks: &[(Range<usize>, bool)]) -> StyledText {
    let color = |token| gpui::HighlightStyle {
        color: Some(rgb(token_color(token)).into()),
        ..Default::default()
    };
    let mut runs = vec![];
    if marks.is_empty() {
        runs.extend(
            spans
                .iter()
                .map(|(a, b, t)| (*a as usize..*b as usize, color(*t))),
        );
    } else {
        let mut cuts: Vec<usize> = spans
            .iter()
            .flat_map(|s| [s.0 as usize, s.1 as usize])
            .chain(marks.iter().flat_map(|(r, _)| [r.start, r.end]))
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let at = spans.partition_point(|s| s.1 as usize <= a);
            let span = spans.get(at).filter(|s| s.0 as usize <= a);
            let mark = marks.iter().find(|(r, _)| r.start <= a && b <= r.end);
            if span.is_none() && mark.is_none() {
                continue;
            }
            let mut style = span.map(|s| color(s.2)).unwrap_or_default();
            style.background_color =
                mark.map(|(_, current)| gpui::rgba(if *current { CURRENT } else { FOUND }).into());
            runs.push((a..b, style));
        }
    }
    StyledText::new(text).with_highlights(runs)
}

type Colored = Vec<(String, Box<[Span]>)>;
type Highlight = (String, String, Rc<Colored>, usize);
thread_local! {
    static BLOCKS: RefCell<std::collections::VecDeque<Highlight>> = Default::default();
}
pub(crate) fn clear_blocks() {
    BLOCKS.with_borrow_mut(|blocks| blocks.clear());
}
/// Promote hot blocks and cap both the number of entries and their estimated heap size.
pub(crate) fn code_block(info: &str, code: &str) -> Vec<StyledText> {
    let block = BLOCKS.with_borrow_mut(|blocks| {
        if let Some(i) = blocks.iter().position(|b| b.0 == info && b.1 == code) {
            let hit = blocks.remove(i).unwrap();
            let block = hit.2.clone();
            blocks.push_front(hit);
            return block;
        }
        let lang = syntax::fence(info);
        let mut state = syntax::State::default();
        let block: Rc<Colored> = Rc::new(
            code.lines()
                .map(|line| {
                    let text = syntax::display(line).into_owned();
                    let spans = syntax::scan(lang, &text, &mut state);
                    (text, spans)
                })
                .collect(),
        );
        let size = info.len()
            + code.len()
            + block.capacity() * std::mem::size_of::<(String, Box<[Span]>)>()
            + block
                .iter()
                .map(|(line, spans)| line.capacity() + std::mem::size_of_val(&**spans))
                .sum::<usize>();
        const MAX: usize = 4 << 20;
        if size <= MAX {
            let mut used = size + blocks.iter().map(|b| b.3).sum::<usize>();
            while used > MAX || blocks.len() >= 64 {
                used -= blocks.pop_back().unwrap().3;
            }
            blocks.push_front((info.into(), code.into(), block.clone(), size));
        }
        block
    });
    block
        .iter()
        .map(|(text, spans)| styled(text.clone(), spans, &[]))
        .collect()
}

/// A whole file, colored once when it is loaded.
pub(crate) struct Document(Colored);
impl Document {
    pub(crate) fn storage_bytes(&self) -> usize {
        std::mem::size_of_val(self.0.as_slice())
            + self
                .0
                .iter()
                .map(|(line, spans)| line.capacity() + std::mem::size_of_val(spans.as_ref()))
                .sum::<usize>()
    }

    pub fn new(path: &str, source: &str) -> Self {
        let lang = syntax::language(path);
        let mut state = syntax::State::default();
        Self(
            source
                .lines()
                .map(|line| {
                    let text = syntax::display(line).into_owned();
                    let spans = syntax::scan(lang, &text, &mut state);
                    (text, spans)
                })
                .collect(),
        )
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    #[cfg(test)]
    pub fn text(&self, index: usize) -> &str {
        &self.0[index].0
    }
    pub fn line(&self, index: usize) -> StyledText {
        let (text, spans) = &self.0[index];
        styled(text.clone(), spans, &[])
    }
}

/// Colors for a patch that is stored line by line. Always equal, it only depends on the lines.
#[derive(Default)]
pub(crate) struct PatchColors(std::sync::OnceLock<Vec<Box<[Span]>>>);
impl PartialEq for PatchColors {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl PatchColors {
    pub fn line(&self, path: &str, lines: &[String], index: usize) -> StyledText {
        let split = |line: &str| match line.as_bytes().first() {
            Some(b'+') => Kind::Add,
            Some(b'-') => Kind::Del,
            Some(b' ') => Kind::Same,
            _ => Kind::Meta,
        };
        let colors = self.0.get_or_init(|| {
            let mut scanner = patch::Scanner::new(path);
            lines
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    if line.starts_with("@@ ") {
                        scanner.start(
                            lines[i + 1..]
                                .iter()
                                .take_while(|l| !l.starts_with("@@ "))
                                .map(|l| (split(l), l.get(1..).unwrap_or_default())),
                        );
                    }
                    scanner.line(split(line), line.get(1..).unwrap_or_default())
                })
                .collect()
        });
        let line = &lines[index];
        if split(line) == Kind::Meta {
            return StyledText::new(syntax::display(line).into_owned());
        }
        let text = format!("{} {}", &line[..1], syntax::display(&line[1..]));
        let spans: Vec<_> = colors
            .get(index)
            .into_iter()
            .flat_map(|s| s.iter())
            .map(|(a, b, t)| (a + 2, b + 2, *t))
            .collect();
        styled(text, &spans, &[])
    }
}

/// The read-only diff in the details of a pull request.
#[derive(Default)]
pub(crate) struct PatchCache(RefCell<Option<Rc<Preview>>>);
struct Preview {
    model: Model,
    colors: RefCell<patch::Colors>,
}
impl PatchCache {
    fn get(&self, path: &str, source: &str) -> Rc<Preview> {
        let mut cache = self.0.borrow_mut();
        if let Some(preview) = cache.as_ref().filter(|p| p.model.patch == source) {
            return preview.clone();
        }
        let preview = Rc::new(Preview {
            model: Model::new(source, None, Options::default(), &Shown::new()),
            colors: RefCell::new(patch::Colors::new(path)),
        });
        *cache = Some(preview.clone());
        preview
    }
}
pub(crate) fn preview(f: &V, i: usize, cache: &PatchCache) -> Div {
    let preview = cache.get(text(f, "filename"), text(f, "patch"));
    let count = preview.model.rows.len();
    let view = col().font_family("Geist Mono").text_size(px(12.));
    if count == 0 {
        return view.child(label("No text diff available.", MUTED, 13.).p(px(12.)));
    }
    let width = 2. * GUTTER + SIGN + 8. + preview.model.columns as f32 * CHAR;
    view.child(
        gpui::uniform_list(("preview", i), count, move |range, _, _| {
            range
                .map(|index| {
                    let model = &preview.model;
                    let line = match model.rows[index] {
                        Row::Line(line) => line,
                        Row::Gap(gap) => {
                            return gap_header(&model.gaps[gap]).w(px(width)).min_w_full();
                        }
                        Row::Pair(..) => return row(),
                    };
                    let code = &model.lines[line];
                    let text = syntax::display(model.text(line, false)).into_owned();
                    let mut colors = preview.colors.borrow_mut();
                    let text = styled(text, colors.get(model, line, false), &[]);
                    code_row(code, &[code.old, code.new], false)
                        .w(px(width))
                        .min_w_full()
                        .child(div().flex_none().whitespace_nowrap().child(text))
                })
                .collect()
        })
        .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
        .w_full()
        .h(px(LINE_HEIGHT * count.min(24) as f32)),
    )
}

fn gap_header(gap: &Gap) -> Div {
    row()
        .flex_none()
        .h(px(LINE_HEIGHT))
        .bg(rgb(0x0f1723))
        .child(
            div()
                .w(px(2. * GUTTER))
                .h_full()
                .flex_none()
                .bg(rgb(0x1c4072)),
        )
        .child(label(gap.header.clone(), 0xe6edf3, 12.).pl(px(SIGN)))
}

/// Line numbers and sign. Lines picked for a comment turn blue over the page background, so
/// added and removed lines no longer show their green or red through.
fn code_row(code: &Code, numbers: &[usize], picked: bool) -> Div {
    let (bg, gutter, number) = if picked {
        (0x142131, 0x1b314d, 0x4493f8)
    } else {
        match code.kind {
            Kind::Add => (0x102114, 0x1f4d28, 0xe6edf3),
            Kind::Del => (0x231211, 0x521f1d, 0xe6edf3),
            _ => (BG, BG, 0xe6edf3),
        }
    };
    let sign = match code.kind {
        Kind::Add => "+",
        Kind::Del => "-",
        _ => "",
    };
    row()
        .flex_none()
        .relative()
        .h(px(LINE_HEIGHT))
        .bg(rgb(bg))
        .text_color(rgb(0xe6edf3))
        .children(numbers.iter().map(|n| {
            let n = if *n > 0 { n.to_string() } else { String::new() };
            label(n, number, 12.)
                .bg(rgb(gutter))
                .h_full()
                .w(px(GUTTER))
                .pr(px(8.))
                .text_right()
                .flex_none()
        }))
        .child(div().w(px(SIGN)).pl(px(4.)).flex_none().child(sign))
}

pub(super) fn tool(
    id: &'static str,
    title: &'static str,
    active: bool,
    accent: settings::Accent,
) -> gpui::Stateful<Div> {
    ghost()
        .id(id)
        .h(px(24.))
        .px(px(7.))
        .child(title)
        .when(active, |el| {
            el.bg(rgb(accent.dark)).text_color(rgb(accent.light))
        })
}

#[derive(Clone, Copy, PartialEq)]
enum Expand {
    /// Continue the hunk above the gap.
    Down,
    /// Lead into the hunk below the gap.
    Up,
    All,
}

fn place(comment: &V) -> String {
    if comment["subject_type"] == "file" {
        return "File comment".into();
    }
    let side = if comment["side"] == "LEFT" {
        " · deleted"
    } else {
        ""
    };
    let range = |start: &str, end: &str| {
        let end = comment[end].as_u64()?;
        Some(match comment[start].as_u64() {
            Some(start) if start != end => format!("L{start}–{end}{side}"),
            _ => format!("L{end}{side}"),
        })
    };
    range("start_line", "line").unwrap_or_else(|| {
        range("original_start_line", "original_line")
            .map_or("Outdated".into(), |at| format!("Outdated · {at}"))
    })
}

impl Board {
    pub(crate) fn diff(&self, f: &V, cx: &mut Context<Self>) -> Div {
        let state = self.tabs.review();
        let look = self.look();
        if look.editor {
            let focus = self
                .fields
                .get(&Field::Note)
                .map(|field| field.read(cx).focus_handle().clone());
            *state.note_focus.borrow_mut() = focus;
        }
        self.prepare(cx);
        let layout = state.layout(look);
        let path = text(f, "filename");
        let mut card = col()
            .flex_1()
            .min_h_0()
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(CARD_RADIUS))
            .overflow_hidden()
            .child(self.diff_header(f, path, cx));
        if state.search.open && look.editor {
            card = card.child(self.search_bar(cx));
        }
        if let Some(message) = state.failed() {
            let message = if state.ignore_space {
                format!("{message} Whitespace changes are still shown.")
            } else {
                format!("{message} More lines cannot be shown.")
            };
            card = card.child(self.diff_notice(message, true, cx));
        } else if state.ignore_space && state.loading() {
            card = card.child(self.diff_notice("Comparing without whitespace…".into(), false, cx));
        }
        let Some(layout) = layout.filter(|l| !l.items.is_empty()) else {
            let quiet = state.ignore_space && !text(f, "patch").is_empty();
            return col().flex_1().min_w_0().min_h_0().child(
                card.child(
                    label(
                        if quiet {
                            "Only whitespace changed in this file."
                        } else {
                            "No text diff available."
                        },
                        MUTED,
                        13.,
                    )
                    .p(px(12.)),
                ),
            );
        };
        self.reveal(&layout);
        let scroll = &state.diff_scroll;
        let view = &layout.view;
        // Long lines move below the fixed line numbers.
        let visible = if view.split() {
            state.width.get() / 2. - GUTTER - SIGN
        } else {
            state.width.get() - 2. * GUTTER - SIGN
        };
        let overflow = (view.model.columns as f32 * CHAR + 16. - visible).max(0.);
        scroll.x.set(scroll.x.get().min(overflow));
        let secondary = self.tabs.rendering;
        let items = layout.clone();
        let list = gpui::list(
            scroll.list.clone(),
            cx.processor(move |b: &mut Self, index: usize, _, cx| {
                // Rows are built after the page, when the pane is no longer marked.
                let active = std::mem::replace(&mut b.tabs.rendering, secondary);
                let item = b.diff_item(&items, index, cx);
                b.tabs.rendering = active;
                item
            }),
        )
        .size_full();
        let (x, width) = (scroll.x.clone(), state.width.clone());
        let body = col()
            .id("diff")
            .relative()
            .flex_1()
            .min_h_0()
            .font_family("Geist Mono")
            .text_size(px(12.))
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        let now = f32::from(bounds.size.width);
                        let before = width.replace(now);
                        if before != now {
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(list)
            .on_scroll(cx.listener(move |_, e: &gpui::ScrollEvent, _, cx| {
                let delta = f32::from(e.delta.pixel_delta(px(LINE_HEIGHT)).x);
                let next = (x.get() - delta).clamp(0., overflow);
                if x.replace(next) != next {
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|b, _, _, cx| b.end_drag(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|b, _, _, cx| b.end_drag(cx)))
            .child(workspace::diff_track(&scroll.list, None, "diff-y", cx));
        col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(card.child(body).child(workspace::diff_track(
                &scroll.list,
                Some((scroll.x.clone(), overflow)),
                "diff-x",
                cx,
            )))
    }

    /// Starts work the open file still needs, after this frame.
    fn prepare(&self, cx: &mut Context<Self>) {
        let state = self.tabs.review();
        let Some(page) = self.tabs.current().map(|p| p.id) else {
            return;
        };
        let Some(file) = state.files.get(state.file) else {
            return;
        };
        let load = self.look().remote
            && (state.ignore_space || !state.shown.is_empty())
            && remote::comparable(file)
            && !state.contents.contains_key(text(file, "filename"));
        let search = state.search.stale() && self.tabs.rendering.is_none();
        if load || search {
            let board = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = board.update(cx, |b, cx| {
                    if load {
                        b.load_contents(page, cx);
                    }
                    if search && b.tabs.review().search.stale() {
                        b.search_diff(cx);
                    }
                });
            });
        }
    }

    /// Scrolls to the comment being written or to the current match.
    fn reveal(&self, layout: &Layout) {
        let state = self.tabs.review();
        if self.tabs.rendering.is_some() {
            return;
        }
        let list = &state.diff_scroll.list;
        let view = list.viewport_bounds();
        let scroll_to = |item: usize| {
            list.scroll_to(gpui::ListOffset {
                item_ix: item.saturating_sub(6),
                offset_in_item: px(0.),
            })
        };
        if state.reveal.take()
            && let Some(item) = layout.editor()
        {
            const EDITOR: f32 = 170.;
            match item
                .checked_sub(1)
                .and_then(|above| list.bounds_for_item(above))
            {
                Some(line) if line.bottom() > view.top() => {
                    let hidden = line.bottom() + px(EDITOR) - view.bottom();
                    if hidden > px(0.) {
                        list.scroll_by(hidden);
                    }
                }
                _ => scroll_to(item),
            }
        }
        if state.search.open && state.search.reveal.take() {
            let matches = layout.view.matches(&state.search.query);
            let Some(found) = matches.get(state.search.current.min(matches.len().max(1) - 1))
            else {
                return;
            };
            let item = layout.item_of[found.line];
            if !list
                .bounds_for_item(item)
                .is_some_and(|b| b.top() >= view.top() && b.bottom() <= view.bottom())
            {
                scroll_to(item);
            }
            let text = syntax::display(layout.view.model.text(found.line, false));
            let column = |at: usize| text[..at].chars().count() as f32 * CHAR;
            let visible = state.width.get() / if layout.view.split() { 2. } else { 1. } - 120.;
            let x = &state.diff_scroll.x;
            let (start, end) = (column(found.range.start), column(found.range.end));
            if start < x.get() || end > x.get() + visible {
                x.set((start - 40.).max(0.));
            }
        }
    }

    fn diff_notice(&self, message: String, retry: bool, cx: &mut Context<Self>) -> Div {
        row()
            .flex_none()
            .gap(px(CONTROL_GAP))
            .px(px(10.))
            .py(px(5.))
            .bg(rgb(SURFACE))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                label(message, if retry { GOLD } else { MUTED }, 12.)
                    .whitespace_normal()
                    .min_w_0()
                    .flex_1(),
            )
            .when(retry, |el| {
                el.child(
                    tool("retry-contents", "Retry", false, self.accent).on_click(cx.listener(
                        |b, _, _, cx| {
                            let state = b.tabs.review_mut();
                            if let Some(f) = state.files.get(state.file) {
                                state.contents.remove(text(f, "filename"));
                            }
                            if let Some(page) = b.tabs.current().map(|p| p.id) {
                                b.load_contents(page, cx);
                            }
                            cx.notify()
                        },
                    )),
                )
            })
    }

    fn diff_header(&self, f: &V, path: &str, cx: &mut Context<Self>) -> Div {
        let state = self.tabs.review();
        let remote = self.look().remote;
        let url = text(f, "blob_url").to_string();
        let width = state.width.get();
        let narrow = width > 0. && width < MIN_SPLIT;
        let split = self.preferences.split_diff;
        let search = if cfg!(target_os = "macos") {
            "Search in the diff (⌘F)"
        } else {
            "Search in the diff (Ctrl+F)"
        };
        let mut head = row()
            .h(px(37.))
            .flex_none()
            .px(px(10.))
            .gap(px(CONTROL_GAP))
            .bg(rgb(SURFACE))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(file_mark(text(f, "status")))
            .child(
                label(path.rsplit('/').next().unwrap().to_string(), FG, 12.)
                    .font_family("Geist Mono")
                    .font_weight(FontWeight::SEMIBOLD)
                    .id("diff-path")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .side_tip("diff-path", self, cx, || tooltip_label(path.to_owned(), FG)),
            )
            .child(label(format!("+{}", f["additions"]), GREEN, 12.).font_family("Geist Mono"))
            .child(label(format!("−{}", f["deletions"]), RED, 12.).font_family("Geist Mono"))
            .child(
                ghost()
                    .id("diff-search")
                    .size(px(24.))
                    .px_0()
                    .child(icon("search", MUTED).size(px(14.)))
                    .side_tip("diff-search", self, cx, || tooltip_label(search, FG))
                    .on_click(cx.listener(|b, _, _, cx| b.open_search(cx))),
            );
        if remote {
            let active = state.ignore_space;
            head = head.child(
                tool(
                    "ignore-space",
                    if width > 0. && width < 560. {
                        "Space"
                    } else {
                        "Hide whitespace"
                    },
                    active,
                    self.accent,
                )
                .side_tip("ignore-space", self, cx, move || {
                    tooltip_label(
                        if active {
                            "Show whitespace changes"
                        } else {
                            "Hide lines where only whitespace changed"
                        },
                        FG,
                    )
                })
                .on_click(cx.listener(|b, _, _, cx| {
                    let state = b.tabs.review_mut();
                    state.ignore_space = !state.ignore_space;
                    // Hunks differ between both views, so revealed lines cannot carry over.
                    state.shown.clear();
                    state.search.current = 0;
                    cx.notify()
                })),
            );
        }
        head.child(
            tool("split-diff", "Split", split && !narrow, self.accent)
                .side_tip("split-diff", self, cx, move || {
                    tooltip_label(
                        match (split, narrow) {
                            (true, true) => "Too narrow, showing one column",
                            (true, false) => "Show old and new code in one column",
                            _ => "Show old and new code side by side",
                        },
                        FG,
                    )
                })
                .on_click(cx.listener(move |b, _, _, cx| {
                    b.apply_preference(|p| p.split_diff = !split, cx)
                })),
        )
        .children(
            remote
                .then(|| self.viewed_box("viewed-file", path, true, cx))
                .flatten(),
        )
        .when(!url.is_empty(), |el| {
            el.child(details::open_button(&url, "blob"))
        })
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let state = self.tabs.review_mut();
        if std::mem::take(&mut state.dragging) {
            state.reveal.set(true);
            self.autofocus = Some(Field::Note);
            cx.notify();
        }
    }

    fn diff_item(
        &mut self,
        layout: &Rc<Layout>,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let view = &layout.view;
        let Some(item) = layout.items.get(index) else {
            return div().into_any_element();
        };
        match *item {
            Item::Loose(count) => {
                let open = self.tabs.review().loose_open;
                row()
                    .id("loose-comments")
                    .w_full()
                    .h(px(32.))
                    .px(px(10.))
                    .gap(px(ICON_GAP))
                    .font_family("Geist")
                    .bg(rgb(SURFACE))
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .child(motion::chevron(open, MUTED))
                    .child(label(
                        if count == 1 {
                            "1 comment without a visible line".to_owned()
                        } else {
                            format!("{count} comments without a visible line")
                        },
                        MUTED,
                        12.,
                    ))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.tabs.review_mut().loose_open = !open;
                        cx.notify()
                    }))
                    .into_any_element()
            }
            Item::Note(note, place) => {
                let left = place.is_some_and(|p| p.1);
                let body = col()
                    .w_full()
                    .max_w(px(760.))
                    .p(px(10.))
                    .font_family("Geist")
                    .text_size(px(13.))
                    .child(self.note(note, place.is_some(), cx));
                let frame = div()
                    .flex()
                    .w_full()
                    .bg(rgb(SURFACE))
                    .border_y_1()
                    .border_color(rgb(LINE));
                if view.split() && place.is_some() {
                    let half = || div().flex_1().min_w_0();
                    let body = half().child(body);
                    if left {
                        frame.child(body).child(half())
                    } else {
                        frame.child(half()).child(body)
                    }
                } else {
                    frame.child(body)
                }
                .into_any_element()
            }
            Item::Row(at) => match view.model.rows[at] {
                Row::Gap(gap) => self.gap_row(&view.model.gaps[gap], cx).into_any_element(),
                Row::Line(line) => {
                    let code = &view.model.lines[line];
                    let left = code.kind == Kind::Del;
                    self.code_line(view, line, left, &[code.old, code.new], cx)
                        .w_full()
                        .into_any_element()
                }
                Row::Pair(old, new) => {
                    let half = |line: Option<usize>, left: bool, cx: &mut Context<Self>| {
                        let Some(line) = line else {
                            return div()
                                .flex_1()
                                .min_w_0()
                                .h(px(LINE_HEIGHT))
                                .bg(rgb(SURFACE))
                                .into_any_element();
                        };
                        let code = &view.model.lines[line];
                        let number = if left { code.old } else { code.new };
                        self.code_line(view, line, left, &[number], cx)
                            .flex_1()
                            .min_w_0()
                            .into_any_element()
                    };
                    div()
                        .flex()
                        .w_full()
                        .child(half(old, true, cx))
                        .child(div().w(px(1.)).h(px(LINE_HEIGHT)).bg(rgb(LINE)))
                        .child(half(new, false, cx))
                        .into_any_element()
                }
            },
        }
    }

    fn code_line(
        &self,
        view: &Rc<View>,
        line: usize,
        left: bool,
        numbers: &[usize],
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let state = self.tabs.review();
        let model = &view.model;
        let code = &model.lines[line];
        let anchor = view.anchor(line, left);
        let picked = anchor.is_some_and(|p| {
            state.selected.is_some_and(|(a, b)| {
                a.hunk == p.hunk
                    && a.left == p.left
                    && (a.number.min(b.number)..=a.number.max(b.number)).contains(&p.number)
            })
        });
        let text = syntax::display(model.text(line, left)).into_owned();
        let mut marks = vec![];
        if state.search.open && self.tabs.rendering.is_none() {
            let matches = view.matches(&state.search.query);
            let from = matches.partition_point(|m| m.line < line);
            let current = state.search.current.min(matches.len().max(1) - 1);
            marks.extend(
                matches[from..]
                    .iter()
                    .take_while(|m| m.line == line)
                    .enumerate()
                    // Ignoring whitespace, the old text can be laid out differently.
                    .filter(|(_, m)| text.get(m.range.clone()).is_some())
                    .map(|(i, m)| (m.range.clone(), from + i == current)),
            );
        }
        let mut colors = view.colors.borrow_mut();
        let text = styled(text, colors.get(model, line, left), &marks);
        let x = state.diff_scroll.x.get();
        let side = if left { "old-line" } else { "new-line" };
        code_row(code, numbers, picked)
            .id((side, line))
            .group(side)
            .child(
                div().flex_1().min_w_0().h_full().overflow_hidden().child(
                    div()
                        .relative()
                        .left(px(-x))
                        .flex_none()
                        .whitespace_nowrap()
                        .when(code.kind == Kind::Meta, |el| el.text_color(rgb(MUTED)))
                        .child(text),
                ),
            )
            .when_some(anchor, |el, pos| {
                el.cursor_pointer()
                    .child(
                        row()
                            .absolute()
                            .left(px(numbers.len() as f32 * GUTTER - 10.))
                            .top_0()
                            .size(px(19.))
                            .rounded(px(SMALL_RADIUS))
                            .bg(rgb(self.accent.base))
                            .text_color(rgb(self.accent.foreground()))
                            .justify_center()
                            .invisible()
                            .group_hover(side, |s| s.visible())
                            .child("+"),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |b, _, _, cx| {
                            let state = b.tabs.review_mut();
                            if !state.note.trim().is_empty() || state.sending {
                                return;
                            }
                            state.selected = Some((pos, pos));
                            state.dragging = true;
                            cx.notify()
                        }),
                    )
                    .on_mouse_move(cx.listener(move |b, e: &gpui::MouseMoveEvent, _, cx| {
                        if !b.tabs.review().dragging {
                            return;
                        }
                        // The button was released outside the window.
                        if e.pressed_button != Some(MouseButton::Left) {
                            return b.end_drag(cx);
                        }
                        let state = b.tabs.review_mut();
                        if let Some((a, last)) = state.selected
                            && a.left == pos.left
                            && a.hunk == pos.hunk
                            && pos != last
                        {
                            state.selected = Some((a, pos));
                            cx.notify()
                        }
                    }))
            })
    }

    fn gap_row(&self, gap: &Gap, cx: &mut Context<Self>) -> Div {
        if !gap.above && !gap.below {
            return gap_header(gap).w_full();
        }
        let index = gap.index;
        let small = gap.hidden.is_some_and(|n| n <= STEP);
        let mut buttons = row()
            .w(px(2. * GUTTER))
            .h_full()
            .flex_none()
            .justify_center()
            .gap(px(4.))
            .bg(rgb(0x1c4072));
        for (id, glyph, dir, tip, shown) in [
            (
                "expand-down",
                "arrow-down",
                Expand::Down,
                "Show 20 more lines below the previous change",
                gap.above && !small,
            ),
            (
                "expand-up",
                "send",
                Expand::Up,
                "Show 20 more lines above the next change",
                gap.below && !small,
            ),
        ] {
            if shown {
                buttons = buttons.child(
                    row()
                        .id((id, index))
                        .size(px(20.))
                        .justify_center()
                        .rounded(px(SMALL_RADIUS))
                        .tab_index(0)
                        .border_1()
                        .border_color(gpui::rgba(0))
                        .focus_visible(|s| s.border_color(rgb(FOCUS)))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(0x1b314d)))
                        .child(icon(glyph, 0xe6edf3).size(px(11.)))
                        .side_tip(format!("{id}-{index}"), self, cx, move || {
                            tooltip_label(tip, FG)
                        })
                        .on_click(cx.listener(move |b, _, _, cx| b.expand(index, dir, cx))),
                );
            }
        }
        let all = match gap.hidden {
            Some(1) => "Show 1 hidden line".to_owned(),
            Some(n) => format!("Show all {n} hidden lines"),
            None => "Show the rest of the file".into(),
        };
        row()
            .w_full()
            .flex_none()
            .h(px(26.))
            .bg(rgb(0x0f1723))
            .child(buttons)
            .child(
                label(gap.header.clone(), 0xe6edf3, 12.)
                    .pl(px(SIGN))
                    .pr(px(12.))
                    .min_w_0()
                    .truncate(),
            )
            .child(
                row()
                    .id(("expand-all", index))
                    .flex_none()
                    .font_family("Geist")
                    .px(px(6.))
                    .h(px(20.))
                    .rounded(px(SMALL_RADIUS))
                    .tab_index(0)
                    .border_1()
                    .border_color(gpui::rgba(0))
                    .focus_visible(|s| s.border_color(rgb(FOCUS)))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0x1b314d)))
                    .child(label(all, 0x4493f8, 12.))
                    .on_click(cx.listener(move |b, _, _, cx| b.expand(index, Expand::All, cx))),
            )
            .when(self.tabs.review().loading(), |el| {
                el.child(Refresh::loading(12.))
            })
    }

    fn expand(&mut self, gap: usize, dir: Expand, cx: &mut Context<Self>) {
        let (top, bottom) = self.tabs.review_mut().shown.entry(gap).or_default();
        match dir {
            Expand::Down => *top += STEP,
            Expand::Up => *bottom += STEP,
            Expand::All => *top = usize::MAX / 2,
        }
        cx.notify();
    }

    fn note(&self, note: Note, placed: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = self.tabs.review();
        match note {
            Note::Editor => {
                let Some((a, b)) = state.selected else {
                    return div().into_any_element();
                };
                self.note_editor(a, b, cx).into_any_element()
            }
            Note::Draft(index) => {
                let Some(draft) = state.drafts.get(index) else {
                    return div().into_any_element();
                };
                card()
                    .p(px(10.))
                    .gap(px(ICON_GAP))
                    .child(label(format!("Draft · {}", place(draft)), GOLD, 12.))
                    .child(
                        div()
                            .whitespace_normal()
                            .child(text(draft, "body").to_owned()),
                    )
                    .when(!state.sending, |el| {
                        el.child(button("Remove").self_end().id(("remove", index)).on_click(
                            cx.listener(move |b, _, _, cx| {
                                let drafts = &mut b.tabs.review_mut().drafts;
                                if index < drafts.len() {
                                    drafts.remove(index);
                                }
                                cx.notify()
                            }),
                        ))
                    })
                    .into_any_element()
            }
            Note::Thread(id) => {
                let mut thread = card();
                let comments = state.comments.iter().filter(|c| view::root(c) == id);
                for (i, c) in comments.enumerate() {
                    let mut title = format!("@{}", text(&c["user"], "login"));
                    if i == 0 {
                        title = format!("{title} · {}", place(c));
                        if !placed && c["line"].is_u64() {
                            title.push_str(" · not in this view");
                        }
                    }
                    thread = thread.child(
                        col()
                            .flex_none()
                            .p(px(10.))
                            .gap(px(ICON_GAP))
                            .when(i > 0, |el| el.border_t_1().border_color(rgb(LINE)))
                            .child(label(title, MUTED, 12.).truncate())
                            .child(markdown::selectable(
                                self,
                                &format!("review-{}", c["id"]),
                                text(c, "body"),
                                self.tabs.review_item(),
                                cx,
                            )),
                    );
                }
                thread.into_any_element()
            }
        }
    }

    fn note_editor(&self, a: Line, b: Line, cx: &mut Context<Self>) -> Div {
        let range = if a == b {
            format!("Line {}", a.number)
        } else {
            format!(
                "Lines {}–{}",
                a.number.min(b.number),
                a.number.max(b.number)
            )
        };
        let range = if a.left {
            format!("{range} · deleted")
        } else {
            range
        };
        col()
            .gap(px(CONTROL_GAP))
            .child(label(range, MUTED, 12.))
            .child(self.input(Field::Note))
            .child(
                row()
                    .gap(px(CONTROL_GAP))
                    .justify_end()
                    .child(ghost().child("Cancel").id("discard").on_click(cx.listener(
                        |b, _, _, cx| {
                            b.tabs.review_mut().note.clear();
                            b.tabs.review_mut().selected = None;
                            cx.notify()
                        },
                    )))
                    .child(
                        submit("Add", self.accent, false)
                            .id("add")
                            .on_click(cx.listener(move |board, _, _, cx| {
                                let state = board.tabs.review_mut();
                                if let Some(f) = state.files.get(state.file)
                                    && !state.note.trim().is_empty()
                                {
                                    state.drafts.push(comment(
                                        text(f, "filename"),
                                        state.note.trim(),
                                        a,
                                        b,
                                    ));
                                    state.selected = None;
                                    state.note.clear();
                                    cx.notify()
                                }
                            })),
                    ),
            )
    }
}

#[test]
fn locations_name_ranges_sides_and_outdated_lines() {
    for (comment, expected) in [
        (json!({"line":8,"start_line":6,"side":"RIGHT"}), "L6–8"),
        (
            json!({"line":8,"start_line":null,"side":"LEFT"}),
            "L8 · deleted",
        ),
        (json!({"line":null,"original_line":4}), "Outdated · L4"),
        (json!({"line":null}), "Outdated"),
        (json!({"line":1,"subject_type":"file"}), "File comment"),
    ] {
        assert_eq!(place(&comment), expected);
    }
}

#[test]
fn stored_patches_color_every_line_and_files_keep_their_state() {
    let lines = [
        "@@ -1 +1,2 @@",
        "-/* a",
        "+let é = 1;",
        " b",
        "",
        "\\ No newline",
    ]
    .map(String::from);
    let colors = PatchColors::default();
    for i in 0..lines.len() {
        colors.line("a.rs", &lines, i);
    }
    let all = colors.0.get().unwrap();
    assert_eq!(all.len(), lines.len());
    assert_eq!(all[2][0].2, Token::Keyword);
    assert!(all[0].is_empty() && all[5].is_empty());
    let file = Document::new("a.rs", "/* a\nb */\r\n\tlet");
    assert_eq!(file.len(), 3);
    assert_eq!(file.0[1].1[..], [(0, 4, Token::Comment)]);
    assert_eq!(
        file.0[2],
        ("    let".into(), vec![(4, 7, Token::Keyword)].into())
    );
    assert_eq!(code_block("rust", "/* a\n*/ let").len(), 2);
}
