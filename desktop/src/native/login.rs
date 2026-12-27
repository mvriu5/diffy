use super::*;

/// Permission and sign-in problems that can be solved without leaving the dashboard.
#[derive(Default)]
pub(super) struct Access {
    pub projects_missing: bool,
    pub expired: bool,
    busy: bool,
    code: Option<String>,
    error: Option<&'static str>,
}

fn open_device_page(accent: settings::Accent) -> gpui::Stateful<Div> {
    submit("Open GitHub in the browser ↗", accent, false)
        .id("device-login")
        .on_click(|_, _, cx| cx.open_url("https://github.com/login/device"))
}

const CODE_HINT: &str = "Only enter this code on github.com/login/device.";

impl Board {
    /// Runs gh next to the open session. The next refresh picks up the new token.
    fn renew_access(&mut self, cx: &mut Context<Self>) {
        if self.access.busy {
            return;
        }
        self.access.busy = true;
        self.access.error = None;
        cx.notify();
        let expired = self.access.expired;
        let (sender, receiver) = async_channel::bounded(1);
        let task = cx.background_spawn(async move {
            if expired {
                github::login(sender)
            } else {
                github::add_projects(sender)
            }
        });
        cx.spawn(async move |this, cx| {
            if let Ok(code) = receiver.recv().await {
                let _ = this.update(cx, |b, cx| {
                    b.access.code = Some(code);
                    cx.notify()
                });
            }
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.access.busy = false;
                b.access.code = None;
                match result {
                    Ok(()) => {
                        b.access = Default::default();
                        b.refresh(cx);
                    }
                    Err(e) => b.access.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }

    fn decline_projects(&mut self, cx: &mut Context<Self>) {
        self.access.projects_missing = false;
        self.access.error = None;
        let login = text(&self.data.viewer, "login").to_owned();
        let task = cx.background_spawn(async move { github::decline_projects(&login) });
        cx.spawn(async move |this, cx| {
            if let Err(e) = task.await {
                let _ = this.update(cx, |b, cx| {
                    b.error = Some(e);
                    cx.notify()
                });
            }
        })
        .detach();
        cx.notify()
    }

    pub(super) fn access_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let access = &self.access;
        if !access.expired && !access.projects_missing {
            return None;
        }
        let message = if access.expired {
            "Your GitHub sign-in expired or was revoked."
        } else {
            "Project status and sprints are hidden because your sign-in has no project access."
        };
        let mut content = row().flex_wrap().gap(px(CONTROL_GAP)).child(
            label(
                access.error.unwrap_or(message),
                if access.error.is_some() { RED } else { FG },
                CONTROL,
            )
            .whitespace_normal()
            .line_height(px(19.))
            .min_w(px(180.))
            .flex_1(),
        );
        if let Some(code) = &access.code {
            content = row()
                .flex_wrap()
                .gap(px(CONTROL_GAP))
                .child(label(code.clone(), FG, 16.).font_family("Geist Mono"))
                .child(
                    label(CODE_HINT, MUTED, CONTROL)
                        .whitespace_normal()
                        .min_w(px(180.))
                        .flex_1(),
                )
                .child(open_device_page(self.accent));
        } else {
            content = content.child(
                pending_button(
                    if access.expired {
                        "Sign in again"
                    } else {
                        "Allow project access"
                    },
                    access.busy,
                )
                .id("renew-access")
                .on_click(cx.listener(|b, _, _, cx| b.renew_access(cx))),
            );
            if !access.expired && !access.busy {
                content = content.child(
                    dismiss()
                        .id("dismiss-projects")
                        .on_click(cx.listener(|b, _, _, cx| b.decline_projects(cx))),
                );
            }
        }
        Some(
            content
                .flex_none()
                .px(px(12.))
                .py(px(9.))
                .rounded(px(CARD_RADIUS))
                .border_1()
                .bg(tinted(GOLD, 14))
                .border_color(tinted(GOLD, 66)),
        )
    }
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
            .child(pip::icon(self.accent, if small { 60. } else { 88. }))
            .child(
                col()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        label("Welcome to Diffy", FG, if small { 24. } else { 28. })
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
                    .child(label(CODE_HINT, MUTED, CONTROL))
                    .child(open_device_page(self.accent).h(px(38.)).px(px(20.))),
            );
        } else if self.busy {
            content = content.child(
                row()
                    .h(px(40.))
                    .gap(px(CONTROL_GAP))
                    .child(Refresh::loading(16.))
                    .child(label("Connecting to GitHub …", MUTED, CONTROL)),
            );
        } else {
            content = content
                .child(
                    submit("Sign in with GitHub", self.accent, false)
                        .id("auth")
                        .h(px(40.))
                        .px(px(22.))
                        .rounded(px(CARD_RADIUS))
                        .text_size(px(TITLE))
                        .on_click(cx.listener(|b, _, _, cx| b.login(cx))),
                )
                .child(
                    button("Use local chat without GitHub")
                        .id("local-chat")
                        .on_click(cx.listener(|b, _, window, cx| {
                            if b.busy || b.api.is_some() {
                                return;
                            }
                            match github::Session::Local.save() {
                                Ok(()) => {
                                    window.replace_root(cx, Board::new);
                                }
                                Err(e) => {
                                    b.error = Some(e);
                                    cx.notify();
                                }
                            }
                        })),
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
