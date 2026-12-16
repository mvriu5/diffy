use super::*;
use gpui::{Animation, AnimationExt};
use std::time::Duration;

pub(crate) const HOVER_MS: u64 = 100;
pub(crate) const COLOR_MS: u64 = 120;
pub(crate) const FOLD_MS: u64 = 180;
pub(crate) const DIALOG_MS: u64 = 200;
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
        let angle = if cx.reduce_motion() {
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

fn blend(from: u32, to: u32, p: f32) -> gpui::Rgba {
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

pub(crate) fn page(view: Div, tab: usize) -> impl IntoElement {
    view.with_animation(("arrive", tab), ease(TAB_MS), |el, t| {
        el.relative().top(px(5. * (1. - t))).opacity(t)
    })
}
pub(crate) fn reveal(view: Div) -> impl IntoElement {
    view.with_animation("reveal", ease(TAB_MS), |el, t| el.opacity(t))
}
pub(crate) fn stop_shimmer(button: gpui::Stateful<Div>) -> impl IntoElement {
    button.with_animation(
        "stop-shimmer",
        Animation::new(Duration::from_millis(1700))
            .repeat_synced()
            .with_max_fps(30.),
        |el, t| {
            el.bg(gpui::linear_gradient(
                t * 360.,
                gpui::linear_color_stop(rgb(0x454549), 0.15),
                gpui::linear_color_stop(rgb(0x929297), 0.85),
            ))
        },
    )
}
pub(crate) fn loading(view: Div) -> impl IntoElement {
    view.with_animation(
        "shimmer",
        Animation::new(Duration::from_millis(1400))
            .repeat_synced()
            .with_max_fps(30.),
        |el, t| el.opacity(0.78 + 0.22 * (t * std::f32::consts::TAU).cos()),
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
pub(crate) fn spin(icon: gpui::Svg) -> impl IntoElement {
    icon.with_animation(
        "spin",
        Animation::new(Duration::from_millis(900)).repeat(),
        |el, t| {
            el.with_transformation(gpui::Transformation::rotate(gpui::radians(
                t * std::f32::consts::TAU,
            )))
        },
    )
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
pub(crate) fn count(view: Div, index: usize, value: usize) -> impl IntoElement {
    view.with_animation(
        (["issues", "prs", "reviews"][index], value),
        ease(COLOR_MS),
        |el, t| el.relative().top(px(4. * (1. - t))).opacity(0.4 + 0.6 * t),
    )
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
