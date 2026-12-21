use super::*;
use gpui::MouseButton;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct Line {
    hunk: usize,
    left: bool,
    number: usize,
}

#[derive(Default)]
pub(super) struct ReviewState {
    pub files: Vec<V>,
    pub draft_head: String,
    pub draft_path: String,
    pub file: usize,
    pub diff_scroll: gpui::UniformListScrollHandle,
    pub patch: PatchCache,
    pub jump: Option<String>,
    pub load_error: Option<&'static str>,
    pub warning: Option<&'static str>,
    pub close_blocked: bool,
    pub folded: HashSet<String>,
    pub nav: gpui::ScrollHandle,
    pub comments: Vec<V>,
    pub selected: Option<(Line, Line)>,
    pub dragging: bool,
    pub note: String,
    pub drafts: Vec<V>,
    pub sending: bool,
    pub loaded: bool,
    pub submitted: bool,
    pub decision: usize,
    pub summary: String,
}

impl Line {
    fn side(self) -> &'static str {
        if self.left { "LEFT" } else { "RIGHT" }
    }
}

pub(super) fn contains_line(patch: &str, number: usize, side: &str) -> bool {
    patch_lines(patch).any(|(_, pos)| pos.is_some_and(|p| p.number == number && p.side() == side))
}

pub(super) fn publish(api: &api::Backend, item: &V, payload: V) -> Result<()> {
    let path = format!("/repos/{}/pulls/{}", repo(item), number(item));
    let current = api.json(&path, None)?;
    if text(item, "headRefOid").is_empty() || current["head"]["sha"] != item["headRefOid"] {
        return Err("The branch changed. Please start a new review.");
    }
    api.json(&format!("{path}/reviews"), Some(payload))
        .map(|_| ())
}

fn patch_lines(patch: &str) -> impl Iterator<Item = (&str, Option<Line>)> {
    let (mut hunk, mut old, mut new) = (0, 0, 0);
    patch.lines().map(move |line| {
        if line.starts_with("@@ ") {
            let mut fields = line.split_whitespace().skip(1);
            let parse = |s: &str| s.get(1..)?.split(',').next()?.parse::<usize>().ok();
            old = fields.next().and_then(parse).unwrap_or_default();
            new = fields.next().and_then(parse).unwrap_or_default();
            hunk += 1;
            return (line, None);
        }
        let left = line.starts_with('-');
        if hunk == 0 || !(left || line.starts_with(['+', ' '])) {
            return (line, None);
        }
        let number = if left { old } else { new };
        if !line.starts_with('+') {
            old += 1
        }
        if !left {
            new += 1
        }
        (line, Some(Line { hunk, left, number }))
    })
}

fn comment(path: &str, body: &str, a: Line, b: Line) -> V {
    let (start, end) = if a.number <= b.number { (a, b) } else { (b, a) };
    let mut v = json!({"body":body,"path":path,"line":end.number,"side":end.side()});
    if start != end {
        v["start_line"] = json!(start.number);
        v["start_side"] = json!(start.side())
    }
    v
}

pub(super) fn comments(api: &api::Backend, item: &V) -> Result<Vec<V>> {
    let mut all = vec![];
    for page in 1..=30 {
        let result = api.json(
            &format!(
                "/repos/{}/pulls/{}/comments?per_page=100&page={page}",
                repo(item),
                number(item)
            ),
            None,
        )?;
        all.extend(nodes(&result).iter().cloned());
        if nodes(&result).len() < 100 {
            break;
        }
    }
    Ok(all)
}

// Both tabs use the same diff layout. Only the review workspace attaches selection handlers.
// Lines picked for a review comment turn blue over the page background, so added and
// removed lines no longer show their green or red through.
#[derive(Default)]
pub(super) struct PatchCache(std::cell::RefCell<Option<Arc<Patch>>>);
struct Patch {
    source: String,
    rows: Vec<(std::ops::Range<usize>, Option<Line>, Option<usize>)>,
    width: f32,
}
impl PatchCache {
    fn get(&self, source: &str) -> Arc<Patch> {
        let mut cache = self.0.borrow_mut();
        if let Some(patch) = cache.as_ref().filter(|p| p.source == source) {
            return patch.clone();
        }
        let mut old = 0;
        let mut longest = 0;
        let rows = patch_lines(source)
            .map(|(line, position)| {
                longest = longest.max(
                    line.chars()
                        .map(|c| if c == '\t' { 4 } else { 1 })
                        .sum::<usize>(),
                );
                if line.starts_with("@@ ") {
                    old = line
                        .split_whitespace()
                        .nth(1)
                        .and_then(|n| n.trim_start_matches('-').split(',').next()?.parse().ok())
                        .unwrap_or_default();
                }
                let left = (position.is_some() && !line.starts_with('+')).then(|| {
                    old += 1;
                    old - 1
                });
                let start = line.as_ptr() as usize - source.as_ptr() as usize;
                (start..start + line.len(), position, left)
            })
            .collect();
        let patch = Arc::new(Patch {
            source: source.into(),
            rows,
            width: 102. + longest as f32 * 7.2,
        });
        *cache = Some(patch.clone());
        patch
    }
}
impl Patch {
    fn render(&self, i: usize, selected: impl Fn(Line) -> bool) -> Div {
        let (span, position, old) = &self.rows[i];
        let line = &self.source[span.clone()];
        let left = old.map(|n| n.to_string()).unwrap_or_default();
        let right = position
            .filter(|p| !p.left)
            .map(|p| p.number.to_string())
            .unwrap_or_default();
        let line_width = px(self.width);
        let (bg, gutter) = match line.chars().next() {
            Some('+') => (0x102114, 0x1f4d28),
            Some('-') => (0x231211, 0x521f1d),
            Some('@') => (0x0f1723, 0x1c4072),
            _ => (BG, BG),
        };
        let picked = position.is_some_and(&selected);
        let (bg, gutter, number) = if picked {
            (0x142131, 0x1b314d, 0x4493f8)
        } else {
            (bg, gutter, 0xe6edf3)
        };
        row()
            .flex_none()
            .min_w_full()
            .w(line_width)
            .relative()
            .h(px(20.))
            .bg(rgb(bg))
            .children([left, right].map(|n| {
                label(n, number, 12.)
                    .bg(rgb(gutter))
                    .h_full()
                    .w(px(40.))
                    .pr(px(8.))
                    .text_right()
                    .flex_none()
            }))
            .child(
                div()
                    .pl(px(4.))
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(rgb(0xe6edf3))
                    .child(code_line(line)),
            )
    }
}
pub(super) fn preview(f: &V, i: usize, cache: &PatchCache) -> Div {
    let patch = cache.get(text(f, "patch"));
    let count = patch.rows.len();
    let view = col().font_family("Geist Mono").text_size(px(12.));
    if count == 0 {
        return view.child(label("No text diff available.", MUTED, 13.).p(px(12.)));
    }
    view.child(
        gpui::uniform_list(("preview", i), count, move |range, _, _| {
            range.map(|index| patch.render(index, |_| false)).collect()
        })
        .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
        .w_full()
        .h(px(20. * count.min(24) as f32)),
    )
}
impl ReviewState {
    pub fn unsaved(&self) -> bool {
        !self.drafts.is_empty() || !self.note.is_empty() || !self.summary.is_empty()
    }
    pub fn focus_file(&mut self, path: &str) {
        if let Some(idx) = self.files.iter().position(|f| text(f, "filename") == path) {
            self.change_file(idx);
        }
    }
    pub(super) fn change_file(&mut self, idx: usize) {
        if idx != self.file && self.note.trim().is_empty() {
            self.file = idx;
            self.reveal_file();
            self.selected = None;
            self.dragging = false;
            self.diff_scroll = Default::default();
        }
    }
}
pub(super) const EVENTS: [&str; 3] = ["COMMENT", "APPROVE", "REQUEST_CHANGES"];
pub(super) const LABELS: [&str; 3] = ["Comment", "Approve", "Request changes"];

fn draft_location(draft: &V) -> String {
    let path = text(draft, "path");
    let end = &draft["line"];
    let side = if draft["side"] == "LEFT" {
        " · deleted"
    } else {
        ""
    };
    match draft["start_line"].as_u64() {
        Some(start) => format!("{path} · L{start}–{end}{side}"),
        None => format!("{path} · L{end}{side}"),
    }
}

pub(super) fn decisions(
    choice: usize,
    own: bool,
    sending: bool,
    on_select: impl Fn(&mut Board, usize, &mut Context<Board>) + Copy + 'static,
    cx: &mut Context<Board>,
) -> Div {
    let mut list = row().flex_wrap().gap(px(8.));
    for (i, title) in LABELS.into_iter().enumerate() {
        let active = choice == i;
        let blocked = own && i != 0;
        let ink = [FG, GREEN, RED][i];
        let glyph = ["discussion", "check", "pencil"][i];
        let card = row()
            .id(("review-decision", i))
            .flex_grow_1()
            .flex_shrink_0()
            .tab_index(0)
            .tab_stop(!blocked && !sending)
            .gap(px(8.))
            .h(px(42.))
            .px(px(12.))
            .justify_center()
            .rounded(px(CARD_RADIUS))
            .border_1()
            .border_color(rgb(if active { ink } else { CONTROL_LINE }))
            .bg(if active { tinted(ink, 24) } else { rgb(BG) })
            .focus_visible(|s| s.border_color(rgb(FOCUS)))
            .when(blocked, |el| el.opacity(0.45))
            .when(!blocked && !sending, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.border_color(rgb(ink)).bg(tinted(ink, 28)))
                    .on_click(cx.listener(move |b, _, _, cx| on_select(b, i, cx)))
            })
            .child(if i == 1 && active && !cx.reduce_motion() {
                motion::tick(GREEN).into_any_element()
            } else {
                icon(glyph, if active { ink } else { MUTED })
                    .size(px(16.))
                    .into_any_element()
            })
            .child(
                label(title, if active { ink } else { FG }, 13.).font_weight(FontWeight::MEDIUM),
            );
        list = list.child(card);
    }
    let hint = if own {
        "You can only comment on your own pull request."
    } else {
        match choice {
            1 => "Approve these changes. Other merge requirements may still apply.",
            2 => "Explain what needs to change before merging.",
            _ => "Leave feedback without approving or requesting changes.",
        }
    };
    col()
        .flex_none()
        .gap(px(7.))
        .child(list)
        .child(label(hint, MUTED, 12.).whitespace_normal())
}

impl Board {
    pub(super) fn diff(&self, f: &V, cx: &mut Context<Self>) -> Div {
        let patch = self.tabs.review().patch.get(text(f, "patch"));
        let count = patch.rows.len();
        let scroll = self
            .tabs
            .review()
            .diff_scroll
            .0
            .borrow()
            .base_handle
            .clone();
        let mut lines = col().flex_1().min_h_0();
        let range = self.tabs.review().selected;
        let picked = move |p: Line| {
            range.is_some_and(|(a, b)| {
                a.hunk == p.hunk
                    && a.left == p.left
                    && (a.number.min(b.number)..=a.number.max(b.number)).contains(&p.number)
            })
        };
        let list = gpui::uniform_list(
            ("diff", self.tabs.review().file),
            count,
            cx.processor(move |board, indices: std::ops::Range<usize>, _, cx| {
                indices
                    .map(|i| {
                        let position = patch.rows[i].1;
                        let entry = patch.render(i, picked);
                        let mut entry = entry.id(("line", i)).group("diff-row");
                        if let Some(pos) = position
                            && board.tabs.changes_id().is_none()
                        {
                            entry = entry
                                .cursor_pointer()
                                .child(
                                    row()
                                        .absolute()
                                        .left(px(70.))
                                        .top_0()
                                        .size(px(19.))
                                        .rounded(px(SMALL_RADIUS))
                                        .bg(rgb(board.accent.base))
                                        .text_color(rgb(board.accent.foreground()))
                                        .justify_center()
                                        .invisible()
                                        .group_hover("diff-row", |s| s.visible())
                                        .child("+"),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |b, _, _, cx| {
                                        if !b.tabs.review().note.trim().is_empty()
                                            || b.tabs.review().sending
                                        {
                                            return;
                                        }
                                        b.tabs.review_mut().selected = Some((pos, pos));
                                        b.tabs.review_mut().dragging = true;
                                        b.autofocus = Some(Field::Note);
                                        cx.notify()
                                    }),
                                )
                                .on_mouse_move(cx.listener(
                                    move |b, e: &gpui::MouseMoveEvent, _, cx| {
                                        if b.tabs.review().dragging
                                            && e.pressed_button == Some(MouseButton::Left)
                                            && let Some((a, last)) = b.tabs.review().selected
                                            && a.left == pos.left
                                            && a.hunk == pos.hunk
                                            && pos != last
                                        {
                                            b.tabs.review_mut().selected = Some((a, pos));
                                            cx.notify()
                                        }
                                    },
                                ));
                        }
                        entry
                    })
                    .collect()
            }),
        )
        .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.tabs.review().diff_scroll)
        .size_full();
        if count > 0 {
            lines = lines.child(list)
        } else {
            lines = lines.child(label("No text diff available.", MUTED, 13.).p(px(12.)))
        }
        let path = text(f, "filename");
        let url = text(f, "blob_url").to_string();
        let head = row()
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
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .child(label(format!("+{}", f["additions"]), GREEN, 12.).font_family("Geist Mono"))
            .child(label(format!("−{}", f["deletions"]), RED, 12.).font_family("Geist Mono"))
            .when(!url.is_empty(), |el| {
                el.child(details::open_button(&url, "blob"))
            });
        col().flex_1().min_w_0().min_h_0().child(
            col()
                .flex_1()
                .min_h_0()
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(CARD_RADIUS))
                .overflow_hidden()
                .child(head)
                .child(
                    col()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(lines.font_family("Geist Mono").text_size(px(12.)))
                        .child(workspace::scroll_track(&scroll, false, "diff-y", cx)),
                )
                .child(workspace::scroll_track(&scroll, true, "diff-x", cx)),
        )
    }

    pub(super) fn comments_panel(
        &self,
        width: Option<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let state = self.tabs.review();
        let path = state
            .files
            .get(self.tabs.review().file)
            .map(|f| text(f, "filename"))
            .unwrap_or("");
        let mut panel = col()
            .id("comments")
            .min_h_0()
            .overflow_y_scroll()
            .flex_none()
            .when_some(width, |el, w| el.w(px(w)).h_full())
            .when(width.is_none(), |el| {
                el.w_full().max_h(gpui::relative(0.28))
            })
            .gap(px(GROUP_GAP))
            .child(label("Comments", FG, 13.).font_weight(FontWeight::SEMIBOLD));
        if state.submitted && !state.unsaved() && state.selected.is_none() {
            panel = panel.child(success_notice("Review submitted to GitHub"));
        }
        if let Some((a, b)) = state.selected
            && self.tabs.rendering.is_none()
        {
            let range = if a == b {
                format!("Line {}", a.number)
            } else {
                format!(
                    "Lines {}–{}",
                    a.number.min(b.number),
                    a.number.max(b.number)
                )
            };
            panel =
                panel
                    .child(label(range, MUTED, 12.))
                    .child(div().text_size(px(13.)).child(self.input(Field::Note)))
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
                            .child(submit("Add", self.accent, false).id("add").on_click(
                                cx.listener(move |board, _, _, cx| {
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
                                }),
                            )),
                    );
        }
        let mut count = 0;
        for (idx, c) in state.drafts.iter().enumerate() {
            if text(c, "path") != path {
                continue;
            }
            count += 1;
            panel = panel.child(
                card()
                    .p(px(10.))
                    .gap(px(ICON_GAP))
                    .text_size(px(13.))
                    .child(label(format!("Draft · L{}", c["line"]), GOLD, 12.))
                    .child(text(c, "body").to_owned())
                    .when(!state.sending, |el| {
                        el.child(button("Remove").self_end().id(("remove", idx)).on_click(
                            cx.listener(move |b, _, _, cx| {
                                b.tabs.review_mut().drafts.remove(idx);
                                cx.notify()
                            }),
                        ))
                    }),
            );
        }
        for c in state.comments.iter().filter(|c| text(c, "path") == path) {
            count += 1;
            panel = panel.child(
                card()
                    .p(px(10.))
                    .gap(px(ICON_GAP))
                    .text_size(px(13.))
                    .child(
                        label(
                            format!(
                                "@{} · {}",
                                text(&c["user"], "login"),
                                c["line"]
                                    .as_u64()
                                    .map(|n| format!("L{n}"))
                                    .unwrap_or_else(|| "outdated".into())
                            ),
                            MUTED,
                            12.,
                        )
                        .truncate(),
                    )
                    .child(markdown::selectable(
                        self,
                        &format!("review-{}", c["id"]),
                        text(c, "body"),
                        self.tabs.review_item(),
                        cx,
                    )),
            )
        }
        if count == 0 && state.selected.is_none() {
            panel = panel.child(
                div()
                    .text_size(px(11.7))
                    .line_height(px(18.))
                    .text_color(rgb(MUTED))
                    .child("Click the plus or drag across several lines to comment."),
            )
        }
        panel
    }

    pub(super) fn finish_panel(
        &self,
        _viewport: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = self.tabs.review();
        let own = self.tabs.review_item().is_some_and(|pr| {
            let login = text(&self.data.viewer, "login");
            !login.is_empty() && login.eq_ignore_ascii_case(text(&pr["author"], "login"))
        });
        let mut body = col()
            .id("review-content")
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(12.))
            .child(
                col()
                    .flex_none()
                    .gap(px(6.))
                    .child(label("Review summary", FG, 13.).font_weight(FontWeight::SEMIBOLD))
                    .child(div().text_size(px(13.)).child(self.input(Field::Summary))),
            );
        if !state.drafts.is_empty() {
            let mut previews = card();
            for (i, draft) in state.drafts.iter().enumerate() {
                previews = previews.child(
                    col()
                        .flex_none()
                        .p(px(10.))
                        .gap(px(3.))
                        .when(i > 0, |el| el.border_t_1().border_color(rgb(LINE)))
                        .child(label(draft_location(draft), MUTED, 12.).whitespace_normal())
                        .child(label(text(draft, "body").to_owned(), FG, 13.).whitespace_normal()),
                );
            }
            body = body.child(previews);
        }
        body = body.child(decisions(
            state.decision,
            own,
            state.sending,
            |b, i, cx| {
                b.tabs.review_mut().decision = i;
                cx.notify()
            },
            cx,
        ));
        let header = row()
            .flex_none()
            .gap(px(10.))
            .child(heading("Finish review"))
            .when_some(self.tabs.review_item(), |el, item| {
                el.child(
                    label(format!("{} #{}", repo(item), number(item)), MUTED, 12.)
                        .min_w_0()
                        .truncate(),
                )
            });
        let mut panel = dialog_card()
            .w(px(520.))
            .max_h_full()
            .child(header)
            .child(body);
        let disabled = state.sending
            || (own && state.decision != 0)
            || (state.summary.trim().is_empty()
                && (state.decision == 2 || (state.decision == 0 && state.drafts.is_empty())));
        if let Some(e) = self.error.or(state.warning) {
            panel = panel.child(error_notice(e))
        }
        panel = panel.child(
            dialog_footer()
                .child(
                    label(
                        match state.drafts.len() {
                            0 => "No line comments".to_string(),
                            1 => "1 line comment".to_string(),
                            n => format!("{n} line comments"),
                        },
                        MUTED,
                        12.,
                    )
                    .flex_1(),
                )
                .child(
                    ghost()
                        .child("Cancel")
                        .id("cancel-review")
                        .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                )
                .child(
                    submit(
                        if state.sending {
                            "Sending …"
                        } else {
                            "Submit to GitHub"
                        },
                        self.accent,
                        disabled,
                    )
                    .id("submit-review")
                    .when(!disabled, |el| {
                        el.cursor_pointer()
                            .on_click(cx.listener(|b, _, _, cx| b.send_comments(cx)))
                    }),
                ),
        );
        let popup = panel
            .id("finish-popup")
            .on_mouse_down_out(cx.listener(|b, _, _, cx| b.action("close", cx)));
        div()
            .absolute()
            .inset_0()
            .flex()
            .occlude()
            .p(px(12.))
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000073))
            .child(if cx.reduce_motion() {
                popup.into_any_element()
            } else {
                motion::dialog(popup, false).into_any_element()
            })
    }
    fn send_comments(&mut self, cx: &mut Context<Self>) {
        let (Some(api), Some(item)) = (self.api.clone(), self.tabs.review_item().cloned()) else {
            return;
        };
        if self.tabs.review().sending {
            return;
        }
        let Some(id) = self.tabs.current().map(|p| p.id) else {
            return;
        };
        let owner = api.clone();
        let event = EVENTS[self.tabs.review().decision];
        let payload = json!({"event":event,"body":self.tabs.review().summary.trim(),"commit_id":item["headRefOid"],"comments":self.tabs.review().drafts});
        self.tabs.review_mut().sending = true;
        self.tabs.review_mut().warning = None;
        self.tabs.review_mut().submitted = false;
        self.error = None;
        cx.notify();
        let task = cx.background_spawn(async move {
            publish(&api, &item, payload).map(|_| comments(&api, &item))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                let active = b.tabs.current().is_some_and(|p| p.id == id);
                let Some(state) = b.tabs.review_by_id(id) else {
                    return;
                };
                state.sending = false;
                match result {
                    Ok(comments) => {
                        if active && b.panel == "finish" {
                            b.panel.clear();
                        }
                        state.summary.clear();
                        state.decision = 0;
                        state.drafts.clear();
                        state.submitted = true;
                        if let Ok(c) = comments {
                            state.comments = c
                        }
                        if b.tabs.save(b.tab).is_err() {
                            b.error = Some("Review sent. Could not clear the local draft.");
                        }
                    }
                    Err(err) => state.warning = Some(err),
                }
                cx.notify()
            });
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patch_sides_and_reverse_ranges() {
        let lines: Vec<_> =
            patch_lines("@@ -4,2 +6,3 @@\n-old\n+new\n+extra\n same\n@@ -13 +17 @@\n-x")
                .filter_map(|(_, p)| p)
                .collect();
        assert_eq!(lines[0].number, 4);
        assert!(lines[0].left);
        assert_eq!(lines[3].number, 8);
        assert_ne!(lines[4].hunk, lines[0].hunk);
        let c = comment("test", "ok", lines[3], lines[1]);
        assert_eq!(c["start_line"], 6);
        assert_eq!(c["line"], 8);
        assert_eq!(c["start_side"], "RIGHT");
        assert_eq!(draft_location(&c), "test · L6–8");
        let removed = comment("old.rs", "check", lines[0], lines[0]);
        assert_eq!(draft_location(&removed), "old.rs · L4 · deleted");
    }
}
pub(super) fn code_line(line: &str) -> gpui::StyledText {
    let code = if line.starts_with(['+', '-', ' ']) {
        format!("{} {}", &line[..1], &line[1..])
    } else {
        line.to_owned()
    };
    source_line(&code)
}

pub(super) fn source_line(line: &str) -> gpui::StyledText {
    let code = line.replace('\t', "    ");
    let mut ranges = vec![];
    let mut it = code.char_indices().peekable();
    while let Some((start, ch)) = it.next() {
        if start > 16384 || line.starts_with("@@") {
            break;
        }
        let color = if code[start..].starts_with("//") {
            while it.next().is_some() {}
            0x8b949e
        } else if matches!(ch, '"' | '\u{27}' | '`') {
            while let Some((_, c)) = it.next() {
                if c == '\\' {
                    it.next();
                } else if c == ch {
                    break;
                }
            }
            0xa5d6ff
        } else if ch.is_alphanumeric() || ch == '_' {
            while it
                .peek()
                .is_some_and(|(_, c)| c.is_alphanumeric() || *c == '_')
            {
                it.next();
            }
            let end = it.peek().map_or(code.len(), |p| p.0);
            match &code[start..end] {
                "import" | "export" | "from" | "const" | "let" | "var" | "if" | "else"
                | "async" | "await" | "return" | "function" | "class" | "extends" | "interface"
                | "type" | "typeof" | "new" | "pub" | "use" | "fn" | "impl" | "struct" | "def"
                | "for" | "in" | "match" | "mut" | "as" => 0xff7b72,
                "true" | "false" | "null" | "undefined" => 0x79c0ff,
                _ if code[end..].starts_with('(') || code[..start].ends_with('@') => 0xd2a8ff,
                _ if ch.is_numeric() || code[..start].ends_with("const ") => 0x79c0ff,
                _ => continue,
            }
        } else if ch == '=' {
            0xff7b72
        } else {
            continue;
        };
        let end = it.peek().map_or(code.len(), |p| p.0);
        ranges.push((
            start..end,
            gpui::HighlightStyle {
                color: Some(rgb(color).into()),
                ..Default::default()
            },
        ));
    }
    gpui::StyledText::new(code).with_highlights(ranges)
}

#[test]
fn virtual_rows_keep_line_numbers_across_hunks_and_reuse_the_index() {
    let cache = PatchCache::default();
    let text = "@@ -21,2 +90,2 @@\r\n-old\r\n+new\r\n context\r\n@@ -77 +4 @@\n-Ü\n+🙂";
    let p = cache.get(text);
    assert_eq!(p.rows[3].2, Some(22));
    assert_eq!(p.rows[3].1.unwrap().number, 91);
    assert_eq!(p.rows[5].2, Some(77));
    assert_eq!(&p.source[p.rows[6].0.clone()], "+🙂");
    assert_eq!(p.rows[6].1.unwrap().number, 4);
    assert!(Arc::ptr_eq(&p, &cache.get(text)));
    assert!(cache.get("").rows.is_empty());
}

#[test]
#[ignore = "local performance measurement"]
fn measure_diff() {
    let cache = PatchCache::default();
    let source = format!(
        "@@ -0,0 +1,50000 @@\n{}",
        "+const sample = 42;\n".repeat(50000)
    );
    let start = std::time::Instant::now();
    let patch = cache.get(&source);
    let cold = start.elapsed();
    assert!(patch.rows.len() >= 50000);
    let start = std::time::Instant::now();
    for _ in 0..100 {
        assert!(Arc::ptr_eq(&patch, &cache.get(&source)));
    }
    println!(
        "50000 lines: parse {cold:?}, 100 cache hits {:?}",
        start.elapsed()
    );
}
