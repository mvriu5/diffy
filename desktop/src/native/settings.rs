use super::*;

#[derive(Clone, Copy)]
pub(super) struct Accent {
    name: &'static str,
    pub base: u32,
    pub hover: u32,
    pub light: u32,
    pub dark: u32,
}
const COLORS: [Accent; 5] = [
    Accent {
        name: "Green",
        base: 0x238636,
        hover: 0x258f40,
        light: GREEN,
        dark: 0x142718,
    },
    Accent {
        name: "Blue",
        base: 0x1b62c5,
        hover: 0x2471d6,
        light: 0x65aaff,
        dark: 0x11223a,
    },
    Accent {
        name: "Violet",
        base: 0x7042c4,
        hover: 0x8054d1,
        light: 0xb394ff,
        dark: 0x271c39,
    },
    Accent {
        name: "Teal",
        base: 0x007773,
        hover: 0x008580,
        light: 0x46d5ca,
        dark: 0x102b2a,
    },
    Accent {
        name: "Pink",
        base: 0xb32971,
        hover: 0xc2387d,
        light: 0xff83bc,
        dark: 0x341828,
    },
];
impl Default for Accent {
    fn default() -> Self {
        COLORS[0]
    }
}
impl Accent {
    fn path() -> Option<std::path::PathBuf> {
        Some(dirs::config_dir()?.join("Gitboard/primary-color"))
    }
    pub fn load() -> Self {
        Self::path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|name| {
                // Colors saved before the English UI keep working.
                let name = match name.trim() {
                    "Grün" => "Green",
                    "Blau" => "Blue",
                    "Violett" => "Violet",
                    "Türkis" => "Teal",
                    other => other,
                }
                .to_owned();
                COLORS.into_iter().find(|c| c.name == name)
            })
            .unwrap_or_default()
    }
    fn save(self) -> std::io::Result<()> {
        let path =
            Self::path().ok_or_else(|| std::io::Error::other("Configuration folder is missing"))?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, self.name)
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Appearance,
    Dashboard,
    Notifications,
    Ai,
}

// Both tracks start at the bottom with a small gap at each end.
fn arc_point(left: bool, percent: f64) -> (f64, f64) {
    const GAP: f64 = 0.11;
    let angle = GAP + (std::f64::consts::PI - 2. * GAP) * percent.clamp(0., 100.) / 100.;
    let dx = 9.5 * angle.sin();
    (
        if left { 12. - dx } else { 12. + dx },
        12. + 9.5 * angle.cos(),
    )
}
fn usage_arc(left: bool, percent: f64, color: u32) -> gpui::Svg {
    let (x, y) = arc_point(left, 0.);
    let (end_x, end_y) = arc_point(left, percent);
    let sweep = u8::from(left);
    let path = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="3.2" d="M{x:.3} {y:.3} A9.5 9.5 0 0 {sweep} {end_x:.3} {end_y:.3}"/></svg>"#
    );
    svg()
        .absolute()
        .top_0()
        .left_0()
        .size(px(22.))
        .text_color(rgb(color))
        .data(path.as_bytes())
}
#[test]
fn usage_arcs_follow_opposite_sides_of_the_ring() {
    for left in [true, false] {
        assert!(arc_point(left, 0.).1 > 21.);
        assert!(arc_point(left, 100.).1 < 3.);
        let (x, y) = arc_point(left, 50.);
        assert!((y - 12.).abs() < 1e-8);
        assert_eq!(x, if left { 2.5 } else { 21.5 });
    }
}
impl Board {
    fn color_picker(&self, cx: &mut Context<Self>) -> Div {
        let mut choices = row().justify_between();
        for (i, color) in COLORS.into_iter().enumerate() {
            let selected = self.accent.name == color.name;
            choices = choices.child(
                col()
                    .id(("accent", i))
                    .gap(px(5.))
                    .items_center()
                    .w(px(60.))
                    .cursor_pointer()
                    .child(
                        row()
                            .size(px(30.))
                            .rounded_full()
                            .bg(rgb(color.base))
                            .justify_center()
                            .border_2()
                            .border_color(rgb(if selected { FG } else { color.base }))
                            .when(selected, |el| el.child(icon("check", FG))),
                    )
                    .child(label(color.name, if selected { FG } else { MUTED }, 12.))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.accent = color;
                        if color.save().is_err() {
                            b.error = Some("Could not save the color.")
                        }
                        cx.notify()
                    })),
            );
        }
        col()
            .flex_none()
            .gap(px(GROUP_GAP))
            .p(px(24.))
            .child(label("Accent color", FG, 14.).font_weight(FontWeight::SEMIBOLD))
            .child(choices)
            .child(
                label("Images", FG, 14.)
                    .font_weight(FontWeight::SEMIBOLD)
                    .mt(px(6.)),
            )
            .child(
                preferences::pref_row("Load GitHub images").child(self.preference_toggle(
                    "gh-images".into(),
                    self.preferences.github_images,
                    |p| p.github_images = !p.github_images,
                    cx,
                )),
            )
            .child(
                preferences::pref_row("Load external images").child(self.preference_toggle(
                    "external-images".into(),
                    self.preferences.external_images,
                    |p| p.external_images = !p.external_images,
                    cx,
                )),
            )
            .child(
                label(
                    "External hosts can see your IP address when images load.",
                    MUTED,
                    12.,
                )
                .whitespace_normal(),
            )
            .child(
                preferences::pref_row("Play animated GIFs").child(self.preference_toggle(
                    "animate-gifs".into(),
                    self.preferences.animate_gifs,
                    |p| p.animate_gifs = !p.animate_gifs,
                    cx,
                )),
            )
            .child(self.cache_control(cx))
    }

    pub(super) fn settings_drawer(&self, cx: &mut Context<Self>) -> Div {
        let heading = row()
            .flex_none()
            .h(px(61.))
            .border_b_1()
            .border_color(rgb(LINE))
            .pl(px(24.))
            .pr(px(16.))
            .justify_between()
            .child(heading("Settings"))
            .child(
                dismiss()
                    .id("dismiss")
                    .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
            );
        let mut tabs = row()
            .flex_none()
            .px(px(24.))
            .h(px(ROW_HEIGHT))
            .gap(px(INSET))
            .border_b_1()
            .border_color(rgb(LINE));
        for (tab, name) in [
            (Tab::Appearance, "Appearance"),
            (Tab::Dashboard, "Dashboard"),
            (Tab::Notifications, "Notifications"),
            (Tab::Ai, "AI"),
        ] {
            let active = self.settings_tab == tab;
            tabs = tabs.child(
                row()
                    .id(("settings-tab", tab as usize))
                    .h_full()
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(rgb(if active { FG } else { BG }))
                    .child(motion::tab_label(
                        label(name, if active { FG } else { MUTED }, CONTROL)
                            .font_weight(FontWeight::MEDIUM)
                            .hover(|s| s.text_color(rgb(FG))),
                        active,
                    ))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.options_open = false;
                        b.settings_tab = tab;
                        if tab == Tab::Ai && !b.settings_loaded {
                            b.settings_loaded = true;
                            b.setting_request(json!({"action":"settings"}), cx);
                        }
                        cx.notify()
                    })),
            );
        }
        let content = match self.settings_tab {
            Tab::Appearance => col().min_h_0().flex_1().child(
                col()
                    .id("appearance-body")
                    .overflow_y_scroll()
                    .min_h_0()
                    .child(self.color_picker(cx)),
            ),
            Tab::Dashboard => self.dashboard_settings(cx),
            Tab::Notifications => self.notification_settings(cx),
            Tab::Ai => self.ai_settings(cx),
        };
        let panel = col()
            .w(px(460.))
            .max_w_full()
            .h_full()
            .bg(rgb(BG))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(heading)
            .child(tabs)
            .child(content);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .child(motion::drawer(panel))
            .child(
                div()
                    .flex_1()
                    .id("outside-settings")
                    .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
            )
    }

    pub(super) fn init_usage(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_spawn(async {
            ai::handle(r#"{"action":"settings"}"#)
                .ok()
                .and_then(|s| serde_json::from_str::<V>(&s).ok())
        });
        cx.spawn(async move |this, cx| {
            let settings = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.usage_request == 0
                    && let Some(s) = settings
                {
                    b.settings = s;
                    b.load_usage(cx);
                    cx.notify();
                }
            });
        })
        .detach()
    }
    pub(super) fn usage_circle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let windows = self
            .usage
            .as_ref()
            .and_then(|v| v.as_ref().ok())
            .copied()
            .unwrap_or_default();
        let mut ring = div().relative().size(px(22.)).flex_none();
        let mut tips = vec![];
        for (i, w) in windows.into_iter().enumerate() {
            let name = if i == 0 { "5h" } else { "Weekly" };
            let used = w.map(|w| w.used.clamp(0., 100.));
            tips.push(format!(
                "{name}  {}",
                used.map_or_else(|| "—".into(), |v| format!("{v:.0}%"))
            ));
            let amount = used.unwrap_or(0.);
            let color = if amount >= 90. {
                GOLD
            } else if i == 0 {
                self.accent.light
            } else {
                0x79baff
            };
            ring = ring.child(usage_arc(i == 0, 100., CONTROL_LINE));
            if amount > 0. {
                ring = ring.child(usage_arc(i == 0, amount, color));
            }
        }
        let title = match self.settings["active"].as_str() {
            Some("claude") => "Claude usage",
            Some("codex") => "Codex usage",
            _ => "AI usage",
        };
        let info = if self.usage_loading && self.usage.is_none() {
            "Loading limits …".to_owned()
        } else {
            tips.join("    ·    ")
        };
        row()
            .id("usage-circle")
            .cursor_pointer()
            .justify_center()
            .size(px(32.))
            .rounded(px(BUTTON_RADIUS))
            .hover(|s| s.bg(rgb(ACTIVE)))
            .child(ring)
            .tooltip(move |_, cx| cx.new(|_| ReviewTip(title.into(), info.clone(), FG)).into())
            .on_click(cx.listener(|b, _, _, cx| {
                b.action("settings", cx);
                b.settings_tab = Tab::Ai;
                b.settings_loaded = true;
                b.setting_request(json!({"action":"settings"}), cx);
            }))
    }
    pub(super) fn load_usage(&mut self, cx: &mut Context<Self>) {
        self.usage_request += 1;
        let seq = self.usage_request;
        if self.settings["active"].is_null() {
            self.usage = None;
        }
        self.usage_loading = false;
        let Some(active) = self.settings["active"].as_str().map(str::to_owned) else {
            return;
        };
        self.usage_loading = true;
        cx.notify();
        let task = cx.background_spawn(async move { ai::usage::read(&active) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if seq == b.usage_request {
                    b.usage_loading = false;
                    b.usage = Some(result);
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn usage_view(&self, cx: &mut Context<Self>) -> Div {
        let control = ghost()
            .id("refresh-usage")
            .w(px(BUTTON_HEIGHT))
            .px_0()
            .justify_center()
            .when(self.usage_loading, |el| {
                el.child(motion::spin(icon("refresh", MUTED)))
            })
            .when(!self.usage_loading, |el| {
                el.child(icon("refresh", MUTED))
                    .on_click(cx.listener(|b, _, _, cx| b.load_usage(cx)))
            });
        let mut area = col().flex_none().gap(px(9.)).child(
            row()
                .justify_between()
                .child(label("Subscription usage", FG, 14.).font_weight(FontWeight::SEMIBOLD))
                .child(control),
        );
        let windows = match &self.usage {
            None => return area.child(label("Loading limits …", MUTED, 12.)),
            Some(Err(e)) => return area.child(label(*e, MUTED, 12.).whitespace_normal()),
            Some(Ok(v)) => v,
        };
        for (window, title) in windows.iter().zip(["5 hours", "Weekly"]) {
            let mut line = row().gap(px(8.)).child(label(title, FG, 13.));
            if let Some(w) = window {
                if let Some(reset) = w.reset {
                    let local = reset.to_zoned(jiff::tz::TimeZone::system());
                    line = line.child(label(
                        format!("Resets {}", local.strftime("%a %d %b, %H:%M")),
                        MUTED,
                        12.,
                    ));
                }
                area = area
                    .child(line.child(div().flex_1()).child(label(
                        format!("{:.0}% used", w.used),
                        FG,
                        12.,
                    )))
                    .child(
                        div().h(px(5.)).rounded_full().bg(rgb(LINE)).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(gpui::relative((w.used / 100.).clamp(0., 1.) as f32))
                                .bg(rgb(if w.used >= 90. {
                                    GOLD
                                } else {
                                    self.accent.base
                                })),
                        ),
                    );
            } else {
                area = area.child(line.child(label("Unavailable", MUTED, 12.)));
            }
        }
        area
    }
    fn ai_settings(&self, cx: &mut Context<Self>) -> Div {
        let pending = self.settings_pending;
        let claude = self.provider == "claude";
        let service = if claude { "Claude Code" } else { "Codex" };
        let mut choices = card()
            .border_color(rgb(CONTROL_LINE))
            .rounded(px(CARD_RADIUS));
        for (id, title, agent) in [
            ("codex", "ChatGPT", "Codex"),
            ("claude", "Claude", "Claude Code"),
        ] {
            let selected = self.provider == id;
            choices = choices.child(
                row()
                    .id(id)
                    .h(px(62.))
                    .px(px(INSET))
                    .gap(px(GROUP_GAP))
                    .when(id == "claude", |el| el.border_t_1().border_color(rgb(LINE)))
                    .when(selected, |el| el.bg(rgb(self.accent.dark)))
                    .child(radio(self.accent, selected))
                    .child(
                        col()
                            .child(label(title, FG, 13.).font_weight(FontWeight::SEMIBOLD))
                            .child(label(format!("Via {agent}"), MUTED, 12.).line_height(px(18.))),
                    )
                    .child(div().flex_1())
                    .when(self.settings["active"] == id, |el| {
                        el.child(
                            label("Active", self.accent.light, 11.)
                                .px(px(8.))
                                .rounded_full()
                                .bg(rgb(self.accent.dark)),
                        )
                    })
                    .when(!pending, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(rgb(HOVER)))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                if b.provider != id {
                                    b.provider = id.into();
                                    b.saved = false;
                                    b.options_open = false;
                                    b.select_model(cx);
                                    cx.notify()
                                }
                            }))
                    }),
            );
        }
        let options = nodes(&self.settings["options"][&self.provider]);
        let fallback = format!("{service} default");
        let current = options
            .iter()
            .find(|v| v["id"] == self.model)
            .map(|v| text(v, "label"))
            .unwrap_or(if self.model.is_empty() {
                &fallback
            } else {
                &self.model
            });
        let loading = pending && self.settings["options"][&self.provider].is_null();
        let model = select_box("model", self.options_open, pending)
            .flex_none()
            .when(loading, |el| el.child(motion::loading(bone(175., 10.))))
            .when(!loading, |el| {
                el.child(
                    label(current.to_owned(), FG, 13.)
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD),
                )
            })
            .child(div().flex_1())
            .child(motion::dropdown(self.options_open))
            .when(!pending, |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.options_open = !b.options_open;
                        b.models_scroll.set_offset(Default::default());
                        cx.notify()
                    }))
            });
        let mut model_field = col().flex_none().child(model);
        if self.options_open {
            let mut list = col()
                .id("choices")
                .track_scroll(&self.models_scroll)
                .max_h(px(280.))
                .overflow_y_scroll()
                .p(px(4.))
                .pr(px(16.))
                .border_1()
                .border_color(rgb(CONTROL_LINE))
                .rounded(px(BUTTON_RADIUS))
                .bg(rgb(BG))
                .shadow_lg()
                .occlude();
            for (idx, v) in std::iter::once(&V::Null).chain(options).enumerate() {
                let key = text(v, "id").to_owned();
                let active = key == self.model;
                list = list.child(
                    row()
                        .id(("option", idx))
                        .flex_none()
                        .h(px(32.))
                        .px(px(8.))
                        .rounded(px(SMALL_RADIUS))
                        .justify_between()
                        .cursor_pointer()
                        .when(active, |el| el.bg(rgb(HOVER)))
                        .hover(|s| s.bg(rgb(LINE)))
                        .child(label(
                            v["label"].as_str().unwrap_or(&fallback).to_owned(),
                            FG,
                            13.,
                        ))
                        .when(active, |el| el.child(label("✓", self.accent.light, 13.)))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.saved = false;
                            b.model = key.clone();
                            b.options_open = false;
                            cx.notify()
                        })),
                );
            }
            model_field =
                model_field.child(floating(div().relative().w(px(364.)).child(list).child(
                    workspace::scroll_track(&self.models_scroll, false, "model-scroll", cx),
                )));
        }
        let mut body=col().id("settings-body").overflow_y_scroll().min_h_0().flex_1().p(px(24.)).gap(px(18.))
 .child(col().flex_none().gap(px(4.)).child(label("Provider",FG,14.).font_weight(FontWeight::SEMIBOLD).line_height(px(21.))).child(label("Which subscription should Gitboard use?",MUTED,13.)))
 .child(choices)
 .when(self.settings["active"]==self.provider,|el|el.child(self.usage_view(cx)))
 .child(col().flex_none().gap(px(7.)).child(label("Model",FG,13.).font_weight(FontWeight::SEMIBOLD)).child(model_field).when(!loading && !self.model.is_empty(),|el|el.child(label(self.model.clone(),MUTED,11.).line_height(px(16.)))))
 .child(div().flex_none().text_size(px(META)).line_height(px(19.)).text_color(rgb(MUTED)).child(format!("Gitboard uses your local {service} sign-in. AI actions send relevant drafts, filtered changes or log excerpts to the provider. Filters can miss secrets. Your subscription's usage limits apply.")))
 .child(button(if claude{"Sign in with Claude"}else{"Sign in with ChatGPT"}).id("login").when(pending,|el|el.tab_stop(false).opacity(0.45).cursor_default()).when(!pending,|el|el.cursor_pointer().hover(|s|s.bg(rgb(LINE))).on_click(cx.listener(|b,_,_,cx|b.setting_request(json!({"action":"login","provider":b.provider}),cx)))));
        if let Some(e) = self.error {
            body = body.child(div().text_size(px(13.)).text_color(rgb(RED)).child(e))
        }
        let title = if self.saved {
            "Saved ✓"
        } else if self.settings["active"] != self.provider {
            "Check and enable"
        } else if text(&self.settings["models"], &self.provider) != self.model {
            "Save model"
        } else {
            "Check connection"
        };
        let footer = div()
            .flex_none()
            .border_t_1()
            .border_color(rgb(LINE))
            .px(px(24.))
            .py(px(16.))
            .child(
                submit(title, self.accent, pending)
                    .id("save")
                    .when(!pending, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(rgb(self.accent.hover)))
                            .on_click(cx.listener(|b, _, _, cx| {
                                b.setting_request(
                                    json!({"action":"save","provider":b.provider,"model":b.model}),
                                    cx,
                                )
                            }))
                    }),
            );

        col().flex_1().min_h_0().child(body).child(footer)
    }
}
