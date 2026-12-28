use super::*;
use gpui::{Animation, AnimationExt};
use std::time::{Duration, Instant};

pub(crate) struct Slide {
    from: f32,
    to: f32,
    start: Instant,
}
impl Slide {
    pub(crate) fn at(value: f32, now: Instant) -> Self {
        Self {
            from: value,
            to: value,
            start: now,
        }
    }
    pub(crate) fn progress(
        &mut self,
        dest: f32,
        now: Instant,
        ms: u64,
        window: &mut Window,
        cx: &App,
    ) -> f32 {
        if cx.reduce_motion() {
            *self = Self::at(dest, now);
            return dest;
        }
        let t = (now.duration_since(self.start).as_secs_f32() * 1000. / ms as f32).min(1.);
        let value = self.to + (self.from - self.to) * (1. - t).powi(3);
        if self.to != dest {
            *self = Self {
                from: value,
                to: dest,
                start: now,
            };
        }
        if value != dest {
            window.request_animation_frame()
        }
        value
    }
}

thread_local! { static SETTLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Builds content that was already shown once, without its entrance animations.
pub(crate) fn settled<T>(value: bool, build: impl FnOnce() -> T) -> T {
    let before = SETTLED.replace(value);
    let view = build();
    SETTLED.set(before);
    view
}
/// Animation progress, or the end of it for settled content.
pub(crate) fn entrance() -> impl Fn(f32) -> f32 + 'static {
    let settled = SETTLED.get();
    move |t| if settled { 1. } else { t }
}

pub(crate) const HOVER_MS: u64 = 120;
pub(crate) const COLOR_MS: u64 = 120;
pub(crate) const FOLD_MS: u64 = 180;
pub(crate) const DIALOG_MS: u64 = 180;
const POPUP_MS: u64 = 150;
const TAB_MS: u64 = 150;
fn ease(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms)).with_easing(|t| 1. - (1. - t).powi(4))
}
#[derive(IntoElement)]
struct Chevron {
    angle: f32,
    color: u32,
}

pub(crate) fn chevron(open: bool, color: u32) -> impl IntoElement {
    Chevron {
        angle: if open { 90. } else { 0. },
        color,
    }
}

pub(crate) fn dropdown(open: bool) -> impl IntoElement {
    Chevron {
        angle: if open { 270. } else { 90. },
        color: MUTED,
    }
}

impl RenderOnce for Chevron {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::{cell::Cell, time::Instant};
        // Start at the actual position on mount, including initially expanded folders.
        let now = Instant::now();
        let state = window.use_state(cx, |_, _| Cell::new((self.angle, self.angle, now)));
        let state = state.read(cx);
        let (from, to, started) = state.get();
        let t = (now.duration_since(started).as_secs_f32() * 1000. / FOLD_MS as f32).min(1.);
        let angle = if !window.is_window_active() || cx.reduce_motion() {
            self.angle
        } else {
            to + (from - to) * (1. - t).powi(3)
        };
        if self.angle != to {
            state.set((angle, self.angle, now));
        }
        if angle != self.angle {
            window.request_animation_frame();
        }
        icon("right", self.color).with_transformation(gpui::Transformation::rotate(gpui::radians(
            angle.to_radians(),
        )))
    }
}

pub(crate) fn blend(from: u32, to: u32, p: f32) -> gpui::Rgba {
    if p == 0. {
        return rgb(from);
    }
    if p == 1. {
        return rgb(to);
    }
    let from = rgb(from);
    let to = rgb(to);
    gpui::Rgba {
        r: from.r + p * (to.r - from.r),
        g: from.g + p * (to.g - from.g),
        b: from.b + p * (to.b - from.b),
        a: 1.,
    }
}
// In the light theme the thumb carries the accent on a tinted track.
fn switch_colors(accent: settings::Accent, progress: f32) -> (gpui::Rgba, gpui::Rgba) {
    if is_white() {
        (
            blend(LINE, accent.dark, progress),
            blend(DIM, accent.light, progress),
        )
    } else {
        (
            blend(CONTROL_LINE, accent.base, progress),
            blend(0xffffff, accent.foreground(), progress),
        )
    }
}
pub(crate) fn toggle(
    on: bool,
    changed: Option<std::time::Instant>,
    accent: settings::Accent,
) -> impl IntoElement {
    let animate = changed.is_some_and(|at| at.elapsed() < Duration::from_millis(FOLD_MS));
    div()
        .w(px(28.))
        .h(px(16.))
        .rounded(px(4.))
        .flex_none()
        .p(px(2.))
        .with_animation(("switch", on as usize), ease(FOLD_MS), move |el, t| {
            let t = if animate { t } else { 1. };
            let p = if on { t } else { 1. - t };
            let (track, thumb) = switch_colors(accent, p);
            el.bg(track).child(
                div()
                    .size(px(12.))
                    .rounded(px(2.))
                    .ml(px(12. * p))
                    .bg(thumb),
            )
        })
}

pub(crate) fn tab_light(id: usize, width: f32, color: u32) -> impl IntoElement {
    div()
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .relative()
                .h(px(2.))
                .rounded_full()
                .bg(rgb(color))
                .child(
                    div()
                        .absolute()
                        .inset(px(-3.))
                        .rounded_full()
                        .bg(tinted(color, 24)),
                )
                .with_animation(("tab-light", id), ease(260), move |el, t| {
                    el.w(px(width * t)).opacity(t)
                }),
        )
}

// Only the first few groups participate. Long lists and scroll offsets stay stable.
pub(crate) fn section(view: Div, index: usize) -> gpui::AnyElement {
    if index >= 5 {
        return view.into_any_element();
    }
    let delay = index as u64 * 32;
    let duration = 240 + delay;
    view.with_animation(
        ("section", index),
        Animation::new(Duration::from_millis(duration)),
        move |el, t| {
            let p = ((t * duration as f32 - delay as f32) / 240.).clamp(0., 1.);
            let rest = (1. - p).powi(3);
            el.relative().top(px(8. * rest)).opacity(1. - 0.8 * rest)
        },
    )
    .into_any_element()
}

pub(crate) fn running_bar(running: usize, total: usize) -> Div {
    let share = running as f32 / total.max(1) as f32;
    div().h(px(3.)).rounded_full().bg(rgb(CONTROL_LINE)).child(
        div().h_full().rounded_full().bg(rgb(GREEN)).with_animation(
            "running-share",
            ease(460),
            move |el, t| el.w(gpui::relative(share * t)),
        ),
    )
}

// A single ripple when the last outstanding item disappears.
pub(crate) fn completed(accent: settings::Accent) -> Div {
    let mut scene = col()
        .relative()
        .flex_none()
        .size(px(86.))
        .items_center()
        .justify_center();
    for i in 0usize..2 {
        scene = scene.child(
            div()
                .absolute()
                .rounded_full()
                .border_1()
                .border_color(tinted(accent.light, 120))
                .with_animation(
                    ("complete-ring", i),
                    Animation::new(Duration::from_millis(780)),
                    move |el, t| {
                        let p = ((t - i as f32 * 0.18) / 0.82).clamp(0., 1.);
                        el.inset(px(20. * (1. - p).powi(2)))
                            .opacity((1. - p).powi(2))
                    },
                ),
        );
    }
    scene.child(
        col()
            .relative()
            .items_center()
            .justify_center()
            .rounded_full()
            .size(px(50.))
            .bg(rgb(accent.dark))
            .border_1()
            .border_color(tinted(accent.light, 115))
            .child(check(accent.light)),
    )
}

// Draw the page icon as a stack of small sheets. The back sheets slide out
// from behind the front one, then the accent strokes write themselves in.
pub(crate) fn emblem(symbol: &'static str, accent: settings::Accent) -> Div {
    let mut stack = div().relative().flex_none().w(px(100.)).h(px(76.));
    for (i, side) in [-1., 1.].into_iter().enumerate() {
        stack = stack.child(
            div()
                .absolute()
                .top(px(14.))
                .w(px(42.))
                .h(px(46.))
                .rounded(px(9.))
                .border_1()
                .border_color(tinted(accent.light, 65))
                .bg(rgb(accent.dark))
                .with_animation(("sheet-edge", i), ease(440), move |el, t| {
                    el.left(px(29. + side * 22. * t)).opacity(t * 0.72)
                }),
        );
    }
    let mut sheet = col()
        .absolute()
        .left(px(24.))
        .w(px(52.))
        .h(px(60.))
        .items_center()
        .justify_center()
        .gap(px(5.))
        .rounded(px(11.))
        .border_1()
        .border_color(tinted(accent.light, 130))
        .bg(rgb(SURFACE))
        .shadow_md()
        .child(icon(symbol, accent.light).size(px(22.)));
    for (i, width) in [26., 16.].into_iter().enumerate() {
        sheet = sheet.child(
            div()
                .h(px(2.))
                .rounded_full()
                .bg(tinted(accent.light, 115))
                .with_animation(
                    ("ink", i),
                    Animation::new(Duration::from_millis(480)),
                    move |el, t| {
                        let p = (t * 2. - 0.5 - i as f32 * 0.45).clamp(0., 1.);
                        el.w(px(width * (1. - (1. - p).powi(3))))
                    },
                ),
        );
    }
    stack.child(sheet.with_animation("front-sheet", ease(320), |el, t| el.top(px(14. - 10. * t))))
}

pub(crate) fn page(view: Div, tab: usize) -> impl IntoElement {
    view.with_animation(("arrive", tab), ease(TAB_MS), |el, t| {
        el.relative()
            .top(px(2. * (1. - t)))
            .opacity(0.65 + 0.35 * t)
    })
}
pub(crate) fn reveal(view: Div) -> impl IntoElement {
    view.with_animation("reveal", ease(TAB_MS), |el, t| el.opacity(t))
}
pub(crate) fn loading(view: Div) -> impl IntoElement {
    view.with_animation(
        "shimmer",
        Animation::new(Duration::from_millis(1400))
            .repeat_synced()
            .with_max_fps(30.),
        |el, t| el.opacity(0.72 + 0.14 * (t * std::f32::consts::TAU).cos()),
    )
}
pub(crate) fn file(view: Div, index: usize) -> impl IntoElement {
    view.with_animation(("file-in", index), ease(TAB_MS), |el, t| {
        el.relative()
            .left(px(6. * (1. - t)))
            .opacity(0.15 + 0.85 * t)
    })
}
pub(crate) fn dialog<E>(view: E, popup: bool) -> impl IntoElement
where
    E: Styled + IntoElement + 'static,
{
    view.with_animation(
        "dialog",
        ease(if popup { POPUP_MS } else { DIALOG_MS }),
        move |el, t| {
            el.relative()
                .top(px((if popup { 4. } else { 10. }) * (1. - t)))
                .opacity((t * 1.35).min(1.))
        },
    )
}
/// Opens a section by growing it to its measured height.
pub(crate) fn unfold(view: Div, height: f32) -> impl IntoElement {
    div()
        .child(view.flex_none())
        .with_animation("unfold", ease(FOLD_MS), move |el, t| {
            if t >= 1. {
                el
            } else {
                el.overflow_hidden()
                    .max_h(px(height * t))
                    .opacity(0.25 + 0.75 * t)
            }
        })
}
/// A section that is closing, `p` of the way.
pub(crate) fn fold(view: Div, height: f32, p: f32) -> Div {
    let e = 1. - (1. - p).powi(3);
    div()
        .overflow_hidden()
        .max_h(px(height * (1. - e)))
        .opacity(1. - e)
        .child(view.flex_none())
}
pub(crate) fn drawer(view: Div) -> impl IntoElement {
    view.with_animation("drawer", ease(DIALOG_MS), |el, t| {
        el.relative().left(px(-460. * (1. - t)))
    })
}
pub(crate) fn summary_drawer(view: Div) -> impl IntoElement {
    view.with_animation("summary-drawer", ease(DIALOG_MS), |el, t| {
        el.relative().left(px(460. * (1. - t)))
    })
}
pub(crate) fn sheet(view: Div) -> impl IntoElement {
    view.with_animation("sheet", ease(DIALOG_MS), |el, t| {
        el.relative().top(px(320. * (1. - t)))
    })
}
pub(crate) fn backdrop(view: Div) -> impl IntoElement {
    view.with_animation("backdrop", ease(DIALOG_MS), |el, t| {
        el.bg(gpui::rgba((115. * t) as u32))
    })
}
#[derive(IntoElement)]
struct Counter(usize, u32);
impl RenderOnce for Counter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::{cell::Cell, time::Instant};
        let now = Instant::now();
        let state = window.use_state(cx, |_, _| Cell::new((self.0, self.0, now)));
        let track = state.read(cx);
        let (old, current, at) = track.get();
        let (old, at) = if self.0 != current {
            track.set((current, self.0, now));
            (current, now)
        } else {
            (old, at)
        };
        let t = if !window.is_window_active() || cx.reduce_motion() || old == self.0 {
            1.
        } else {
            (now.duration_since(at).as_secs_f32() / 0.22).min(1.)
        };
        if t < 1. {
            window.request_animation_frame()
        }
        let dy = if old < self.0 { 17. } else { -17. };
        let offset = dy * (1. - t).powi(3);
        let before = old.to_string();
        let mut digits = row().h(px(17.)).overflow_hidden();
        let value = self.0.to_string();
        for (i, c) in value.chars().enumerate() {
            let digit = |c: char| {
                label(c.to_string(), self.1, 11.)
                    .line_height(px(17.))
                    .w(px(7.))
                    .text_center()
            };
            let previous = before.chars().rev().nth(value.len() - 1 - i);
            let mut slot = div().relative().size(px(7.)).h(px(17.));
            if t < 1. && previous != Some(c) {
                if let Some(p) = previous {
                    slot = slot.child(digit(p).absolute().top(px(offset - dy)))
                }
                slot = slot.child(digit(c).absolute().top(px(offset)))
            } else {
                slot = slot.child(digit(c))
            }
            digits = digits.child(slot)
        }
        digits
    }
}
pub(crate) fn count(value: usize, color: u32, bg: u32) -> Div {
    row()
        .justify_center()
        .min_w(px(18.))
        .px(px(5.))
        .rounded(px(5.))
        .bg(rgb(bg))
        .font_weight(FontWeight::SEMIBOLD)
        .child(Counter(value, color))
}
pub(crate) fn bell(icon: gpui::Svg, seq: usize) -> impl IntoElement {
    icon.with_animation(
        ("ring", seq),
        Animation::new(Duration::from_millis(520)),
        |el, t| {
            let angles = [0f32, -18., 15., -11., 7., -3., 0.];
            let p = 6. * (1. - (1. - t).powf(1.5));
            let i = (p as usize).min(5);
            let angle = angles[i] + (angles[i + 1] - angles[i]) * (p - i as f32);
            el.with_transformation(gpui::Transformation::rotate(gpui::radians(
                angle.to_radians(),
            )))
        },
    )
}
pub(crate) fn tick(color: u32) -> impl IntoElement {
    let at = entrance();
    div().size(px(16.)).child(
        div()
            .overflow_hidden()
            .child(icon("check", color).flex_none())
            .with_animation("tick", ease(180), move |el, t| el.w(px(16. * at(t)))),
    )
}
pub(crate) fn chip(name: &'static str, index: usize, view: Div) -> impl IntoElement {
    let entrance = entrance();
    view.with_animation((name, index), ease(160), move |el, t| {
        let t = entrance(t);
        el.relative().top(px(4. * (1. - t))).opacity(t)
    })
}
pub(crate) fn badge(view: Div, count: usize) -> impl IntoElement {
    view.with_animation(
        ("badge", count),
        Animation::new(Duration::from_millis(200)),
        |el, t| {
            el.top(px(-5. + (1. - t) * 5. * (t * 7.).cos()))
                .opacity((t * 4.).min(1.))
        },
    )
}
pub(crate) fn tooltip(view: Div) -> impl IntoElement {
    view.with_animation("tip-enter", ease(120), |el, t| {
        el.relative().top(px((1. - t) * 3.)).opacity(t)
    })
}
pub(crate) fn check(color: u32) -> impl IntoElement {
    div()
        .h(px(28.))
        .overflow_hidden()
        .child(icon("check", color).size(px(26.)))
        .with_animation("check-in", ease(DIALOG_MS), |el, t| el.w(px(26. * t)))
}
pub(crate) fn copied(seq: usize) -> impl IntoElement {
    div().size(px(16.)).child(
        div()
            .overflow_hidden()
            .child(icon("check", GREEN))
            .with_animation(("copied", seq), ease(DIALOG_MS), |el, t| {
                el.w(px(16. * t)).opacity(t)
            }),
    )
}

pub(crate) fn tab_label(view: Div, active: bool) -> impl IntoElement {
    view.with_animation(
        ("tab-color", active as usize),
        ease(COLOR_MS),
        move |el, t| {
            let p = if active { t } else { 1. - t };
            el.text_color(blend(MUTED, FG, p))
        },
    )
}

pub(crate) fn activity(text: &str) -> Div {
    let count = text.chars().count().max(1) as f32;
    let mut line = row().flex_none();
    for (i, c) in text.chars().enumerate() {
        line = line.child(
            label(
                if c == ' ' {
                    "\u{a0}".into()
                } else {
                    c.to_string()
                },
                FG,
                13.,
            )
            .with_animation(
                ("activity", i),
                Animation::new(Duration::from_millis(1550))
                    .repeat_synced()
                    .with_max_fps(30.),
                move |el, t| {
                    let distance = (i as f32 / count - 1.6 * t + 0.3).abs();
                    el.opacity(0.52 + 0.48 * (1. - distance / 0.3).max(0.))
                },
            ),
        );
    }
    line
}

#[test]
fn switch_thumb_follows_theme_and_state() {
    let accent = settings::Accent::named("Blue");
    set_white(true);
    let (off, off_thumb) = switch_colors(accent, 0.);
    let (on, on_thumb) = switch_colors(accent, 1.);
    assert_eq!(off_thumb, rgb(DIM));
    assert_eq!(on_thumb, rgb(accent.light));
    assert_ne!(off_thumb, on_thumb);
    assert_ne!(off, off_thumb);
    assert_ne!(on, on_thumb);
    set_white(false);
    assert_eq!(switch_colors(accent, 1.).1, rgb(accent.foreground()));
}
#[derive(IntoElement)]
struct ProgressFill(f32, u32);
impl RenderOnce for ProgressFill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::{cell::Cell, time::Instant};
        let now = Instant::now();
        let state = window.use_state(cx, |_, _| Cell::new((0f32, self.0, now)));
        let track = state.read(cx);
        let (start, target, at) = track.get();
        let t = (now.duration_since(at).as_secs_f32() / 0.25).min(1.);
        let shown = if !window.is_window_active() || cx.reduce_motion() {
            self.0
        } else {
            target + (start - target) * (1. - t).powi(3)
        };
        if self.0 != target {
            track.set((shown, self.0, now))
        }
        if shown != self.0 {
            window.request_animation_frame()
        }
        div()
            .h_full()
            .rounded_full()
            .bg(rgb(self.1))
            .w(gpui::relative(shown))
    }
}
pub(crate) fn progress(id: &'static str, amount: f32, color: u32) -> impl IntoElement {
    div()
        .id(id)
        .size_full()
        .child(ProgressFill(amount.clamp(0., 1.), color))
}
pub(crate) fn row_entry(i: usize, line: Div) -> impl IntoElement {
    let wait = i.min(9) as f32 * 22.;
    let at = entrance();
    line.with_animation(
        ("table-row", i),
        Animation::new(Duration::from_millis(wait as u64 + 160)),
        move |el, t| {
            let p = ((at(t) * (wait + 160.) - wait) / 160.).clamp(0., 1.);
            el.relative().top(px(4. * (1. - p))).opacity(p)
        },
    )
}
pub(crate) fn arrive(face: Div) -> gpui::AnyElement {
    face.with_animation("pip-arrives", ease(370), |el, t| {
        el.relative()
            .left(px(165. * (1. - t)))
            .top(px(54. * (1. - t) - 14. * (t * std::f32::consts::PI).sin()))
    })
    .into_any_element()
}
