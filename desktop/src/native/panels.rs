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
        let name = self.panel.as_str();
        let mut panel = dialog_card().max_h_full().w(px(420.)).child(
            row()
                .gap(px(10.))
                .child(heading("Help"))
                .child(div().flex_1())
                .child(
                    dismiss()
                        .id("close-info")
                        .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                ),
        );
        let data = &self.panel_data;
        let mut content = col()
            .id("info-list")
            .max_h(px(420.))
            .overflow_y_scroll()
            .gap(px(CONTROL_GAP));
        if name == "help" {
            content = content.gap(px(16.)).max_h(px(540.));
            for (title, items) in [
                ("LISTE", vec![("N", "New issue"), ("R", "Refresh")]),
                (
                    "REVIEW",
                    vec![("← →", "Switch file"), ("Esc", "Cancel input")],
                ),
                (
                    "ALLGEMEIN",
                    vec![("?", "This overview"), ("Esc", "Close dialog or menu")],
                ),
            ] {
                let mut section = col().flex_none().child(
                    label(title, DIM, 11.)
                        .font_weight(FontWeight::MEDIUM)
                        .mb(px(6.)),
                );
                for (idx, (keys, description)) in items.into_iter().enumerate() {
                    section = section.child(
                        row()
                            .h(px(36.))
                            .gap(px(4.))
                            .when(idx > 0, |el| el.border_t_1().border_color(rgb(LINE)))
                            .child(label(description, FG, 13.).flex_1())
                            .children(keys.split_whitespace().map(|k| {
                                label(k.to_owned(), MUTED, 11.)
                                    .line_height(px(20.))
                                    .text_center()
                                    .min_w(px(22.))
                                    .px(px(6.))
                                    .bg(rgb(SURFACE))
                                    .border_1()
                                    .border_b_2()
                                    .border_color(rgb(CONTROL_LINE))
                                    .rounded(px(SMALL_RADIUS))
                            })),
                    );
                }
                content = content.child(section)
            }
            let mut section = col()
                .flex_none()
                .child(label("GITHUB-API", DIM, 11.).mb(px(6.)));
            if let Some(rate) = data.pointer("/data/rateLimit") {
                let format_points = |n: &V| {
                    let v = n.as_u64().unwrap_or_default();
                    if v >= 1000 {
                        format!("{}.{:03}", v / 1000, v % 1000)
                    } else {
                        v.to_string()
                    }
                };
                section = section.child(label(
                    format!(
                        "{} of {} API points left.",
                        format_points(&rate["remaining"]),
                        format_points(&rate["limit"])
                    ),
                    MUTED,
                    13.,
                ));
                if let Some(clock) = text(rate, "resetAt").get(11..16) {
                    section = section.child(label(format!("Resets at {clock} (UTC)."), MUTED, 13.));
                }
            }
            content = content.child(section);
        }
        if let Some(err) = self.panel_error {
            content = content.child(label(err, RED, 13.))
        } else if data.is_null() {
            content = content.child(label("Loading …", MUTED, 13.))
        }
        panel = panel.child(content);
        let popup_panel = panel
            .id("info-panel")
            .on_mouse_down_out(cx.listener(|b, _, _, cx| b.action("close", cx)));
        div()
            .absolute()
            .inset_0()
            .py(px(24.))
            .flex()
            .occlude()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000080))
            .child(motion::dialog(popup_panel, false))
    }
}
