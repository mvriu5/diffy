use super::*;
impl Board {
    pub(crate) fn sidebar(&self, cx: &mut Context<Self>) -> Div {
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
            (4, "chat", "Chat"),
            (5, "notes", "Notes"),
            (2, "actions", "Actions"),
            (docker::PAGE, "docker", "Docker"),
            (1, "review", "Review"),
            (3, "notifications", "Notifications"),
            (7, "settings", "Settings"),
            (8, "profile", "Profile"),
        ] {
            if name == "notifications" {
                rail = rail.child(div().flex_1());
                for provider in ["codex", "claude"] {
                    if self.connected(provider) {
                        rail = rail.child(self.usage_circle(provider, cx));
                    }
                }
            }
            let active = if name == "notifications" {
                self.notifications.open
            } else {
                self.tabs.current().is_none() && self.tab == index
            };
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
                .when(
                    name == "actions" && self.runs.iter().any(workflows::needs_approval),
                    |el| el.child(workflows::warning().absolute().top(px(-4.)).right(px(-5.))),
                )
                .when(name == "chat" && self.chat.has_running_agent(), |el| {
                    el.child(
                        dot(0x54a7ff)
                            .absolute()
                            .top(px(1.))
                            .right(px(1.))
                            .size(px(6.)),
                    )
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
                });
            if name == "notifications" {
                rail = rail.child(
                    control
                        .on_hover(cx.listener(|b, inside: &bool, _, cx| {
                            b.hover_notifications(true, *inside, cx)
                        }))
                        .on_click(cx.listener(|b, _, _, cx| b.hover_notifications(true, true, cx))),
                );
                continue;
            }
            let control = control
                .side_tip(name, self, cx, || tooltip_label(title, FG))
                .on_click(cx.listener(move |b, _, _, cx| {
                    b.hover_tip(name, false, cx);
                    if index <= docker::PAGE {
                        b.visit_section(index, cx)
                    } else {
                        b.action(name, cx)
                    }
                }));
            rail = rail.child(control);
        }
        rail
    }
}
