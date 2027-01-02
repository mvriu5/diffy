use super::*;
use gpui::{canvas, fill, point};
use std::{cell::Cell, rc::Rc, time::Instant};

fn filled_icon(name: &str, color: u32) -> gpui::Svg {
    let path = match name {
        "home" => {
            "M2 10.1 10.7 2.8a2 2 0 0 1 2.6 0L22 10.1a1.2 1.2 0 0 1-.8 2.1H20v7.3a2 2 0 0 1-2 2h-4V15a1 1 0 0 0-1-1h-2a1 1 0 0 0-1 1v6.5H6a2 2 0 0 1-2-2v-7.3H2.8a1.2 1.2 0 0 1-.8-2.1Z"
        }
        "chat" => {
            "M5 3h14a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3h-8l-5 4v-4H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Z M6 8v2h12V8Z M6 12v2h8v-2Z"
        }
        "notes" => {
            "M5 2h10l5 5v13a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Zm9 2v5h5ZM7 11v2h9v-2Zm0 4v2h7v-2Z"
        }
        "notifications" => {
            "M12 1a2 2 0 0 1 2 2v.35A7 7 0 0 1 19 10v3.2l2.1 3.2A1.35 1.35 0 0 1 20 18.5H4a1.35 1.35 0 0 1-1.1-2.1L5 13.2V10a7 7 0 0 1 5-6.65V3a2 2 0 0 1 2-2ZM9 20a3 3 0 0 0 6 0Z"
        }
        "docker" => {
            "M2 9h4v4H2zm5 0h4v4H7zm5 0h4v4h-4zM7 4h4v4H7zm5 0h4v4h-4zM1 14h16c2 0 2-2 2-4 2 .3 3 1.6 3 3h2c-.7 2-2 3-4 3-2 4-6 6-11 6-4 0-7-3-8-8Z"
        }
        "actions" => "M12 1.5a10.5 10.5 0 1 0 0 21 10.5 10.5 0 1 0 0-21Z M9.5 7v10l8-5Z",
        "settings" => {
            "M9.6 1.5h4.8l.7 2.7 2.2 1.3 2.7-.7 2.4 4.1-2 2v2.2l2 2-2.4 4.1-2.7-.7-2.2 1.3-.7 2.7H9.6l-.7-2.7-2.2-1.3-2.7.7-2.4-4.1 2-2v-2.2l-2-2L4 4.8l2.7.7 2.2-1.3Z M12 8a4 4 0 1 0 0 8 4 4 0 1 0 0-8Z"
        }
        _ => unreachable!("unknown sidebar icon"),
    };
    svg().size(px(18.)).flex_none().text_color(rgb(color)).data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="black" fill-rule="evenodd" d="{path}"/></svg>"#).as_bytes())
}

#[derive(Clone, Copy)]
struct Flight {
    page: usize,
    from: f32,
    to: f32,
    start: Instant,
}

impl Flight {
    fn position(self, now: Instant) -> (f32, f32) {
        let t = (now.duration_since(self.start).as_secs_f32() / 0.18).min(1.);
        let p = 1. - (1. - t).powi(4) * (1. + 4. * t);
        (self.from + (self.to - self.from) * p, t)
    }
}

#[derive(Default)]
pub(super) struct Indicator(Rc<Cell<Option<Flight>>>);

impl Indicator {
    fn marker(&self, page: usize, accent: settings::Accent) -> impl IntoElement + use<> {
        let state = self.0.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let now = Instant::now();
                let to = f32::from(bounds.center().y);
                let mut flight = Flight {
                    page,
                    from: to,
                    to,
                    start: now,
                };
                if !cx.reduce_motion()
                    && let Some(last) = state.get()
                {
                    if last.page != page {
                        flight.from = last.position(now).0;
                    } else if last.to == to {
                        flight = last;
                    }
                }
                state.set(Some(flight));
                let (y, t) = flight.position(now);
                let moving = flight.from != to && t < 1.;
                if moving {
                    window.request_animation_frame();
                }
                // Keep the trailing end between the previous and current positions.
                let limit = 26. * 4. * t * (1. - t);
                let stretch = (flight.from - y).clamp(-limit, limit);
                let x = bounds.origin.x - px(2.);
                let half = 7. + stretch.abs() * 0.5;
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(x - px(1.), px(y + stretch * 0.5 - half)),
                            size(px(2.), px(2. * half)),
                        ),
                        rgb(accent.light),
                    )
                    .corner_radii(px(1.)),
                );
            },
        )
        .absolute()
        .inset_0()
    }
}

#[test]
fn flight_reverses_without_jumping_and_settles() {
    use std::time::Duration;
    let start = Instant::now();
    let flight = Flight {
        page: 4,
        from: 30.,
        to: 68.,
        start,
    };
    let turn = start + Duration::from_millis(95);
    let y = flight.position(turn).0;
    assert!(y > 30. && y < 68.);
    let back = Flight {
        page: 0,
        from: y,
        to: 30.,
        start: turn,
    };
    assert_eq!(back.position(turn).0, y);
    assert_eq!(back.position(turn + Duration::from_millis(300)), (30., 1.));
}

impl Board {
    pub(crate) fn sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let ready = self.api.is_some();
        if self.tabs.current().is_some() {
            self.navigation.0.set(None);
        }
        if !cx.reduce_motion()
            && self
                .pulse
                .lift
                .is_some_and(|(_, at)| at.elapsed().as_millis() < 140)
        {
            window.request_animation_frame()
        }
        let short =
            content_size(window).height < px(if self.connected("grok") { 470. } else { 420. });
        let mut rail = col()
            .absolute()
            .left_0()
            .top_0()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .items_center()
            .py(px(if short { 4. } else { 14. }))
            .gap(px(if short { 1. } else { 6. }))
            .bg(rgb(SURFACE));
        // Windows already shows Pip in its custom title bar.
        #[cfg(not(windows))]
        {
            rail = rail.child(self.mascot(window, cx).mb(px(6.)));
        }
        let count = nodes(&self.notifications.items).len();
        // Page IDs also index scroll state and keyboard navigation.
        for (index, name, title) in [
            (0, "home", "Home"),
            (4, "chat", "Chat"),
            (5, "notes", "Notes"),
            (2, "actions", "Actions"),
            (docker::PAGE, "docker", "Hatch"),
            (3, "notifications", "Notifications"),
            (7, "settings", "Settings"),
            (profile::PAGE, "profile", "Profile"),
        ] {
            if self.local_profile() && matches!(name, "home" | "actions") {
                continue;
            }
            if !short && name == "actions" {
                rail = rail.child(
                    div()
                        .flex_none()
                        .my(px(3.))
                        .w(px(16.))
                        .h(px(1.))
                        .bg(rgb(LINE)),
                );
            }
            if name == "notifications" {
                rail = rail.child(div().flex_1());
                for provider in ["codex", "claude", "grok"] {
                    if ready && self.connected(provider) {
                        rail = rail.child(self.usage_circle(provider, cx));
                    }
                }
                if self.local_profile() {
                    continue;
                }
            }
            let active = if name == "chat" {
                self.showing_chat()
            } else if name == "notifications" {
                self.notifications.open
            } else {
                self.tabs.current().is_none() && self.tab == index
            };
            let lift = if !cx.reduce_motion()
                && let Some((_, at)) = self.pulse.lift.filter(|(id, _)| *id == index)
            {
                1. - (1. - at.elapsed().as_secs_f32() / 0.14).max(0.).powi(3)
            } else {
                0.
            };
            let control = button_base()
                .px_0()
                .when(!ready, |el| el.tab_stop(false).cursor_default())
                .id(("sidebar", index))
                .active(|s| s.top(px(1.)).opacity(0.8))
                .when(index == 4, |el| {
                    el.drag_over(|s, _: &chat::flow::Source, _, _| s.bg(rgb(ACTIVE)).size(px(36.)))
                        .on_drop(cx.listener(|b, source: &chat::flow::Source, _, cx| {
                            b.drop_source(Some(0), source, cx)
                        }))
                })
                .group(name)
                .relative()
                .size(px(if short { 28. } else { 32. }))
                .flex_none()
                .justify_center()
                .when(ready, |el| el.cursor_pointer())
                .rounded(px(BUTTON_RADIUS))
                .when(active && index != profile::PAGE, |el| {
                    el.bg(tinted(self.accent.light, 20))
                })
                .when(active && name != "notifications", |el| {
                    el.child(self.navigation.marker(index, self.accent))
                })
                .when(ready && !active && index != profile::PAGE, |el| {
                    el.hover(|s| s.bg(rgb(ACTIVE)))
                })
                .when(name == "profile", |el| {
                    el.child(self.avatar(&self.data.viewer).size(px(24.)))
                })
                .when(name != "profile", |el| {
                    let image = filled_icon(name, if active { self.accent.light } else { MUTED })
                        .when(ready && !active, |icon| {
                            icon.relative().group_hover(name, move |s| {
                                s.top(px(-1.5 * lift)).text_color(rgb(FG))
                            })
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
                    |el| el.child(workflows::warning().absolute().top(px(-4.)).right(px(-3.))),
                )
                .when(
                    name == "chat"
                        && (self.chat.has_running_agent() || self.chat.has_unread_chats()),
                    |el| {
                        el.child(
                            dot(0x54a7ff)
                                .absolute()
                                .top(px(1.))
                                .right(px(1.))
                                .size(px(6.)),
                        )
                    },
                )
                .when(name == "notifications" && count > 0, |el| {
                    el.child(motion::badge(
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
                        .right(px(-3.))
                        .text_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .min_w(px(18.))
                        .line_height(px(15.))
                        .px(px(3.))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(BG))
                        .bg(rgb(0x4493f8)),
                        count,
                    ))
                });
            if !ready {
                rail = rail.child(control);
                continue;
            }
            if name == "notifications" {
                rail = rail.child(
                    control
                        .on_hover(cx.listener(|b, inside: &bool, _, cx| {
                            if *inside {
                                b.pulse.lift = Some((3, Instant::now()))
                            }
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
