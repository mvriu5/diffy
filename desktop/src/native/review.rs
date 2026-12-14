use super::*;
use gpui::MouseButton;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Line {
    hunk: usize,
    left: bool,
    number: usize,
}

#[derive(Default)]
pub(super) struct ReviewState {
    pub files: Vec<V>,
    pub file: usize,
    pub diff_scroll: gpui::ScrollHandle,
    pub jump: Option<String>,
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
fn diff_rows<'a>(
    f: &'a V,
    selected: impl Fn(Line) -> bool + 'a,
) -> impl Iterator<Item = (usize, Option<Line>, Div)> + 'a {
    let mut old = 0usize;
    let longest = text(f, "patch")
        .lines()
        .map(|line| {
            line.chars()
                .map(|c| if c == '\t' { 4 } else { 1 })
                .sum::<usize>()
        })
        .max()
        .unwrap_or(0);
    let line_width = px(102. + longest as f32 * 7.2);

    patch_lines(text(f, "patch"))
        .enumerate()
        .map(move |(i, (line, position))| {
            let (bg, gutter) = match line.chars().next() {
                Some('+') => (0x102114, 0x1f4d28),
                Some('-') => (0x231211, 0x521f1d),
                Some('@') => {
                    old = line
                        .split_whitespace()
                        .nth(1)
                        .and_then(|n| n.trim_start_matches('-').split(',').next()?.parse().ok())
                        .unwrap_or_default();
                    (0x0f1723, 0x1c4072)
                }
                _ => (BG, BG),
            };
            let picked = position.is_some_and(&selected);
            let (bg, gutter, number) = if picked {
                (0x142131, 0x1b314d, 0x4493f8)
            } else {
                (bg, gutter, 0xe6edf3)
            };
            let mut left = String::new();
            let mut right = String::new();
            if let Some(pos) = position {
                if !line.starts_with('+') {
                    left = old.to_string();
                    old += 1
                }
                if !pos.left {
                    right = pos.number.to_string()
                }
            }

            let entry = row()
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
                );

            (i, position, entry)
        })
}
pub(super) fn preview(f: &V) -> Div {
    let mut view = col().font_family("Geist Mono").text_size(px(12.));
    if text(f, "patch").is_empty() {
        return view.child(label("No text diff available.", MUTED, 13.).p(px(12.)));
    }
    for (_, _, line) in diff_rows(f, |_| false) {
        view = view.child(line)
    }
    view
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
            self.diff_scroll.set_offset(Default::default());
        }
    }
}
impl Board {
    pub(super) fn diff(&self, f: &V, cx: &mut Context<Self>) -> Div {
        let mut lines = col()
            .id(("diff", self.tabs.review().file))
            .overflow_scroll()
            .track_scroll(&self.tabs.review().diff_scroll)
            .min_h_0();
        let range = self.tabs.review().selected;
        let picked = move |p: Line| {
            range.is_some_and(|(a, b)| {
                a.hunk == p.hunk
                    && a.left == p.left
                    && (a.number.min(b.number)..=a.number.max(b.number)).contains(&p.number)
            })
        };
        for (i, position, entry) in diff_rows(f, picked) {
            let mut entry = entry.id(("line", i)).group("diff-row");
            if let Some(pos) = position
                && self.tabs.changes_id().is_none()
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
                            .bg(rgb(self.accent.base))
                            .justify_center()
                            .invisible()
                            .group_hover("diff-row", |s| s.visible())
                            .child("+"),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |b, _, _, cx| {
                            if !b.tabs.review().note.trim().is_empty() || b.tabs.review().sending {
                                return;
                            }
                            b.tabs.review_mut().selected = Some((pos, pos));
                            b.tabs.review_mut().dragging = true;
                            b.autofocus = Some(Field::Note);
                            cx.notify()
                        }),
                    )
                    .on_mouse_move(cx.listener(move |b, e: &gpui::MouseMoveEvent, _, cx| {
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
                    }));
            }
            lines = lines.child(entry);
        }
        if text(f, "patch").is_empty() {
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
                .min_h_0()
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(CARD_RADIUS))
                .overflow_hidden()
                .child(head)
                .child(
                    col()
                        .relative()
                        .min_h_0()
                        .child(lines.font_family("Geist Mono").text_size(px(12.)))
                        .child(workspace::scroll_track(
                            &self.tabs.review().diff_scroll,
                            false,
                            "diff-y",
                            cx,
                        )),
                )
                .child(workspace::scroll_track(
                    &self.tabs.review().diff_scroll,
                    true,
                    "diff-x",
                    cx,
                )),
        )
    }

    pub(super) fn comments_panel(
        &self,
        width: f32,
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
            .overflow_y_scroll()
            .flex_none()
            .w(px(width))
            .gap(px(GROUP_GAP))
            .child(label("Comments", FG, 13.).font_weight(FontWeight::SEMIBOLD));
        if let Some((a, b)) = state.selected {
            let range = if a == b {
                format!("Line {}", a.number)
            } else {
                format!(
                    "Lines {}–{}",
                    a.number.min(b.number),
                    a.number.max(b.number)
                )
            };
            panel = panel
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
                        .child(primary(self.accent, button("Add")).id("add").on_click(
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
                                    .unwrap_or_else(|| "veraltet".into())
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
        if state.submitted {
            panel = panel.child(label("Review sent", GREEN, 13.))
        }
        panel
    }

    pub(super) fn finish_panel(
        &self,
        viewport: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = self.tabs.review();
        let own = self.tabs.review_item().is_some_and(|pr| {
            text(&pr["author"], "login") == text(&self.data.viewer, "login")
                && !text(&self.data.viewer, "login").is_empty()
        });
        let mut panel = dialog_card()
            .w(px(440.))
            .child(heading("Finish review"))
            .child(div().text_size(px(13.)).child(self.input(Field::Summary)));
        let mut methods = col()
            .flex_none()
            .border_1()
            .border_color(rgb(CONTROL_LINE))
            .rounded(px(CARD_RADIUS))
            .overflow_hidden();
        for (i, name) in ["Comment", "Approve", "Request changes"]
            .into_iter()
            .enumerate()
        {
            let blocked = own && i != 0;
            let hint = if blocked {
                "Not possible on your own pull request."
            } else {
                [
                    "Feedback without explicit approval.",
                    "The changes can be merged.",
                    "Something must change before merging.",
                ][i]
            };
            methods = methods.child(
                row()
                    .id(("decision", i))
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(9.))
                    .when(i != 0, |el| el.border_t_1().border_color(rgb(LINE)))
                    .child(radio(self.accent, i == state.decision))
                    .child(
                        col()
                            .child(label(name, FG, 13.).font_weight(FontWeight::SEMIBOLD))
                            .child(label(hint, MUTED, 12.).line_height(px(18.))),
                    )
                    .when(blocked, |el| el.opacity(0.5))
                    .when(!blocked && !state.sending, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(rgb(HOVER)))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.tabs.review_mut().decision = i;
                                cx.notify()
                            }))
                    }),
            );
        }
        panel = panel.child(methods);
        let disabled = state.sending
            || (own && state.decision != 0)
            || (state.summary.trim().is_empty()
                && (state.decision == 2 || (state.decision == 0 && state.drafts.is_empty())));
        if let Some(e) = self.error {
            panel = panel.child(div().text_color(rgb(RED)).child(e))
        }
        panel = panel.child(
            row()
                .justify_end()
                .gap(px(GROUP_GAP))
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
                            "Submit"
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
        let top = (231.
            + self.tabs.height()
            + f32::from(
                self.tabs
                    .current()
                    .map(|p| p.scroll.offset().y)
                    .unwrap_or_default(),
            ))
        .min(f32::from(viewport.height) - 390.)
        .max(12.);
        let right = ((f32::from(viewport.width) - 1810.).max(0.) / 2.) + 34.;
        let popup = col()
            .id("finish-popup")
            .max_h_full()
            .overflow_y_scroll()
            .child(panel)
            .on_mouse_down_out(cx.listener(|b, _, _, cx| b.action("close", cx)));
        div()
            .absolute()
            .inset_0()
            .flex()
            .occlude()
            .items_start()
            .justify_end()
            .pt(px(top))
            .pb(px(12.))
            .pr(px(right))
            .child(motion::dialog(popup, true))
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
        let event = ["COMMENT", "APPROVE", "REQUEST_CHANGES"][self.tabs.review().decision];
        let payload = json!({"event":event,"body":self.tabs.review().summary.trim(),"commit_id":item["headRefOid"],"comments":self.tabs.review().drafts});
        self.tabs.review_mut().sending = true;
        self.error = None;
        cx.notify();
        let task = cx.background_spawn(async move {
            let current = api.json(
                &format!("/repos/{}/pulls/{}", repo(&item), number(&item)),
                None,
            )?;
            if current["head"]["sha"] != item["headRefOid"] {
                return Err("The branch changed. Please reopen the review.");
            }
            let result = api.json(
                &format!("/repos/{}/pulls/{}/reviews", repo(&item), number(&item)),
                Some(payload),
            );
            result.map(|_| comments(&api, &item))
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
                        if active {
                            b.panel.clear();
                        }
                        state.summary.clear();
                        state.decision = 0;
                        state.drafts.clear();
                        state.submitted = true;
                        if let Ok(c) = comments {
                            state.comments = c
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
    }
}
pub(super) fn code_line(line: &str) -> gpui::StyledText {
    let code = if line.starts_with(['+', '-', ' ']) {
        format!("{} {}", &line[..1], &line[1..])
    } else {
        line.to_owned()
    };
    let code = code.replace('\t', "    ");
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
