#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod cache;
mod github;
mod runtime;

use api::Backend;
use gpui::{
    App, Bounds, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb,
    size,
};

#[derive(Default)]
struct Board {
    webview: Option<wry::WebView>,
    busy: bool,
    code: Option<String>,
    message: Option<&'static str>,
}

impl Board {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_bounds(window, |board, window, _| {
            if let Some(view) = &board.webview {
                let _ = view.set_bounds(runtime::bounds(window));
            }
        })
        .detach();
        let mut board = Self::default();
        board.launch(false, window, cx);
        board
    }

    fn launch(&mut self, login: bool, window: &Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.message = None;
        cx.notify();
        let (sender, receiver) = async_channel::bounded(1);
        let task = cx.background_spawn(async move {
            if login {
                github::login(sender)?;
            } else {
                drop(sender);
            }
            let token = github::token()?.ok_or("Melde dich bei GitHub an.")?;
            Backend::new(token)
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(code) = receiver.recv().await {
                let _ = this.update(cx, |board, cx| {
                    board.code = Some(code);
                    cx.notify();
                });
            }
            let result = task.await;
            let _ = this.update_in(cx, |board, window, cx| {
                board.busy = false;
                board.code = None;
                match result {
                    Ok(backend) => match runtime::attach(window, backend) {
                        Ok((view, replies)) => {
                            board.webview = Some(view);
                            cx.spawn(async move |this, cx| {
                                while let Ok(script) = replies.recv().await {
                                    if this
                                        .update(cx, |board, _| {
                                            if let Some(view) = &board.webview {
                                                let _ = view.evaluate_script(&script);
                                            }
                                        })
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                            })
                            .detach();
                        }
                        Err(_) => {
                            board.message = Some("System-WebView konnte nicht geöffnet werden.")
                        }
                    },
                    Err(msg) => board.message = Some(msg),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(rgb(0x0a0a0a))
            .text_color(rgb(0xededed))
            .text_sm()
            .gap_4();
        if self.webview.is_some() {
            return root;
        }
        if let Some(code) = &self.code {
            return root
                .child("Gib diesen Code nur auf github.com/login/device ein.")
                .child(div().text_xl().child(code.clone()))
                .child(
                    div()
                        .id("device")
                        .cursor_pointer()
                        .text_color(rgb(0x4493f8))
                        .child("GitHub im Browser öffnen ↗")
                        .on_click(|_, _, cx| cx.open_url("https://github.com/login/device")),
                );
        }
        root.child(self.message.unwrap_or("Gitboard wird geladen …"))
            .when(!self.busy, |el| {
                el.child(
                    div()
                        .id("login")
                        .cursor_pointer()
                        .text_color(rgb(0x4493f8))
                        .child("Mit GitHub anmelden")
                        .on_click(
                            cx.listener(|board, _, window, cx| board.launch(true, window, cx)),
                        ),
                )
                .child(
                    div()
                        .id("retry")
                        .cursor_pointer()
                        .child("Erneut versuchen")
                        .on_click(
                            cx.listener(|board, _, window, cx| board.launch(false, window, cx)),
                        ),
                )
            })
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1160.), px(800.)), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(540.), px(360.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Gitboard".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Board::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
