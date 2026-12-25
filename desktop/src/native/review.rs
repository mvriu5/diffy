use super::*;

mod diff;
mod patch;
mod remote;
mod search;
pub(super) mod syntax;
mod view;
mod viewed;
use diff::tool;
pub(super) use diff::{
    Document, PatchCache, PatchColors, clear_blocks, code_block, preview, token_color,
};
pub(super) use patch::Line;
use patch::patch_lines;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use workspace::arrange;

#[derive(Default)]
pub(super) struct ReviewState {
    pub files: Vec<V>,
    /// All files of the pull request while `files` only lists newer changes.
    pub full: Vec<V>,
    pub since: Option<remote::Since>,
    pub since_loading: bool,
    pub since_error: Option<&'static str>,
    pub draft_head: String,
    pub draft_path: String,
    pub file: usize,
    pub diff_scroll: view::DiffScroll,
    pub layout: RefCell<Option<Rc<view::Layout>>>,
    /// Width of the diff in the last frame.
    pub width: Rc<Cell<f32>>,
    pub note_focus: RefCell<Option<FocusHandle>>,
    /// Scroll to the comment editor in the next frame.
    pub reveal: Cell<bool>,
    pub loose_open: bool,
    pub ignore_space: bool,
    /// Hidden lines the user revealed in the open file.
    pub shown: patch::Shown,
    pub contents: HashMap<String, remote::Load>,
    pub merge_base: Option<String>,
    /// Changes whenever other files are listed, so late results are dropped.
    pub epoch: usize,
    pub viewed: viewed::Viewed,
    pub search: search::Search,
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
            self.shown.clear();
            self.search.current = 0;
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
                        state.show_all();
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
