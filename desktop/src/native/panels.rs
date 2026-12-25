use super::*;

pub(super) type Choose = std::rc::Rc<dyn Fn(usize, &mut Board, &mut Context<Board>)>;
#[derive(Default)]
pub(super) struct Choices {
    path: String,
    next: usize,
    pub names: Vec<String>,
    pub loading: bool,
    pub error: Option<&'static str>,
    seen: HashSet<String>,
}

impl Choices {
    fn near_end(&self, end: usize) -> bool {
        self.next != 0
            && !self.loading
            && self.error.is_none()
            && end.saturating_add(12) >= self.names.len()
    }

    fn append(&mut self, values: Vec<String>, more: bool) {
        for name in values {
            if self.seen.insert(name.clone()) {
                self.names.push(name);
            }
        }
        self.next = if more { self.next + 1 } else { 0 };
        if !more {
            self.seen = HashSet::new();
        }
    }
}

impl Board {
    /// Register one keyboard handler for the full list and build only visible rows.
    pub(super) fn virtual_options(
        &self,
        id: &'static str,
        count: usize,
        row: impl Fn(usize, &Board) -> (String, bool, Option<Div>, Option<u32>) + 'static,
        choose: Choose,
        cx: &mut Context<Self>,
    ) -> Div {
        let board = cx.entity();
        let mut nav = self.nav.borrow_mut();
        nav.list = Some((count, choose.clone()));
        let index = nav.index;
        let request = self.request_id;
        let more = id == "repositories";
        let list = gpui::uniform_list(id, count, move |range, _, cx| {
            if more && board.read(cx).choices.near_end(range.end) {
                let board = board.downgrade();
                cx.defer(move |cx| {
                    let _ = board.update(cx, |b, cx| {
                        if b.request_id == request
                            && b.options_open
                            && b.choices.names.len() == count
                        {
                            b.next_choices(cx);
                        }
                    });
                });
            }
            range
                .map(|i| {
                    let (name, selected, avatar, color) = row(i, board.read(cx));
                    let action = choose.clone();
                    let board = board.downgrade();
                    select_option(("choice", i), selected)
                        .when(index == Some(i), |el| el.bg(rgb(ACTIVE)))
                        .when_some(avatar, |el, a| el.child(a))
                        .when_some(color, |el, c| el.child(dot(c).size(px(7.))))
                        .child(label(name, FG, 13.).truncate().flex_1().min_w_0())
                        .when(selected, |el| el.child(motion::tick(FG)))
                        .on_click(move |_, _, cx| {
                            let _ = board.update(cx, |b, cx| action(i, b, cx));
                        })
                })
                .collect()
        })
        .track_scroll(&nav.scroll)
        .size_full();
        div()
            .w_full()
            .h(px((count.min(8) * 32) as f32))
            .overflow_hidden()
            .child(list)
    }

    pub(super) fn next_choices(&mut self, cx: &mut Context<Self>) {
        if self.choices.next == 0
            || self.choices.loading
            || !matches!(self.panel.as_str(), "issue" | "pr")
        {
            return;
        }
        if self.choices.next > 500 {
            self.choices.error = Some("Too many results to load this GitHub collection.");
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let request = self.request_id;
        let panel = self.panel.clone();
        let pr = panel == "pr";
        let base = self.form.base.clone();
        let path = pagination::page_url(&self.choices.path, self.choices.next);
        self.choices.loading = true;
        self.choices.error = None;
        let key = format!("{path}#{base}");
        let load = self.lookups.choices.loader(&key, move || {
            let V::Array(rows) = api.json(&path, None)? else {
                return Err("Invalid GitHub collection.");
            };
            let more = rows.len() == 100;
            let names = rows
                .iter()
                .filter(|v| v["archived"] != true)
                .map(|v| text(v, if pr { "name" } else { "full_name" }))
                .filter(|s| !s.is_empty() && *s != base)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            Ok((names, more))
        });
        let task = cx.background_spawn(async move { load() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.request_id != request || b.panel != panel {
                    return;
                }
                b.choices.loading = false;
                match result {
                    Ok((names, more)) => {
                        b.choices.append(names, more);
                        if more && b.choices.names.len() < 12 {
                            b.next_choices(cx);
                        }
                    }
                    Err(e) => b.choices.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn refresh_notifications(&mut self, cx: &mut Context<Self>) {
        if self.notifications.saving || self.notifications.loading {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        self.notifications.loading = true;
        self.notifications.error = None;
        cx.notify();
        self.notification_request += 1;
        let request = self.notification_request;
        let task = cx.background_spawn(async move { api.json("/notifications?per_page=50", None) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            {
                let _ = this.update(cx, |b, cx| {
                    if b.notification_request == request {
                        b.notifications.loading = false;
                        match result {
                            Ok(items) => {
                                b.update_unread(&items);
                                b.notifications.error = None
                            }
                            Err(e) => b.notifications.error = Some(e),
                        }
                        cx.notify()
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn load_panel(
        &mut self,
        name: &str,
        path: String,
        body: Option<V>,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        self.panel = name.to_owned();

        self.panel_data = V::Null;
        self.panel_error = None;
        self.request_id += 1;
        self.choices = Choices::default();
        if body.is_none() {
            self.choices.path = path;
            self.choices.next = 1;
            self.next_choices(cx);
            return;
        }
        let id = self.request_id;
        let task = cx.background_spawn(async move { api.json(&path, body) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.request_id != id {
                    return;
                }
                match result {
                    Ok(v) => b.panel_data = v,
                    Err(e) => b.panel_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn info(&self, cx: &mut Context<Self>) -> Div {
        let header = row()
            .flex_none()
            .gap(px(CONTROL_GAP))
            .child(heading("Keyboard shortcuts"))
            .child(div().flex_1())
            .child(
                dismiss()
                    .id("close-info")
                    .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
            );
        let mac = cfg!(target_os = "macos");
        let mut shortcuts = col()
            .id("info-list")
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(GROUP_GAP));
        for (title, items) in [
            (
                "General",
                vec![
                    (if mac { "⌘ K" } else { "Ctrl K" }, "Command palette"),
                    (
                        if mac { "⌘ Shift E" } else { "Ctrl Shift E" },
                        "Explain selected text",
                    ),
                    ("R", "Refresh"),
                    ("?", "Keyboard shortcuts"),
                    ("Esc", "Close dialog or menu"),
                ],
            ),
            (
                "Dashboard",
                vec![
                    ("N", "New issue"),
                    ("↑ ↓", "Select item"),
                    ("Enter", "Toggle details"),
                    ("O", "Open item in a tab"),
                ],
            ),
            (
                "Tabs and reviews",
                vec![
                    (if mac { "⌘ Tab" } else { "Ctrl Tab" }, "Next tab"),
                    (if mac { "⌘ W" } else { "Ctrl W" }, "Close active tab"),
                    (if mac { "⌥ ← →" } else { "Alt ← →" }, "Back or forward"),
                    ("← →", "Previous or next review file"),
                    ("Esc", "Cancel input"),
                ],
            ),
        ] {
            let mut section = col().flex_none().gap(px(2.)).child(
                label(title, self.accent.light, 12.)
                    .font_weight(FontWeight::SEMIBOLD)
                    .mb(px(3.)),
            );
            for (keys, description) in items {
                section = section.child(
                    row()
                        .h(px(27.))
                        .gap(px(4.))
                        .child(label(description, FG, 13.).flex_1())
                        .children(keys.split_whitespace().map(|key| {
                            label(key.to_owned(), FG, 11.)
                                .line_height(px(19.))
                                .text_center()
                                .min_w(px(22.))
                                .px(px(6.))
                                .bg(rgb(BG))
                                .border_1()
                                .border_b_2()
                                .border_color(rgb(CONTROL_LINE))
                                .rounded(px(SMALL_RADIUS))
                        })),
                );
            }
            shortcuts = shortcuts.child(section);
        }
        let mut quota = col()
            .flex_none()
            .pt(px(GROUP_GAP))
            .gap(px(6.))
            .border_t_1()
            .border_color(rgb(LINE));
        if let Some(error) = self.panel_error {
            quota = quota.child(retry_row("quota-retry", error, cx, |b, cx| {
                b.action("help", cx)
            }));
        } else if self.panel_data.is_null() {
            quota = quota.child(loading_lines(2));
        } else if let Some(rate) = self.panel_data.pointer("/data/rateLimit") {
            let remaining = rate["remaining"].as_u64().unwrap_or_default();
            let limit = rate["limit"].as_u64().unwrap_or_default();
            let mut line = row()
                .gap(px(8.))
                .child(label("GitHub API", FG, 13.).font_weight(FontWeight::MEDIUM))
                .child(div().flex_1())
                .child(label(
                    format!("{remaining} of {limit} points left"),
                    MUTED,
                    12.,
                ));
            if let Ok(reset) = text(rate, "resetAt").parse::<jiff::Timestamp>() {
                let local = reset.to_zoned(jiff::tz::TimeZone::system());
                line = line.child(label(
                    format!("· Resets {}", local.strftime("%H:%M")),
                    MUTED,
                    12.,
                ));
            }
            quota = quota.child(line).child(
                div()
                    .h(px(4.))
                    .bg(rgb(CONTROL_LINE))
                    .rounded_full()
                    .child(motion::progress(
                        "api-quota",
                        remaining as f32 / limit.max(1) as f32,
                        self.accent.base,
                    )),
            );
        }
        centered_dialog(
            dialog_card()
                .w(px(460.))
                .max_h_full()
                .child(header)
                .child(shortcuts)
                .child(quota),
            cx,
        )
    }
}

#[test]
fn incremental_choices_keep_order_across_page_changes() {
    let mut list = Choices {
        next: 1,
        ..Default::default()
    };
    list.append(vec!["first".into(), "second".into()], true);
    assert_eq!(list.next, 2);
    list.append(vec!["second".into(), "third".into()], false);
    assert_eq!(list.names, ["first", "second", "third"]);
    assert_eq!(list.next, 0);
}

#[test]
fn only_prefetch_at_the_end_and_never_while_loading_or_after_errors() {
    let mut list = Choices {
        next: 1,
        ..Default::default()
    };
    list.append((0..100).map(|n| n.to_string()).collect(), true);
    assert!(!list.near_end(8));
    assert!(list.near_end(88));
    list.loading = true;
    assert!(!list.near_end(100));
    list.loading = false;
    list.error = Some("Offline");
    assert!(!list.near_end(100));
    list.error = None;
    list.append(vec![], false);
    assert!(!list.near_end(100));
}
