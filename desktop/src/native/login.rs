use super::*;
use std::sync::OnceLock;

fn logo() -> Arc<gpui::Image> {
    static LOGO: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            include_bytes!("../../windows/Assets/Logo310.png").to_vec(),
        ))
    })
    .clone()
}

pub(super) fn app_icon(size: f32) -> Div {
    // Match the rounded corners of the 310 px asset at both display sizes.
    let radius = px(size * 73. / 310.);
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(img(logo()).size_full())
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .border_1()
                .border_color(gpui::rgba(0xffffff30))
                .shadow(vec![gpui::BoxShadow {
                    inset: true,
                    color: gpui::rgba(0xffffff26).into(),
                    offset: gpui::point(px(0.), px(size * 0.025)),
                    blur_radius: px(size * 0.055),
                    spread_radius: px(-1.),
                }]),
        )
}

impl Board {
    pub(super) fn login_screen(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let small = content_size(window).height < px(480.);
        let mut content = col()
            .flex_none()
            .items_center()
            .text_center()
            .w_full()
            .max_w(px(440.))
            .gap(px(if small { 12. } else { 22. }))
            .child(app_icon(if small { 86. } else { 144. }))
            .child(
                col()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        label("Welcome to Gitboard", FG, if small { 24. } else { 28. })
                            .line_height(px(36.))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .max_w(px(352.))
                            .text_size(px(15.))
                            .line_height(px(22.))
                            .text_color(rgb(MUTED))
                            .child("Your GitHub issues, pull requests and reviews in one place."),
                    ),
            );
        if let Some(code) = &self.auth_code {
            content = content.child(
                col()
                    .items_center()
                    .gap(px(CONTROL_GAP))
                    .child(
                        label(code.clone(), FG, 20.)
                            .font_family("Geist Mono")
                            .line_height(px(28.)),
                    )
                    .child(label(
                        "Only enter this code on github.com/login/device.",
                        MUTED,
                        CONTROL,
                    ))
                    .child(
                        submit("Open GitHub in the browser ↗", self.accent, false)
                            .id("device-login")
                            .h(px(38.))
                            .px(px(20.))
                            .on_click(|_, _, cx| cx.open_url("https://github.com/login/device")),
                    ),
            );
        } else if self.busy {
            content = content.child(
                row()
                    .h(px(40.))
                    .gap(px(CONTROL_GAP))
                    .child(motion::spin(icon("refresh", MUTED)))
                    .child(label("Connecting to GitHub …", MUTED, CONTROL)),
            );
        } else {
            content = content.child(
                submit("Sign in with GitHub", self.accent, false)
                    .id("auth")
                    .h(px(40.))
                    .px(px(22.))
                    .rounded(px(CARD_RADIUS))
                    .text_size(px(TITLE))
                    .on_click(cx.listener(|b, _, _, cx| b.login(cx))),
            );
            if let Some(message) = self.error {
                content = content.child(
                    div()
                        .text_size(px(CONTROL))
                        .text_color(rgb(RED))
                        .child(message),
                );
            }
        }
        col().size_full().child(
            div()
                .id("login-screen")
                .size_full()
                .overflow_y_scroll()
                .child(
                    col()
                        .min_h_full()
                        .items_center()
                        .justify_center()
                        .p(px(INSET))
                        .child(content),
                ),
        )
    }
}
