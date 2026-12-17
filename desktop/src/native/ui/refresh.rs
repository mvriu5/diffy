use super::*;
use gpui::{LineCap, LineJoin, PathBuilder, PathStyle, canvas, point};
use std::{cell::Cell, f32::consts::TAU, time::Instant};

#[derive(IntoElement)]
pub(crate) struct Refresh {
    loading: bool,
    size: f32,
}

impl Refresh {
    pub(crate) fn new(loading: bool) -> Self {
        Self { loading, size: 16. }
    }
    pub(crate) fn loading(size: f32) -> Self {
        Self {
            loading: true,
            size,
        }
    }
}

#[derive(Clone, Copy)]
struct Transition {
    start: Instant,
    changed: Instant,
    from: f32,
    loading: bool,
}
impl Transition {
    fn amount(self, now: Instant) -> f32 {
        let elapsed = now.duration_since(self.changed).as_secs_f32();
        if self.loading {
            (self.from + elapsed / 0.28).min(1.)
        } else {
            (self.from - elapsed / 0.32).max(0.)
        }
    }
    fn sample(&mut self, loading: bool, now: Instant) -> (f32, f32) {
        let t = self.amount(now);
        // Keep the wave in phase even if another refresh starts during the return.
        if loading != self.loading {
            if loading && t == 0. {
                self.start = now
            }
            self.changed = now;
            self.from = t;
            self.loading = loading;
        }
        let phase = TAU * (now.duration_since(self.start).as_secs_f32() / 0.92).fract();
        (t * t * (3. - 2. * t), phase)
    }
}

// Split the original 16px refresh arc at the places nearest each bar.
// Reverse the left-hand pieces so the strokes straighten without folding.
const SECTIONS: [(usize, f32, f32); 5] = [
    (4, -0.08176, 0.93),
    (2, 0.93, 2.24),
    (0, 3.55, 2.24),
    (1, 4.59, 3.55),
    (3, 4.59, 5.4377),
];
fn vertex(section: usize, u: f32, t: f32, phase: f32) -> (f32, f32) {
    let (bar, start, end) = SECTIONS[section];
    let (sin, cos) = (start + (end - start) * u).sin_cos();
    let (x, y) = (8.02004 + 6. * cos, 8.48998 + 6. * sin);
    let wave = (phase - bar as f32 * 1.04).sin();
    let height = 6.7 + 3.9 * wave;
    let bx = 2. + bar as f32 * 3.;
    let by = 8. - 0.65 * wave + (u - 0.5) * height;
    (x + (bx - x) * t, y + (by - y) * t)
}

impl RenderOnce for Refresh {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let state = window.use_state(cx, |_, _| {
            Cell::new(Transition {
                start: now,
                changed: now,
                from: 0.,
                loading: false,
            })
        });
        let state = state.read(cx);
        let mut transition = state.get();
        let (mut t, mut phase) = transition.sample(self.loading, now);
        state.set(transition);
        if cx.reduce_motion() {
            t = if self.loading { 1. } else { 0. };
            phase = 0.;
        } else if self.loading || t > 0. {
            window.request_animation_frame();
        }
        if t == 0. {
            return icon("refresh", MUTED)
                .size(px(self.size))
                .into_any_element();
        }
        let color = rgb(MUTED);
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let scale = f32::from(bounds.size.width) / 16.;
                let at = |x: f32, y: f32| bounds.origin + point(px(x * scale), px(y * scale));
                let mut path = PathBuilder::stroke(px((1.35 + 0.45 * t) * scale));
                if let PathStyle::Stroke(style) = &mut path.style {
                    style.line_cap = LineCap::Round;
                    style.line_join = LineJoin::Round;
                }
                for i in 0..5 {
                    let pos = |u| {
                        let (x, y) = vertex(i, u, t, phase);
                        at(x, y)
                    };
                    path.move_to(pos(0.));
                    if t < 1. {
                        for j in 1..10 {
                            path.line_to(pos(j as f32 / 10.))
                        }
                    }
                    path.line_to(pos(1.));
                    if i == 4 && t < 1. {
                        let (x, y) = vertex(i, 1., t, phase);
                        let k = (1. - t).powi(3);
                        let tip = at(x + k, y + k);
                        path.line_to(tip);
                        path.move_to(at(x + k, y - 3. * k));
                        path.line_to(tip);
                        path.line_to(at(x - 3. * k, y + k));
                    }
                }
                if let Ok(p) = path.build() {
                    window.paint_path(p, color)
                }
            },
        )
        .size(px(self.size))
        .flex_none()
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_reverses_without_jumping() {
        let start = Instant::now();
        let mut s = Transition {
            start,
            changed: start,
            from: 0.,
            loading: false,
        };
        assert_eq!(s.sample(true, start).0, 0.);
        for (ms, loading) in [(140, false), (210, true), (610, false)] {
            let now = start + std::time::Duration::from_millis(ms);
            let before = s.sample(!loading, now);
            assert_eq!(before, s.sample(loading, now));
            if ms == 610 {
                assert_eq!(before.0, 1.)
            }
        }
        assert_eq!(
            s.sample(false, start + std::time::Duration::from_secs(1)).0,
            0.
        );
    }
    #[test]
    fn arc_unfolds_into_five_vertical_bars_inside_the_button() {
        for i in 0..5 {
            let (x, y) = vertex(i, 1., 0., 0.);
            let (a, b) = vertex(i, 0., 0., 0.);
            if i == 0 {
                assert!((a - 14.).abs() < 0.01 && (b - 8.).abs() < 0.01)
            }
            if i == 4 {
                assert!((x - 12.).abs() < 0.01 && (y - 4.).abs() < 0.01)
            }
            for step in 0..32 {
                let phase = TAU * step as f32 / 32.;
                let (x, y) = vertex(i, 0., 1., phase);
                let (a, b) = vertex(i, 1., 1., phase);
                assert!((x - a).abs() < 0.001 && y >= 1. && b <= 15. && y < b);
            }
        }
    }
}
