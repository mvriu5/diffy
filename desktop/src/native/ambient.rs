use super::*;
use gpui::{canvas, fill, point, rgba};

/// GPUI clips children to a rectangle. Restore the frame over the four
/// corners after both the tiled backdrop and the page have been painted.
pub(super) fn page_corners() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |inner, _, window, _| {
            let border = px(CONTENT_BORDER);
            let frame = inner.dilate(border);
            let radius = px(DIALOG_RADIUS)
                .min(frame.size.width / 2.)
                .min(frame.size.height / 2.);
            if radius <= border {
                return;
            }
            // The inside edge of this thick outline follows the outer frame.
            let outside = frame.dilate(radius);
            let side = radius - border;
            for x in [inner.left(), inner.right() - side] {
                for y in [inner.top(), inner.bottom() - side] {
                    let bounds = Bounds::new(point(x, y), size(side, side));
                    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                        window.paint_quad(
                            gpui::outline(outside, rgb(SURFACE), gpui::BorderStyle::Solid)
                                .corner_radii(radius * 2.)
                                .border_widths(radius),
                        );
                        window.paint_quad(
                            gpui::outline(frame, rgb(LINE), gpui::BorderStyle::Solid)
                                .corner_radii(radius)
                                .border_widths(border),
                        );
                    });
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

// A stable tile avoids generating noise or allocating a viewport-sized bitmap per frame.
fn grain(review: bool) -> Arc<gpui::RenderImage> {
    use std::sync::OnceLock;
    static TILES: [OnceLock<Arc<gpui::RenderImage>>; 4] = [const { OnceLock::new() }; 4];
    let white = is_white();
    TILES[review as usize + 2 * white as usize]
        .get_or_init(|| {
            let mut seed = 0x9e3779b9u32;
            let pixels = image::RgbaImage::from_fn(160, 160, |_, _| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let v = if review {
                    11 + ((seed >> 31) as u8)
                } else {
                    11 + ((seed >> 30) as u8)
                };
                let v = if white { 255 - (v - 11) } else { v };
                image::Rgba([v, v, v, 255])
            });
            Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)]))
        })
        .clone()
}
/// Everything the backdrop of a page depends on.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Look {
    pub(super) wide: bool,
    pub(super) accent: settings::Accent,
    pub(super) white: bool,
    /// Page whose opening sends a wave through the dots.
    pub(super) page: Option<usize>,
}

/// Thousands of dots that rarely change, kept apart from the page above them.
#[derive(Default)]
pub(super) struct Backdrop {
    look: Option<Look>,
    wave: Wave,
}

impl Backdrop {
    /// Returns whether the backdrop has to be painted again.
    pub(super) fn set(&mut self, look: Look) -> bool {
        self.look.replace(look) != Some(look)
    }
}

impl Render for Backdrop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().relative().size_full();
        let Some(look) = self.look else { return root };
        let wave = look
            .page
            .and_then(|page| self.wave.sample(page, cx.reduce_motion(), window));
        root.child(scene(look.wide, look.accent, wave))
    }
}

#[derive(Default)]
pub(super) struct Wave {
    page: Option<usize>,
    start: Option<std::time::Instant>,
}

impl Wave {
    pub(super) fn sample(
        &mut self,
        page: usize,
        reduced: bool,
        window: &mut Window,
    ) -> Option<f32> {
        if self.page.replace(page).is_some_and(|old| old != page) {
            self.start = Some(std::time::Instant::now());
        }
        let t = self.start?.elapsed().as_secs_f32() / 0.54;
        if reduced || t >= 1. {
            self.start = None;
            return None;
        }
        window.request_animation_frame();
        Some(t)
    }
}

// A narrow crest followed by a softer wake, originating at the navigation edge.
fn crest(distance: f32, t: f32) -> f32 {
    let delta = distance - (1. - (1. - t).powi(2)) * 1.32;
    let width = if delta < 0. { 0.24 } else { 0.09 };
    (1. - delta.abs() / width).max(0.).powi(2) * (1. - t * t)
}

#[test]
fn wave_has_a_soft_wake_and_fades_out() {
    let peak = 1.32 * 0.75;
    assert!(crest(peak, 0.5) > crest(peak - 0.1, 0.5));
    assert!(crest(peak - 0.1, 0.5) > crest(peak + 0.1, 0.5));
    assert_eq!(crest(1.32, 1.), 0.);
}

pub(super) fn scene(review: bool, accent: settings::Accent, wave: Option<f32>) -> impl IntoElement {
    let noise = grain(review);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w < 1. || h < 1. {
                return;
            }
            // Outside a layer, GPUI looks up the draw order of every single dot.
            window.paint_layer(|window| {
                for y in 0..(h / 160.).ceil() as usize {
                    for x in 0..(w / 160.).ceil() as usize {
                        let tile = Bounds::new(
                            bounds.origin + point(px(160. * x as f32), px(160. * y as f32)),
                            size(px(160.), px(160.)),
                        );
                        let _ = window.paint_image(
                            bounds.intersect(&tile),
                            tile,
                            Default::default(),
                            noise.clone(),
                            0,
                            false,
                        );
                    }
                }
            });
            window.paint_layer(|window| {
                let center = bounds.origin + point(px(w / 2.), px(h / 2.));
                if review {
                    let r = (w * 0.7).min(600.);
                    for step in 1..=6 {
                        let t = step as f32 / 10.;
                        let a = r * t;
                        let b = 290. * t;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    bounds.origin + point(px(w / 2. - a), px(0.12 * h + 130. - b)),
                                    size(px(2. * a), px(2. * b)),
                                ),
                                tinted(accent.light, 1),
                            )
                            .corner_radii(px(b.min(a))),
                        );
                    }
                }
                let nx = (w / 44.).ceil() as i32;
                let ny = (h / 44.).ceil() as i32;
                for j in -ny..=ny {
                    let dy = j as f32 * 22.;
                    for i in -nx..=nx {
                        let dx = i as f32 * 22.;
                        let distance = (dx / w).hypot(dy / h + 0.2) * std::f32::consts::SQRT_2;
                        let fade = if review {
                            ((distance - 0.16) / 0.32).min((0.78 - distance) / 0.30)
                        } else {
                            (0.76 - distance) / 0.66
                        };
                        let alpha = (if review {
                            4. + fade.clamp(0., 1.) * 12.
                        } else {
                            7. + fade.clamp(0., 1.) * 19.
                        }) as u32;
                        if let Some(t) = wave {
                            let d = (dx / w + 0.5).hypot((dy / h + 0.25) * 0.65);
                            let strength = crest(d, t);
                            if strength > 0.01 {
                                let radius = 1. + 1.35 * strength;
                                window.paint_quad(
                                    fill(
                                        Bounds::new(
                                            center + point(px(dx - radius), px(dy - radius)),
                                            size(px(2. * radius), px(2. * radius)),
                                        ),
                                        tinted(accent.light, (strength * 96.) as u8),
                                    )
                                    .corner_radii(px(radius)),
                                );
                            }
                        }
                        if alpha > 0 {
                            window.paint_quad(
                                fill(
                                    Bounds::new(
                                        center + point(px(dx - 1.), px(dy - 1.)),
                                        size(px(2.), px(2.)),
                                    ),
                                    rgba(0x6b6b6b00 | alpha),
                                )
                                .corner_radii(px(1.)),
                            );
                        }
                    }
                }
            });
        },
    )
    .absolute()
    .top_0()
    .bottom_0()
    .left_0()
    .right_0()
}

// Draw behind the row contents. Sampling in paint also tracks scrolling under a stationary mouse.
type HoverSample = (gpui::Point<gpui::Pixels>, std::time::Instant);
#[derive(Default, Clone)]
pub(super) struct Hover(std::rc::Rc<std::cell::RefCell<Option<HoverSample>>>);

impl Hover {
    pub(super) fn spot(
        &self,
        selected: bool,
        accent: settings::Accent,
    ) -> impl IntoElement + use<> {
        let last = self.0.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let mouse = window.mouse_position();
                if !bounds.contains(&mouse) {
                    return;
                }
                let mut last = last.borrow_mut();
                if last.as_ref().is_none_or(|(p, _)| *p != bounds.origin) {
                    *last = Some((bounds.origin, std::time::Instant::now()))
                }
                let t = if cx.reduce_motion() {
                    1.
                } else {
                    (last.as_ref().unwrap().1.elapsed().as_secs_f32() * 1000.
                        / motion::HOVER_MS as f32)
                        .min(1.)
                };
                if t < 1. {
                    window.request_animation_frame()
                }
                let opacity = if selected { 0.04 } else { 0.08 };
                window.paint_quad(fill(
                    bounds,
                    tinted(accent.base, (255. * opacity * t) as u8),
                ));
                if cx.reduce_motion() {
                    return;
                }
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    for step in 1..=(10. * t) as usize {
                        let t = step as f32 / 10.;
                        let x = 120. * t;
                        let y = 56. * t;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    mouse - point(px(x), px(y)),
                                    size(px(2. * x), px(2. * y)),
                                ),
                                tinted(accent.light, 1),
                            )
                            .corner_radii(px(y)),
                        );
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
