#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod github;

use gpui::{
    App, Bounds, FontWeight, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*,
    px, rgb, size,
};
use std::time::Duration;

const MUTED: u32 = 0xa1a1aa;
const LINE: u32 = 0x29292c;
const BLUE: u32 = 0x74b5ff;

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab {
    #[default]
    Todos,
    Reviews,
    Actions,
}

#[derive(Default)]
struct Board {
    tab: Tab,
    data: Option<github::Overview>,
    activity: Option<github::Activity>,
    loading: bool,
    signing_in: bool,
    code: Option<String>,
    error: Option<&'static str>,
}

impl Board {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut board = Self::default();
        board.refresh(cx);
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            loop {
                executor.timer(Duration::from_secs(120)).await;
                if this.update(cx, |board, cx| board.refresh(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        board
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.signing_in = true;
        self.error = None;
        cx.notify();
        let (sender, receiver) = async_channel::bounded(1);
        let task = cx.background_spawn(async move { github::login(sender) });
        cx.spawn(async move |this, cx| {
            if let Ok(code) = receiver.recv().await {
                let _ = this.update(cx, |board, cx| {
                    board.code = Some(code);
                    cx.notify();
                });
            }
            let result = task.await;
            let _ = this.update(cx, |board, cx| {
                board.loading = false;
                board.signing_in = false;
                board.code = None;
                match result {
                    Ok(()) => board.refresh(cx),
                    Err(message) => board.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        cx.notify();
        let actions = self.tab == Tab::Actions;
        let task = cx.background_spawn(async move {
            let data = github::overview()?;
            let runs = actions.then(|| github::activity(&data.viewer.login));
            Ok::<_, &'static str>((data, runs))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |board, cx| {
                board.loading = false;
                match result {
                    Err(message) => board.error = Some(message),
                    Ok((data, runs)) => {
                        if board
                            .data
                            .as_ref()
                            .is_some_and(|old| old.viewer.login != data.viewer.login)
                        {
                            board.activity = None;
                        }
                        board.data = Some(data);
                        match runs {
                            Some(Ok(activity)) => board.activity = Some(activity),
                            Some(Err(message)) => board.error = Some(message),
                            None if board.tab == Tab::Actions => board.refresh(cx),
                            None => {}
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn list(&self) -> impl IntoElement + use<> {
        let mut list = div()
            .id(("list", self.tab as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_6()
            .pb_6();
        let Some(data) = &self.data else {
            return list.child(note(if self.loading {
                "GitHub wird geladen …"
            } else {
                "Melde dich an, um deine Aufgaben und Reviews zu sehen."
            }));
        };
        if self.tab == Tab::Actions {
            let Some(activity) = &self.activity else {
                return list.child(note(if self.loading {
                    "Läufe werden geladen …"
                } else {
                    "Keine Daten verfügbar."
                }));
            };
            if activity.failed_repos > 0 {
                list = list.child(note(format!(
                    "{} Repositories konnten nicht geladen werden.",
                    activity.failed_repos
                )));
            }
            if activity.runs.is_empty() && activity.failed_repos == 0 {
                list = list.child(note("Keine eigenen Läufe in den letzten Repositories."));
            }
            for run in &activity.runs {
                let date = run
                    .created_at
                    .get(..16)
                    .unwrap_or_default()
                    .replace('T', " ");
                list = list.child(row(
                    &run.html_url,
                    &run.display_title,
                    format!(
                        "{}   ·   {}   ·   {}   ·   {date} UTC",
                        run.repo,
                        run.name.as_deref().unwrap_or("Workflow"),
                        run.head_branch.as_deref().unwrap_or("–")
                    ),
                    run.conclusion.as_deref().unwrap_or(&run.status),
                ));
            }
        } else {
            let search = if self.tab == Tab::Todos {
                &data.assigned
            } else {
                &data.reviews
            };
            if search.nodes.is_empty() {
                list = list.child(note("Alles erledigt. Keine offenen Einträge."));
            }
            if search.nodes.len() < search.issue_count {
                list = list.child(note(format!(
                    "Die neuesten {} von {} Einträgen",
                    search.nodes.len(),
                    search.issue_count
                )));
            }
            let mut last = "";
            for item in &search.nodes {
                if last != item.repo() {
                    last = item.repo();
                    list = list.child(
                        div()
                            .pt_5()
                            .pb_2()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(BLUE))
                            .child(last.to_owned()),
                    );
                }
                list = list.child(row(&item.url, &item.title, item.details(), item.status()));
            }
        }
        list
    }
}

fn note(message: impl Into<gpui::SharedString>) -> impl IntoElement {
    div().py_4().text_color(rgb(MUTED)).child(message.into())
}

fn badge(status: &str) -> (&'static str, u32) {
    match status {
        "open" => ("Offen", 0x56cf85),
        "SUCCESS" | "success" => ("Erfolgreich", 0x56cf85),
        "conflict" => ("Konflikt", 0xff807b),
        "FAILURE" | "ERROR" | "failure" | "timed_out" => ("Fehlgeschlagen", 0xff807b),
        "cancelled" => ("Abgebrochen", MUTED),
        "skipped" => ("Übersprungen", MUTED),
        "in_progress" => ("Läuft", BLUE),
        "neutral" => ("Neutral", MUTED),
        "action_required" => ("Aktion nötig", 0xf6bc52),
        _ => ("Ausstehend", 0xf6bc52),
    }
}

fn row(url: &str, title: &str, detail: String, status: &str) -> impl IntoElement + use<> {
    let (label, color) = badge(status);
    let link = url.to_owned();
    div()
        .id(link.clone())
        .flex()
        .items_center()
        .gap_4()
        .px_3()
        .py_3()
        .border_b_1()
        .border_color(rgb(LINE))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(0x19191c)))
        .on_click(move |_, _, cx| {
            if link.starts_with("https://github.com/") {
                cx.open_url(&link);
            }
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().truncate().child(title.to_owned()))
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(detail),
                ),
        )
        .child(div().text_xs().text_color(rgb(color)).child(label))
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = div()
            .flex()
            .gap_2()
            .px_6()
            .pb_4()
            .border_b_1()
            .border_color(rgb(LINE));
        for (tab, name, count) in [
            (
                Tab::Todos,
                "Todos",
                self.data.as_ref().map(|d| d.assigned.issue_count),
            ),
            (
                Tab::Reviews,
                "Reviews",
                self.data.as_ref().map(|d| d.reviews.issue_count),
            ),
            (Tab::Actions, "Actions", None),
        ] {
            let selected = self.tab == tab;
            tabs = tabs.child(
                div()
                    .id(name)
                    .rounded_md()
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .bg(rgb(if selected { 0x20344e } else { 0x161619 }))
                    .text_color(rgb(if selected { BLUE } else { MUTED }))
                    .hover(|s| s.text_color(rgb(0xffffff)))
                    .child(count.map_or_else(|| name.to_owned(), |n| format!("{name}   {n}")))
                    .on_click(cx.listener(move |board, _, _, cx| {
                        if board.tab != tab {
                            board.tab = tab;
                            if tab == Tab::Actions {
                                board.refresh(cx);
                            }
                            cx.notify();
                        }
                    })),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x0d0d0f))
            .text_color(rgb(0xededed))
            .text_sm()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .p_6()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child("gitboard"),
                    )
                    .child(
                        div().flex_1().text_color(rgb(MUTED)).child(
                            self.data
                                .as_ref()
                                .map(|d| format!("@{}", d.viewer.login))
                                .unwrap_or_default(),
                        ),
                    )
                    .child(
                        div()
                            .id("refresh")
                            .cursor_pointer()
                            .rounded_md()
                            .px_3()
                            .py_1()
                            .border_1()
                            .border_color(rgb(0x39393f))
                            .hover(|s| s.bg(rgb(LINE)))
                            .child(if self.loading {
                                "Lädt …"
                            } else {
                                "Aktualisieren"
                            })
                            .on_click(cx.listener(|board, _, _, cx| board.refresh(cx))),
                    ),
            )
            .child(tabs)
            .when_some(self.error, |el, msg| {
                el.child(div().px_6().pt_4().text_color(rgb(0xffad81)).child(msg))
            })
            .when(self.data.is_none() && !self.loading, |el| {
                el.child(
                    div().px_6().pt_4().flex().child(
                        div()
                            .id("sign-in")
                            .rounded_md()
                            .bg(rgb(0x20344e))
                            .text_color(rgb(BLUE))
                            .cursor_pointer()
                            .px_4()
                            .py_2()
                            .child("Mit GitHub anmelden")
                            .on_click(cx.listener(|board, _, _, cx| board.sign_in(cx))),
                    ),
                )
            })
            .when(self.signing_in, |el| {
                let mut panel = div().p_6().flex().flex_col().gap_4();
                if let Some(code) = &self.code {
                    panel = panel
                        .child("Gib diesen Code nur auf github.com/login/device ein.")
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::BOLD)
                                .child(code.clone()),
                        )
                        .child(
                            div()
                                .id("device-login")
                                .text_color(rgb(BLUE))
                                .cursor_pointer()
                                .child("GitHub im Browser öffnen ↗")
                                .on_click(|_, _, cx| {
                                    cx.open_url("https://github.com/login/device")
                                }),
                        )
                        .child(note("Warte auf Bestätigung …"));
                } else {
                    panel = panel.child(note("Anmeldecode wird angefordert …"));
                }
                el.child(panel)
            })
            .when(!self.signing_in, |el| el.child(self.list()))
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(940.), px(720.)), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(540.), px(360.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("gitboard".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(Board::new),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
