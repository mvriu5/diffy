use super::*;
use gpui::{Animation, AnimationExt};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Scene {
    pub file_drag: Option<attachments::FileDrag>,
    pub folded_activity: Option<(usize, usize)>,
    button: std::cell::Cell<Option<ButtonMotion>>,
    pub sent: Option<Instant>,
    pub attached: Option<Instant>,
    pub typed: Option<Instant>,
    pub delta: Option<(Instant, usize)>,
    pub stopped: Option<Instant>,
    pub anchors: std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<usize, f32>>>,
    pub scroll: std::cell::Cell<Option<(f32, f32, Instant)>>,
    pub track: std::rc::Rc<std::cell::RefCell<timeline::Track>>,
}
impl Scene {
    pub fn begin(&mut self) {
        self.folded_activity = None;
        self.delta = None;
        self.sent = Some(Instant::now());
        self.stopped = None;
    }
    pub fn update(&mut self, old: &str, new: &str) {
        let added = new.strip_prefix(old).unwrap_or(new);
        let continued = old.ends_with(|c: char| !c.is_whitespace())
            && added.starts_with(|c: char| !c.is_whitespace());
        let n = added
            .split_whitespace()
            .count()
            .saturating_sub(usize::from(continued));
        if n > 0 {
            self.delta = Some((Instant::now(), n.min(16)))
        }
    }
}
#[derive(Clone, Copy)]
struct ButtonMotion {
    changed: Instant,
    from: f32,
    target: f32,
}
impl Scene {
    fn button_phase(&self, working: bool, reduced: bool, now: Instant) -> (f32, bool) {
        let target = if working { 1. } else { 0. };
        let mut motion = self.button.get().unwrap_or(ButtonMotion {
            changed: now,
            from: target,
            target,
        });
        let distance = now.duration_since(motion.changed).as_secs_f32() / 0.24;
        let mut phase = motion.from + (motion.target - motion.from).clamp(-distance, distance);
        if reduced {
            phase = target;
        }
        // Reverse from the displayed frame when typing and sending in quick succession.
        if motion.target != target || reduced {
            motion = ButtonMotion {
                changed: now,
                from: phase,
                target,
            }
        }
        self.button.set(Some(motion));
        (phase * phase * (3. - 2. * phase), phase != target)
    }
}
fn map_excerpt(text: &str) -> String {
    let snippet = text.chars().take(640).collect::<String>();
    snippet
        .split("~~~diffy")
        .next()
        .unwrap_or_default()
        .split("```diffy")
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .map(|word| word.trim_matches(['*', '`', '#']))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
impl Thread {
    fn map_preview(&self, index: usize) -> Div {
        let prompt = self.turns[..=index].iter().rfind(|turn| turn.user);
        let answer = self.turns[index..].iter().find(|turn| !turn.user);
        let body = answer.map_or(self.partial.text.as_str(), |turn| turn.text.as_str());
        let mut card = tooltip_panel()
            .w(px(322.))
            .rounded(px(13.))
            .p(px(11.))
            .gap(px(5.));
        if let Some(turn) = prompt {
            card = card.child(
                label(map_excerpt(&turn.text), FG, 13.)
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(18.))
                    .whitespace_normal()
                    .line_clamp(2),
            );
        }
        let mut detail = map_excerpt(body);
        if detail.is_empty() {
            if let Some(turn) = answer {
                detail = turn
                    .document()
                    .preview_title()
                    .unwrap_or(self.marker(index).0)
                    .to_owned();
            } else {
                detail = self
                    .agent_activity()
                    .map(interface::activity_label)
                    .unwrap_or(self.agent_status().1)
                    .to_owned();
            }
        }
        card.child(
            label(detail, MUTED, 13.)
                .line_height(px(19.))
                .whitespace_normal()
                .line_clamp(4),
        )
    }
    pub(super) fn show_run_control(&self) -> bool {
        self.cancel.is_some()
    }
    pub(crate) fn typed(&mut self) {
        self.tools.recall = None;
        self.studio.typed = Some(Instant::now())
    }
}
pub(super) fn thinking_wave(color: u32) -> Div {
    row()
        .h(px(16.))
        .gap(px(2.))
        .flex_none()
        .children((0..5usize).map(|i| {
            div()
                .rounded_full()
                .w(px(2.))
                .bg(rgb(color))
                .with_animation(("thinking", i), pulse(1350), move |el, t| {
                    let crest = ((t - i as f32 * 0.1) * std::f32::consts::TAU)
                        .cos()
                        .max(0.)
                        .powi(2);
                    el.h(px(3. + crest * 9.)).opacity(0.42 + crest * 0.58)
                })
        }))
}

fn pulse(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms))
        .repeat_synced()
        .with_max_fps(30.)
}
impl Board {
    pub(super) fn permission_menu(&self, cx: &mut Context<Self>) -> Div {
        let global = self.preferences.agent_full_access;
        let allowed = self.conversation().full_access || global;
        col().child(
            select_option("full", false)
                .child(icon("shield", if allowed { GOLD } else { MUTED }))
                .child(
                    label(
                        if global {
                            "Full access · Settings"
                        } else {
                            "Full access"
                        },
                        FG,
                        13.,
                    )
                    .flex_1(),
                )
                .child(label(
                    if allowed { "On" } else { "Off" },
                    if allowed { GOLD } else { MUTED },
                    12.,
                ))
                .map(|el| {
                    self.picker_choice(el, None, cx, move |b, cx| {
                        b.chat_mut().menu = "";
                        if global {
                            b.action("settings", cx)
                        } else if b.conversation().full_access {
                            b.chat_mut().full_access = false;
                            b.save_chat()
                        } else {
                            b.chat.target_id = b.conversation().id;
                            b.panel = "full-access".into()
                        }
                        cx.notify()
                    })
                }),
        )
    }
    pub(super) fn send_control(
        &self,
        t: &Thread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        use gpui::{linear_color_stop, linear_gradient};
        let working = t.show_run_control();
        let paused = t.paused();
        let reduced = cx.reduce_motion();
        let (p, moving) = t.studio.button_phase(working, reduced, Instant::now());
        if moving {
            window.request_animation_frame()
        }
        let tip = if !working {
            "Send (Ctrl + Enter)"
        } else if t.stopping() {
            "Stopping…"
        } else if paused {
            "Stop agent · Shift-click to resume"
        } else if t.followups.is_some() {
            "Stop agent · Shift-click to pause"
        } else {
            "Stop agent"
        };
        let mut button = primary(
            self.accent,
            button_base()
                .size(px(32.))
                .rounded_full()
                .px_0()
                .overflow_hidden(),
        )
        .id("chat-send")
        .tactile("chat-send", self, cx);
        if p > 0. {
            let mut silver = row()
                .absolute()
                .inset_0()
                .rounded_full()
                .justify_center()
                .opacity(p)
                .bg(linear_gradient(
                    150.,
                    linear_color_stop(gpui::rgb(0xf7f8fa), 0.),
                    linear_color_stop(gpui::rgb(0xa6acb6), 1.),
                ));
            if !paused && !reduced {
                // The GPUI overflow mask is rectangular. Paint both sides of the
                // moving highlight on the same stationary, circular surface.
                silver = silver.child(div().absolute().inset_0().with_animation(
                    "silver-sweep",
                    pulse(1850),
                    |el, t| {
                        let u = (t / 0.8).min(1.);
                        if u <= 0. || u >= 1. {
                            return el;
                        }
                        let alpha = (200. * (u * std::f32::consts::PI).sin()) as u32;
                        el.child(
                            gpui::canvas(
                                |_, _, _| (),
                                move |bounds, _, window, _| {
                                    let w = bounds.size.width;
                                    let h = bounds.size.height;
                                    let clear = gpui::rgba(0xffffff00);
                                    let peak = gpui::rgba(0xffffff00 | alpha);
                                    for (left, right, a, b) in [
                                        ((u - 0.42).max(0.), u, clear, peak),
                                        (u, (u + 0.42).min(1.), peak, clear),
                                    ] {
                                        let mask = Bounds::new(
                                            bounds.origin + gpui::point(w * left, px(0.)),
                                            size(w * (right - left), h),
                                        );
                                        let light = linear_gradient(
                                            90.,
                                            linear_color_stop(a, left),
                                            linear_color_stop(b, right),
                                        );
                                        window.with_content_mask(
                                            Some(gpui::ContentMask { bounds: mask }),
                                            |window| {
                                                window.paint_quad(
                                                    gpui::fill(bounds, light)
                                                        .corner_radii(w.min(h) * 0.5),
                                                );
                                            },
                                        );
                                    }
                                },
                            )
                            .size_full(),
                        )
                    },
                ));
            }
            let mark = row()
                .justify_center()
                .relative()
                .top(px(-9. * (1. - p)))
                .opacity(p);
            silver = silver.child(
                mark.child(
                    div()
                        .size(px(6. + 5. * p))
                        .rounded(px(2.))
                        .bg(gpui::rgb(0x08090a)),
                ),
            );
            button = button.child(silver)
        }
        if p < 1. {
            let rise = 14. * p - 4. * (p * std::f32::consts::PI).sin();
            button = button.child(
                row()
                    .relative()
                    .top(px(rise))
                    .opacity(1. - p)
                    .child(icon("send", self.accent.foreground())),
            );
        }
        button
            .side_tip("chat-send", self, cx, move || tooltip_label(tip, FG))
            .on_click(cx.listener(|b, event: &gpui::ClickEvent, _, cx| {
                if !b.conversation().show_run_control() {
                    b.send_chat(cx);
                    return;
                }
                if !event.modifiers().shift || b.conversation().followups.is_none() {
                    if let Some(cancel) = &b.conversation().cancel {
                        cancel.store(true, Ordering::Relaxed);
                        b.chat_mut().studio.stopped = Some(Instant::now());
                    }
                } else {
                    b.chat_mut().toggle_pause();
                    b.save_chat();
                }
                b.hover_tip("chat-send", false, cx);
                cx.notify()
            }))
    }
    pub(super) fn composer_signal(&self, t: &Thread, cx: &mut Context<Self>) -> Option<Div> {
        let accent = self.accent.light;
        let reduced = cx.reduce_motion();
        let finished = !t.busy
            && t.outcome == Some(true)
            && t.finished.is_some_and(|at| at.elapsed().as_millis() < 720);
        let wait = t.waiting();
        if !wait && !t.busy && !finished {
            return None;
        }
        let frame = div().absolute().inset_0().rounded(px(17.)).border_1();
        if reduced {
            return Some(frame.border_color(tinted(accent, 105)));
        }
        if wait || finished {
            let rate = if wait { 1800 } else { 720 };
            let anim = if wait {
                pulse(rate)
            } else {
                Animation::new(Duration::from_millis(rate))
            };
            return Some(div().absolute().inset_0().child(frame.with_animation(
                ("signal", wait as usize),
                anim,
                move |el, p| {
                    let alpha = (p * std::f32::consts::PI).sin();
                    el.border_color(tinted(accent, (40. + 135. * alpha) as u8))
                },
            )));
        }
        if t.paused() {
            return Some(frame.border_color(tinted(accent, 50)));
        }
        Some(div().absolute().inset_0().child(frame.with_animation(
            "composer-breathe",
            pulse(2900),
            move |el, t| {
                let glow = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
                el.border_color(tinted(accent, (32. + 56. * glow) as u8))
                    .bg(tinted(accent, (14. + 20. * glow) as u8))
            },
        )))
    }
    pub(super) fn activity_track(
        &self,
        t: &Thread,
        steps: &[usize],
        last: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut track = col().pl(px(30.)).gap(px(1.));
        let color = self.accent.light;
        let paused = t.paused();
        let animate = !paused && !cx.reduce_motion();
        for &i in steps.iter().rev().take(5).rev() {
            let running = i == last;
            let failed = t.partial.failed.contains(&i);
            let name = &t.partial.steps[i].1;
            let detail = t
                .partial
                .details
                .get(&i)
                .and_then(|v| v.lines().next())
                .unwrap_or_default();
            let step = if name == ai::chat_cli::COMMAND && ai::chat_cli::tests_command(detail) {
                "Running tests"
            } else {
                interface::activity_label(name)
            };
            let mut mark = row().relative().justify_center().size(px(16.)).flex_none();
            if running {
                mark = mark.child(dot(if paused { MUTED } else { color })).when(
                    !paused && !cx.reduce_motion(),
                    |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded_full()
                                .bg(tinted(color, 90))
                                .with_animation("active-pulse", pulse(1200), |el, t| {
                                    el.opacity(1. - t)
                                }),
                        )
                    },
                );
            } else if failed {
                mark = mark.child(icon("close", RED))
            } else if animate {
                mark = mark.child(motion::tick(GREEN))
            } else {
                mark = mark.child(icon("check", GREEN))
            }
            if i != *steps.last().unwrap() {
                let link = div()
                    .absolute()
                    .top(px(17.))
                    .w(px(1.))
                    .bg(tinted(color, 75));
                mark = if animate {
                    mark.child(link.with_animation(
                        "link",
                        Animation::new(Duration::from_millis(190)),
                        |el, t| el.h(px(9. * t)),
                    ))
                } else {
                    mark.child(link.h(px(9.)))
                };
            }
            let line = row()
                .rounded(px(5.))
                .when(running && !paused, |el| el.bg(tinted(color, 16)))
                .gap(px(8.))
                .h(px(26.))
                .child(mark)
                .child(label(step.to_owned(), if running { FG } else { MUTED }, 13.).truncate())
                .when(!detail.is_empty(), |el| {
                    el.child(
                        label(detail.to_owned(), DIM, 12.)
                            .font_family("Geist Mono")
                            .min_w_0()
                            .truncate(),
                    )
                });
            let wrapper = div().id(("step", i));
            track = track.child(if animate {
                wrapper.child(motion::chip("tool-enter", i, line))
            } else {
                wrapper.child(line)
            });
        }
        let [passed, failed] = t.partial.tests;
        if passed + failed > 0 {
            track = track.child(
                row()
                    .gap(px(6.))
                    .child(label("Test commands", MUTED, 12.))
                    .child(label(format!("{passed} passed"), GREEN, 12.))
                    .when(failed > 0, |el| {
                        el.child(label(format!("{failed} failed"), RED, 12.))
                    }),
            )
        }
        if let Some((i, log)) = &t.partial.terminal
            && steps.contains(i)
            && !log.is_empty()
        {
            let lines = crate::insights::filtered(log)
                .lines()
                .rev()
                .take(3)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            track = track.child(
                div()
                    .rounded(px(7.))
                    .bg(rgb(SURFACE))
                    .px(px(10.))
                    .py(px(6.))
                    .child(
                        label(lines, MUTED, 12.)
                            .font_family("Geist Mono")
                            .line_height(px(17.))
                            .max_h(px(51.))
                            .overflow_hidden(),
                    ),
            )
        }
        track
    }
}
impl Board {
    fn fork_at(&mut self, id: u64, i: usize, cx: &mut Context<Self>) {
        let Some(t) = self.chat.get(id) else { return };
        if i >= t.turns.len() {
            return;
        }
        let thread = self.chat.fork_snapshot(id, i + 1);
        self.start_thread(thread);
        self.save_chat();
        self.autofocus = Some(Field::Prompt);
        cx.notify()
    }
    pub(super) fn turn_tools(&self, t: &Thread, i: usize, cx: &mut Context<Self>) -> Div {
        let id = t.id;
        let key = format!("copy-message-{id}-{i}");
        let mut tools = row()
            .gap(px(2.))
            .flex_none()
            .invisible()
            .group_hover(format!("turn-{id}-{i}"), |s| s.visible())
            .child(
                self.copy_button(
                    key.clone(),
                    t.turns[i].text.clone(),
                    gpui::SharedString::from(key.clone()),
                    cx,
                )
                .side_tip(key, self, cx, || tooltip_label("Copy message", FG)),
            );
        for (glyph, tip) in [
            ("branch", "Branch from here"),
            ("reply", "Reply to message"),
        ] {
            let key = format!("{glyph}-{id}-{i}");
            tools = tools.child(
                ghost()
                    .size(px(26.))
                    .px_0()
                    .justify_center()
                    .id(gpui::SharedString::from(key.clone()))
                    .child(icon(glyph, DIM))
                    .side_tip(key, self, cx, move || tooltip_label(tip, FG))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if b.conversation().id != id {
                            return;
                        }
                        if glyph == "branch" {
                            b.fork_at(id, i, cx);
                        } else {
                            b.chat_mut().reply_to = Some(i);
                            b.text_sel = None;
                            b.autofocus = Some(Field::Prompt);
                            b.save_chat();
                            cx.notify();
                        }
                    })),
            );
        }
        tools
    }
    pub(super) fn selection_prompt(&self, t: &Thread, cx: &mut Context<Self>) -> Option<Div> {
        let s = self
            .text_sel
            .as_ref()
            .filter(|s| !s.dragging && s.key.starts_with(&format!("chat-{}-", t.id)))?;
        let selected = s.text();
        if selected.trim().is_empty() {
            return None;
        }
        let excerpt = selected.clone();
        Some(
            row()
                .child(
                    ghost()
                        .id("attach-selection")
                        .child(label("+ @selection", self.accent.light, 12.))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |b, _, _, cx| {
                                b.drop_source(
                                    None,
                                    &flow::Source::Logs(
                                        "@selection".into(),
                                        Arc::new(excerpt.clone()),
                                    ),
                                    cx,
                                );
                                b.text_sel = None;
                                cx.stop_propagation()
                            }),
                        ),
                )
                .child(
                    ghost()
                        .id("ask-selection")
                        .gap(px(6.))
                        .child(icon("chat", self.accent.light))
                        .child(label("Reply to selection", FG, 12.))
                        .child(
                            label(
                                selected
                                    .lines()
                                    .next()
                                    .unwrap_or("")
                                    .chars()
                                    .take(45)
                                    .collect::<String>(),
                                MUTED,
                                12.,
                            )
                            .truncate(),
                        )
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |b, _, _, cx| {
                                let t = b.chat_mut();
                                if !t.prompt.is_empty() {
                                    t.prompt.push_str("\n\n")
                                }
                                for line in selected.lines() {
                                    t.prompt.push_str("> ");
                                    t.prompt.push_str(line);
                                    t.prompt.push('\n')
                                }
                                t.prompt.push('\n');
                                b.text_sel = None;
                                b.autofocus = Some(Field::Prompt);
                                cx.stop_propagation();
                                cx.notify()
                            }),
                        ),
                ),
        )
    }
    pub(crate) fn pip_focus(&self) -> Option<(f32, f32, f32)> {
        if self.tabs.chat_id().is_none() && (self.tab != 4 || self.tabs.current().is_some()) {
            return None;
        }
        let t = self.conversation();
        let scene = &t.studio;
        if let Some(at) = scene.stopped.filter(|a| a.elapsed().as_millis() < 480) {
            let f = at.elapsed().as_secs_f32() / 0.48;
            return Some(((f * 12.).sin() * 3. * (1. - f), -1., 1.));
        }
        if scene
            .attached
            .is_some_and(|at| at.elapsed().as_millis() < 760)
        {
            return Some((0., -1.6, 1.4));
        }
        if scene
            .typed
            .is_some_and(|at| at.elapsed().as_millis() < 1150)
        {
            return Some((0., 1.5, 1.6));
        }
        if t.busy && t.partial.text.len() > 160 && !t.partial.active {
            return Some((0., (t.partial.text.len() % 80) as f32 / 30. - 1., 0.6));
        }
        None
    }
    pub(crate) fn follow_stream(&self, scroll: &gpui::ScrollHandle, window: &mut Window, cx: &App) {
        let t = self.conversation();
        let max = f32::from(scroll.max_offset().y);
        let pos = -f32::from(scroll.offset().y);
        let now = Instant::now();
        let state = &t.studio.scroll;
        if let Some((old, target, at)) = state.get()
            && (pos - old).abs() < 1.1
            && max >= target
            && max - pos > 0.6
            && (t.busy || t.finished.is_some_and(|at| at.elapsed().as_secs() < 2))
        {
            let next = if cx.reduce_motion() || max - pos < 2. {
                max
            } else {
                max - (max - pos)
                    * (-now.duration_since(at).as_secs_f32().clamp(0.008, 0.045) * 18.).exp()
            };
            scroll.set_offset(gpui::point(px(0.), px(-next)));
            state.set(Some((next, max, now)));
            window.request_animation_frame()
        } else if max - pos <= 1. {
            state.set(Some((pos, max, now)))
        } else {
            state.set(None)
        }
    }
}
pub(super) fn cursor(color: u32, reduced: bool) -> Div {
    let light = div().rounded_full().w(px(10.)).h(px(4.)).bg(rgb(color));
    if reduced {
        return light;
    }
    row()
        .h(px(5.))
        .child(light.with_animation("stream-cursor", pulse(1000), |el, p| {
            el.opacity(0.65 + 0.35 * (p * std::f32::consts::TAU).cos())
        }))
}
impl Board {
    pub(super) fn mark_prompt(&self, t: &Thread, i: usize) -> Option<impl IntoElement + use<>> {
        let scroll = self.tabs.current()?.scroll.clone();
        let points = t.studio.anchors.clone();
        Some(
            gpui::canvas(
                move |bounds, _, _| {
                    let y = f32::from(bounds.top() - scroll.bounds().top() - scroll.offset().y);
                    points.borrow_mut().insert(i, y);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }
    pub(crate) fn chat_map(
        &self,
        scroll: &gpui::ScrollHandle,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let t = self.conversation();
        let max = f32::from(scroll.max_offset().y);
        if max < 600. || t.turns.len() < 7 {
            return None;
        }
        let anchors = t.studio.anchors.borrow();
        let mut map = col()
            .absolute()
            .right(px(10.))
            .top(gpui::relative(0.24))
            .items_end();
        let y = -f32::from(scroll.offset().y);
        let active = anchors
            .iter()
            .rfind(|(_, v)| **v <= y + 45.)
            .map(|(&i, _)| i);
        // Prefer important turns in each section instead of sampling every nth prompt.
        let keys: Vec<_> = anchors
            .keys()
            .copied()
            .filter(|i| *i < t.turns.len())
            .collect();
        let prefix = format!("chat-map-{}-", t.id);
        let hovered = self
            .active_tip
            .as_ref()
            .and_then(|(key, _)| key.strip_prefix(&prefix)?.parse::<usize>().ok());
        for (slot, part) in keys.chunks(keys.len().div_ceil(24).max(1)).enumerate() {
            let Some(&i) = part.iter().max_by_key(|&&i| match t.marker(i).0 {
                "Error" | "Decision" => 4,
                _ if active == Some(i) => 3,
                "Prompt" => 2,
                _ => 1,
            }) else {
                continue;
            };
            let (_, color) = t.marker(i);
            let track = t.studio.track.clone();
            let current = active == Some(i);
            let base = if current { 14. } else { 7. };
            let width = match hovered.map(|n| n.abs_diff(slot)) {
                Some(0) => 27.,
                Some(1) => 20.,
                Some(2) => 15.,
                Some(3) => 11_f32.max(base),
                _ => base,
            };
            let bar = div().h(px(2.)).rounded_full().bg(rgb(if current {
                self.accent.light
            } else {
                color
            }));
            let bar = if width > base && !cx.reduce_motion() {
                bar.with_animation(
                    ("map-expand", width as usize),
                    Animation::new(Duration::from_millis(115)),
                    move |el, p| el.w(px(width - (width - base) * (1. - p).powi(3))),
                )
                .into_any_element()
            } else {
                bar.w(px(width)).into_any_element()
            };
            map = map.child(
                row()
                    .id(("jump-turn", i))
                    .w(px(32.))
                    .h(px(10.))
                    .justify_end()
                    .cursor_pointer()
                    .child(bar)
                    .side_tip(format!("{prefix}{slot}"), self, cx, || t.map_preview(i))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.conversation().studio.scroll.set(None);
                        track.borrow_mut().go(timeline::Goal::Turn(i));
                        cx.notify()
                    })),
            );
        }
        Some(map)
    }
}
#[test]
fn pausing_with_a_draft_keeps_text_and_run() {
    let mut t = Thread {
        busy: true,
        prompt: "follow-up".into(),
        cancel: Some(Default::default()),
        followups: Some(LiveInput {
            provider: "codex".into(),
            model: "model".into(),
            effort: String::new(),
            inbox: Default::default(),
        }),
        ..Default::default()
    };
    assert!(t.show_run_control());
    t.toggle_pause();
    assert!(t.paused() && t.busy);
    assert_eq!(t.prompt, "follow-up");
    t.toggle_pause();
    assert!(!t.paused() && t.busy);
    assert_eq!(t.prompt, "follow-up");
    t.send_followup(t.prompt.clone(), String::new());
    assert!(t.prompt.is_empty() && t.busy && t.show_run_control());
    assert_eq!(t.queued.len(), 1);
}
#[test]
fn button_reverses_without_jumping() {
    let s = Scene::default();
    let at = Instant::now();
    assert_eq!(s.button_phase(true, false, at), (1., false));
    assert_eq!(s.button_phase(false, false, at), (1., true));
    let mid = at + Duration::from_millis(120);
    let p = s.button_phase(false, false, mid);
    assert!((p.0 - 0.5).abs() < 0.001);
    assert_eq!(s.button_phase(true, false, mid), p);
    assert_eq!(
        s.button_phase(true, false, mid + Duration::from_millis(250)),
        (1., false)
    );
    assert_eq!(
        s.button_phase(false, true, mid + Duration::from_millis(260)),
        (0., false)
    );
}
#[test]
fn stream_fades_whole_words_once() {
    let mut scene = Scene::default();
    scene.update("", "Caf");
    let before = scene.delta;
    scene.update("Caf", "Café");
    assert_eq!(scene.delta, before);
    scene.update("Café", "Café mit Milch");
    assert_eq!(scene.delta.unwrap().1, 2)
}

#[test]
fn map_snippet_keeps_prose_and_omits_card_json() {
    assert_eq!(
        map_excerpt("## Titel\n\n**Hallo** Welt!\n~~~diffy\n{}\n~~~"),
        "Titel Hallo Welt!"
    );
}
