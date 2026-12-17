use super::*;
use gpui::{canvas, fill, point};
use std::{cell::Cell, rc::Rc, time::Instant};

#[derive(Clone, Copy)]
struct Flight {
    page: usize,
    from: f32,
    to: f32,
    start: Instant,
}

impl Flight {
    fn position(self, now: Instant) -> (f32, f32) {
        let t = (now.duration_since(self.start).as_secs_f32() / 0.20).min(1.);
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
                let x = bounds.origin.x - px(4.);
                for (width, extra, alpha) in [(6., 2., 16), (4., 1., 38), (2.5, 0., 245)] {
                    let half = 6. + extra + stretch.abs() * 0.5;
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(x - px(width * 0.5), px(y + stretch * 0.5 - half)),
                                size(px(width), px(2. * half)),
                            ),
                            tinted(accent.light, alpha),
                        )
                        .corner_radii(px(width * 0.5)),
                    );
                }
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
    pub(crate) fn sidebar(&self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let ready = self.api.is_some();
        if self.tabs.current().is_some() {
            self.navigation.0.set(None);
        }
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
        // Windows already shows Pip in its custom title bar.
        #[cfg(not(windows))]
        {
            rail = rail.child(self.mascot(_window, cx).mb(px(6.)));
        }
        let count = nodes(&self.notifications.items).len();
        // Page IDs also index scroll state and keyboard navigation.
        for (index, name, title) in [
            (0, "home", "Home"),
            (4, "chat", "Chat"),
            (5, "notes", "Notes"),
            (2, "actions", "Actions"),
            (docker::PAGE, "docker", "Docker"),
            (3, "notifications", "Notifications"),
            (7, "settings", "Settings"),
            (profile::PAGE, "profile", "Profile"),
        ] {
            if name == "notifications" {
                rail = rail.child(div().flex_1());
                for provider in ["codex", "claude"] {
                    if ready && self.connected(provider) {
                        rail = rail.child(self.usage_circle(provider, cx));
                    }
                }
            }
            let active = if name == "notifications" {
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
            let control = row()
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
                .size(px(32.))
                .flex_none()
                .justify_center()
                .when(ready, |el| el.cursor_pointer())
                .rounded(px(BUTTON_RADIUS))
                .when(active && index != profile::PAGE, |el| {
                    el.bg(rgb(self.accent.dark))
                })
                .when(active && name != "notifications", |el| {
                    el.child(self.navigation.marker(index, self.accent))
                })
                .when(ready && !active && index != profile::PAGE, |el| {
                    el.hover(|s| s.bg(rgb(ACTIVE)))
                })
                .when(name == "profile", |el| {
                    el.child(self.avatar(&self.data.viewer).size(px(21.)))
                })
                .when(name != "profile", |el| {
                    let image = sidebar_icon(name, if active { self.accent.light } else { MUTED })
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
