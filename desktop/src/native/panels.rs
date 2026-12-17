use super::*;

impl Board {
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
