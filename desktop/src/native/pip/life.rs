use super::*;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct Life {
    pub born: Option<Instant>,
    pub last_input: Option<Instant>,
    gaze: Option<(Instant, f32, f32)>,
    clicks: u8,
    jump: Option<(Instant, bool)>,
    pub wave: Option<(Instant, Accent, gpui::Point<gpui::Pixels>)>,
    pub theme: Option<(Instant, bool)>,
}
impl Life {
    pub fn input(&mut self) -> bool {
        let now = Instant::now();
        let wake = self
            .last_input
            .is_some_and(|t| t.elapsed().as_secs() >= 300);
        if wake {
            self.born = Some(now)
        }
        self.last_input = Some(now);
        wake
    }
    fn click(&mut self) {
        if self.jump.is_none_or(|(t, _)| t.elapsed().as_millis() > 600) {
            self.clicks = 0
        }
        self.clicks += 1;
        self.jump = Some((Instant::now(), self.clicks == 5));
        if self.clicks == 5 {
            self.clicks = 0
        }
    }
}
fn ornament(path: &'static str, tint: u32) -> gpui::Svg {
    svg().data(format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='{path}' stroke='black' fill='none' stroke-linecap='round' stroke-width='1.65'/></svg>").as_bytes()).absolute().inset_0().size_full().text_color(gpui::rgb(tint))
}
pub(super) fn special(p: &Portrait, action: Action, t: f32) -> Div {
    use Action::*;
    let (lift, x, y) = action.pose(t);
    let wave = (t * std::f32::consts::TAU).sin();
    let mut base = div().relative().size(px(22.)).flex_none().top(px(lift));
    if matches!(action, Sleep | Wink | Surprise | Celebrate | Wake)
        && (!matches!(action, Wake) || t < 0.24 || (0.45..0.56).contains(&t))
    {
        let path = match action {
            Wink => "M6 13Q8 11 10 13 M16 11v3 M11 15q1 2 3 0",
            Surprise => "M8 11v3 M16 11v3 M11 16a1 1 0 1 1 2 0a1 1 0 1 1-2 0",
            Celebrate => "M6 13q2-4 4 0M14 13q2-4 4 0 M10 15q2 3 4 0",
            _ => "M6 12q2 2 4 0M14 12q2 2 4 0 M11 15h2",
        };
        base = base
            .child(img(p.fur.clone()).size_full())
            .child(ornament(path, 0x231529));
    } else {
        base = layers(base, p, (lift, x, y))
    }
    match action {
        Read | Edit => base.child(ornament(
            "M4 10h6v4q-3 3-6 0zM14 10h6v4q-3 3-6 0z M10 11h4",
            0x211c30,
        )),
        Fetch => base.child(
            ornament("M13 14a4 4 0 1 0 8 0a4 4 0 1 0-8 0M20 17l3 5", 0xdce9fa).left(px(1.5 * wave)),
        ),
        Coffee => base.child(ornament(
            "M13 15h7v4q-3 4-7 0z M20 16q5 1 0 3 M16 12q-2-2 0-4",
            0xffedcf,
        )),
        Wait => base.child(ornament("M6 7l3-1M15 6l3 1", 0x241928).top(px(wave))),
        Test => base.child(ornament("M5 8l5 2M19 8l-5 2", 0x241928)),
        Celebrate => base.child(ornament("M3 2v5M1 4h4M20 1v5M18 3h4", 0xffdc58)),
        Compress => base.h(px(22. - 6. * wave.abs())).top(px(6. * wave.abs())),
        _ => base,
    }
}

// A small cache of rotated sprites is only created on the first click.
fn flip(p: &Portrait, t: f32, reverse: bool) -> Div {
    let frames = p.flip.get_or_init(|| {
        let source = image::load_from_memory(&p.png)
            .unwrap()
            .resize_exact(44, 44, image::imageops::FilterType::Triangle)
            .into_rgba8();
        (0..24)
            .map(|i| {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
                render(RgbaImage::from_fn(56, 56, |x, y| {
                    let (u, v) = (x as f32 - 27.5, y as f32 - 27.5);
                    source
                        .get_pixel_checked(
                            (22. + u * c + v * s).floor() as i32 as u32,
                            (22. - u * s + v * c).floor() as i32 as u32,
                        )
                        .copied()
                        .unwrap_or(image::Rgba([0; 4]))
                }))
            })
            .collect()
    });
    let i = (24. * t) as usize % 24;
    div()
        .absolute()
        .left(px(-3.))
        .top(px(-3. - 4. * (t * std::f32::consts::PI).sin()))
        .size(px(28.))
        .child(img(frames[if reverse { (24 - i) % 24 } else { i }].clone()).size_full())
}
fn hard_hat() -> Div {
    div()
        .absolute()
        .left(px(1.))
        .top(px(-3.))
        .w(px(20.))
        .h(px(10.))
        .child(
            div()
                .absolute()
                .left(px(2.))
                .top(px(1.))
                .w(px(16.))
                .h(px(9.))
                .rounded_t(px(8.))
                .bg(rgb(0xffbb27)),
        )
        .child(
            div()
                .absolute()
                .left(px(8.))
                .w(px(4.))
                .h(px(8.))
                .rounded_t(px(1.))
                .bg(rgb(0xffdf70)),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .w_full()
                .h(px(3.))
                .rounded(px(1.))
                .bg(rgb(0xffcf45))
                .border_b_1()
                .border_color(rgb(0xb46710)),
        )
}

impl Board {
    pub(crate) fn mascot(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let state = &self.life;
        let p = portrait(self.accent);
        let mut frame = div().relative().size(px(22.)).flex_none();
        let anim = !cx.reduce_motion();
        let jump = state
            .jump
            .filter(|(at, _)| anim && at.elapsed().as_millis() < 590);
        let mut moving = false;
        let face = if !anim {
            icon(self.accent, 22.)
        } else if let Some((at, rev)) = jump {
            moving = true;
            flip(&p, at.elapsed().as_secs_f32() / 0.59, rev)
        } else if let Some((at, old, _)) = state
            .wave
            .filter(|(at, _, _)| at.elapsed().as_millis() < 400)
        {
            moving = true;
            div().size(px(22.)).relative().child(icon(old, 22.)).child(
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .w(px(55. * at.elapsed().as_secs_f32()))
                    .child(icon(self.accent, 22.)),
            )
        } else if let Some(at) = state.born.filter(|at| at.elapsed().as_millis() < 1050) {
            moving = true;
            special(&p, Action::Wake, at.elapsed().as_secs_f32() / 1.05)
        } else if let Some(pose) = self.pip_focus() {
            moving = true;
            layers(div().relative().size_full(), &p, pose)
        } else if let Some((_, x, y)) = state
            .gaze
            .filter(|(at, _, _)| at.elapsed().as_millis() < 1100)
        {
            moving = true;
            layers(div().relative().size_full(), &p, (0., x, y))
        } else if state
            .last_input
            .is_some_and(|at| at.elapsed().as_secs() >= 300)
        {
            special(&p, Action::Sleep, 0.)
        } else if let Some((action, t)) = self.chat.mascot_state(self.tabs.chat_id()) {
            special(&p, action, t)
        } else {
            icon(self.accent, 22.)
        };
        if moving {
            window.request_animation_frame()
        }
        let count = self.chat.factory_count();
        frame = frame.child(face.when(count > 0 && jump.is_none(), |face| face.child(hard_hat())));
        if count > 0 {
            frame = frame.child(
                label(
                    if count > 99 {
                        "99+".into()
                    } else {
                        count.to_string()
                    },
                    0x241928,
                    9.5,
                )
                .absolute()
                .right(px(-10.))
                .bottom(px(-4.))
                .min_w(px(15.))
                .line_height(px(13.))
                .px(px(3.))
                .text_center()
                .font_weight(FontWeight::BOLD)
                .rounded_full()
                .border_1()
                .border_color(rgb(SURFACE))
                .bg(rgb(0xffcf45)),
            );
        }
        div().child(
            frame
                .id("pip-title")
                .cursor_pointer()
                .when(self.api.is_some(), |pip| {
                    pip.tooltip(move |_, cx| {
                        let noun = if count == 1 { "agent" } else { "agents" };
                        let title = format!(
                            "Software Factory · {count} {noun} working\nShift + click to open"
                        );
                        cx.new(|_| ReviewTip(title, String::new(), FG)).into()
                    })
                })
                .on_click(cx.listener(|b, event: &gpui::ClickEvent, _, cx| {
                    if event.modifiers().shift && b.api.is_some() {
                        b.open_factory(cx);
                    } else {
                        b.life.click();
                        cx.notify()
                    }
                }))
                .on_mouse_move(cx.listener(|b, e: &gpui::MouseMoveEvent, _, cx| {
                    let x = ((f32::from(e.position.x) - 24.) / 5.).clamp(-2., 2.);
                    let y = ((f32::from(e.position.y) - 20.) / 6.).clamp(-2., 2.);
                    b.life.gaze = Some((Instant::now(), x, y));
                    b.life.input();
                    cx.notify()
                })),
        )
    }
}

#[test]
fn fifth_click_reverses_flip_once() {
    let mut life = Life::default();
    for i in 1..=6 {
        life.click();
        assert_eq!(life.jump.unwrap().1, i == 5);
    }
}
