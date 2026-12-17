use super::*;

#[derive(Clone, Copy)]
pub(super) struct Accent {
    name: &'static str,
    pub base: u32,
    pub hover: u32,
    pub light: u32,
    pub dark: u32,
}
const COLORS: [Accent; 6] = [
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
        name: "Orange",
        base: 0xff8a30,
        hover: 0xffa052,
        light: 0xffa65b,
        dark: 0x351e0c,
    },
    Accent {
        name: "Yellow",
        base: 0xffd43b,
        hover: 0xffe066,
        light: 0xffde62,
        dark: 0x302809,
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
    pub fn foreground(self) -> u32 {
        match self.name {
            "Orange" | "Yellow" => 0x251800,
            _ => 0xffffff,
        }
    }

    pub fn named(name: &str) -> Self {
        // Colors saved before the English UI keep working.
        let name = match name.trim() {
            "Grün" => "Green",
            "Blau" => "Blue",
            "Violett" => "Violet",
            "Türkis" | "Teal" => "Green",
            other => other,
        };
        COLORS
            .into_iter()
            .find(|c| c.name == name)
            .unwrap_or_default()
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Appearance,
    Dashboard,
    Notifications,
    Repositories,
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
    ring_svg(path, color)
}
fn full_ring(percent: f64, color: u32) -> gpui::Svg {
    let length = std::f64::consts::TAU * 9.5;
    let used = length * percent.clamp(0., 100.) / 100.;
    let dash = if percent >= 100. {
        String::new()
    } else {
        format!(r#"stroke-dasharray="{used} {length}""#)
    };
    ring_svg(
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9.5" transform="rotate(-90 12 12)" fill="none" stroke="black" stroke-width="3.2" {dash}/></svg>"#
        ),
        color,
    )
}
fn ring_svg(path: String, color: u32) -> gpui::Svg {
    svg()
        .absolute()
        .top_0()
        .left_0()
        .size(px(26.))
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
pub(crate) fn limit_color(used: f64, base: u32) -> u32 {
    if used >= 95. {
        RED
    } else if used >= 80. {
        GOLD
    } else {
        base
    }
}
pub(crate) fn percent(used: f64) -> String {
    format!("{:.0}%", used.clamp(0., 100.).floor())
}
fn provider_mark(id: &str) -> gpui::Svg {
    let claude = id == "claude";
    let paths = if claude {
        (0..12)
            .map(|i| {
                format!(
                    r#"<path transform="rotate({} 12 12)" d="M10.9 12 10 1.4 13 1 13 12Z"/>"#,
                    i * 30
                )
            })
            .collect::<String>()
    } else {
        (0..6).map(|i|format!(r#"<path transform="rotate({} 12 12)" d="M8.2 14.2V7.4a5.5 5.5 0 0 1 10.1-3M8.2 9.8l5.9-3.4" stroke="black" stroke-width="1.85" fill="none" stroke-linecap="round"/>"#,i*60)).collect::<String>()
    };
    svg().size(px(14.)).text_color(rgb(if claude{0xed916c}else{FG})).data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">{paths}</svg>"#).as_bytes())
}
struct UsageTooltip {
    id: &'static str,
    windows: ai::usage::Usage,
    loading: bool,
    accent: u32,
}
impl UsageTooltip {
    fn panel(self) -> Div {
        tooltip_panel()
            .w(px(288.))
            .line_height(px(18.))
            .p(px(14.))
            .gap(px(10.))
            .child(
                row().gap(px(7.)).child(provider_mark(self.id)).child(
                    label(
                        if self.id == "claude" {
                            "Claude"
                        } else {
                            "OpenAI · Codex"
                        },
                        FG,
                        14.,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                ),
            )
            .child(usage_bars(self.windows, self.loading, self.accent))
    }
}
fn usage_bars(windows: ai::usage::Usage, loading: bool, accent: u32) -> Div {
    let mut list = col().gap(px(10.));
    if windows.iter().all(Option::is_none) {
        return list.child(
            label(
                if loading {
                    "Loading usage…"
                } else {
                    "Usage unavailable. Check your CLI sign-in and connection."
                },
                MUTED,
                12.,
            )
            .whitespace_normal(),
        );
    }
    for (w, name) in windows.into_iter().zip(["5 hours", "Weekly"]) {
        let line = row().justify_between().child(label(name, FG, 13.));
        if let Some(w) = w {
            let mut section = col()
                .gap(px(4.))
                .child(line.child(label(
                    format!("{} used", percent(w.used)),
                    limit_color(w.used, FG),
                    12.,
                )))
                .child(
                    div().h(px(5.)).rounded_full().bg(rgb(CONTROL_LINE)).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(gpui::relative((w.used / 100.).clamp(0., 1.) as f32))
                            .bg(rgb(limit_color(w.used, accent))),
                    ),
                );
            if let Some(reset) = w.reset {
                let local = reset.to_zoned(jiff::tz::TimeZone::system());
                section = section.child(label(
                    format!("Resets {}", local.strftime("%a %d %b, %H:%M")),
                    MUTED,
                    12.,
                ));
            }
            list = list.child(section);
        }
    }
    list
}
#[test]
fn accent_names_and_legacy_settings() {
    assert_eq!(
        COLORS.map(|c| c.name),
        ["Green", "Blue", "Violet", "Orange", "Yellow", "Pink"]
    );
    for accent in COLORS {
        assert_eq!(Accent::named(accent.name).name, accent.name);
    }
    for old in ["Teal", "Türkis"] {
        assert_eq!(Accent::named(old).name, "Green");
    }
    let old: preferences::Preferences = serde_json::from_str("{}").unwrap();
    assert_eq!(old.theme, Theme::System);
}
#[test]
fn white_accent_contrast_and_stable_button_labels() {
    fn luminance(c: gpui::Rgba) -> f32 {
        let linear = |x: f32| {
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }
    fn contrast(a: u32, b: u32) -> f32 {
        let (x, y) = (luminance(rgb(a)), luminance(rgb(b)));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }
    set_white(true);
    for accent in COLORS {
        let ink = accent.foreground();
        assert_eq!(rgb(ink), gpui::rgb(ink));
        for fill in [accent.base, accent.hover] {
            assert!(contrast(ink, fill) >= 4.5, "{} button", accent.name);
        }
        assert!(
            contrast(accent.light, accent.dark) >= 4.5,
            "{} selection",
            accent.name
        );
    }
    set_white(false);
}
#[test]
fn usage_thresholds() {
    assert_eq!(limit_color(79.9, FG), FG);
    assert_eq!(limit_color(80., FG), GOLD);
    assert_eq!(limit_color(95., FG), RED);
    assert_eq!(percent(99.9), "99%");
}
impl Board {
    fn color_picker(&self, cx: &mut Context<Self>) -> Div {
        let mut themes = row().gap(px(8.));
        for (title, theme) in [
            ("System", Theme::System),
            ("Dark", Theme::Dark),
            ("White", Theme::White),
        ] {
            themes = themes.child(self.preference_button(
                format!("theme-{title}"),
                title,
                self.preferences.theme == theme,
                move |prefs| prefs.theme = theme,
                cx,
            ));
        }
        let mut choices = row().flex_wrap().justify_between();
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
                            .when(selected, |el| el.child(icon("check", color.foreground()))),
                    )
                    .child(label(color.name, if selected { FG } else { MUTED }, 12.))
                    .on_click(cx.listener(move |b, _, window, cx| {
                        b.accent = color;
                        pip::set_window_icon(window, color);
                        if portable::update(|file| file.accent = color.name.into()).is_err() {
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
            .child(label("Theme",FG,14.).font_weight(FontWeight::SEMIBOLD))
            .child(themes)
            .child(label("Accent color", FG, 14.).font_weight(FontWeight::SEMIBOLD))
            .child(choices)
            .child(label("Settings file", FG, 14.).font_weight(FontWeight::SEMIBOLD))
            .child(label("To transfer settings, close Gitboard on both devices and copy this file to the other installation. Only use trusted files. They include agent permissions.",MUTED,12.).whitespace_normal())
            .child(label(portable::location(), MUTED, 12.).whitespace_normal())
            .when_some(portable::path(), |el, path| {
                el.child(
                    ghost()
                        .child("Show in folder")
                        .id("settings-location")
                        .on_click(move |_, _, cx| cx.reveal_path(path)),
                )
            })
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
            (Tab::Repositories, "Repositories"),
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
            Tab::Repositories => self.repositories(cx),
            Tab::Ai => self.ai_settings(cx),
        };
        let panel = col()
            .w(px(570.))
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
    pub(crate) fn connected(&self, id: &str) -> bool {
        nodes(&self.settings["connected"]).iter().any(|v| v == id)
    }
    pub(crate) fn limits(&self, id: &str) -> ai::usage::Usage {
        self.usage
            .get(id)
            .and_then(|v| v.as_ref().ok())
            .copied()
            .unwrap_or_default()
    }
    pub(crate) fn usage_summary(&self, id: &str) -> Div {
        let mut line = row().gap(px(8.));
        for (window, name) in self.limits(id).into_iter().zip(["5h", "7d"]) {
            let Some(w) = window else { continue };
            let (amount, color) = (percent(w.used), limit_color(w.used, MUTED));
            line = line.child(label(format!("{name} {amount}"), color, 11.));
        }
        line
    }
    pub(super) fn usage_circle(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let windows = self.limits(id);
        let mut ring = row()
            .relative()
            .justify_center()
            .size(px(26.))
            .flex_none()
            .child(provider_mark(id));
        let single = windows.iter().flatten().count() == 1;
        for (i, w) in windows.into_iter().enumerate() {
            if single && w.is_none() {
                continue;
            }
            let arc = |percent, color| {
                if single {
                    full_ring(percent, color)
                } else {
                    usage_arc(i == 0, percent, color)
                }
            };
            ring = ring.child(arc(100., CONTROL_LINE));
            if let Some(w) = w
                && w.used > 0.
            {
                let base = if i == 0 { self.accent.light } else { 0x79baff };
                ring = ring.child(arc(w.used, limit_color(w.used, base)));
            }
        }
        let loading = self.usage_loading.contains(id);
        let accent = self.accent.base;
        row()
            .id(gpui::SharedString::from(format!("usage-{id}")))
            .cursor_pointer()
            .justify_center()
            .size(px(32.))
            .rounded(px(BUTTON_RADIUS))
            .hover(|s| s.bg(rgb(ACTIVE)))
            .child(ring)
            .side_tip(id, self, cx, || {
                UsageTooltip {
                    id,
                    windows,
                    loading,
                    accent,
                }
                .panel()
            })
            .on_click(cx.listener(move |b, _, _, cx| {
                b.hover_tip(id, false, cx);
                b.action("settings", cx);
                b.settings_tab = Tab::Ai;
                b.provider = id.into();
                b.settings_loaded = true;
                b.setting_request(json!({"action":"settings"}), cx);
            }))
    }
    pub(super) fn load_usage(&mut self, cx: &mut Context<Self>) {
        self.usage_request += 1;
        let seq = self.usage_request;
        self.usage_loading.clear();
        for id in ["codex", "claude"] {
            if !self.connected(id) {
                self.usage.remove(id);
                continue;
            }
            self.usage_loading.insert(id.into());
            let task = cx.background_spawn(async move { ai::usage::read(id) });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |b, cx| {
                    if seq == b.usage_request {
                        b.usage_loading.remove(id);
                        b.usage.insert(id.into(), result);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }
    fn usage_view(&self, cx: &mut Context<Self>) -> Div {
        let pending = self.usage_loading.contains(&self.provider);
        let control = ghost()
            .id("refresh-usage")
            .w(px(BUTTON_HEIGHT))
            .px_0()
            .when(pending, |el| el.child(motion::spin(icon("refresh", MUTED))))
            .when(!pending, |el| {
                el.child(icon("refresh", MUTED))
                    .on_click(cx.listener(|b, _, _, cx| b.load_usage(cx)))
            });
        col()
            .flex_none()
            .gap(px(8.))
            .child(
                row()
                    .justify_between()
                    .child(label("Subscription usage", FG, 14.).font_weight(FontWeight::SEMIBOLD))
                    .child(control),
            )
            .child(usage_bars(
                self.limits(&self.provider),
                pending,
                self.accent.base,
            ))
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
                    .when(self.connected(id), |el| el.child(self.usage_summary(id)))
                    .when(self.settings["active"] == id, |el| {
                        el.child(
                            label("Default", self.accent.light, 11.)
                                .px(px(8.))
                                .rounded_full()
                                .bg(rgb(self.accent.dark)),
                        )
                    })
                    .when(self.settings["active"] != id, |el| {
                        el.child(label(
                            if self.connected(id) {
                                "Connected"
                            } else {
                                "Not connected"
                            },
                            MUTED,
                            11.,
                        ))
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
 .child(col().flex_none().gap(px(4.)).child(label("Provider",FG,14.).font_weight(FontWeight::SEMIBOLD).line_height(px(21.))).child(label("Connect subscriptions and choose a default for new chats and AI actions.",MUTED,13.).whitespace_normal()))
 .child(choices)
 .when(self.connected(&self.provider),|el|el.child(self.usage_view(cx)))
 .child(col().flex_none().gap(px(7.)).child(label("Model",FG,13.).font_weight(FontWeight::SEMIBOLD)).child(model_field).when(!loading && !self.model.is_empty(),|el|el.child(label(self.model.clone(),MUTED,11.).line_height(px(16.)))))
 .when(!self.connected(&self.provider), |el| el
 .child(div().flex_none().text_size(px(META)).line_height(px(19.)).text_color(rgb(MUTED)).child(format!("Gitboard uses your local {service} sign-in. AI actions send relevant drafts, filtered changes or log excerpts to the provider. Filters can miss secrets. Your subscription's usage limits apply.")))
 .child(button(if claude{"Sign in with Claude"}else{"Sign in with ChatGPT"}).id("login").when(pending,|el|el.tab_stop(false).opacity(0.45).cursor_default()).when(!pending,|el|el.cursor_pointer().hover(|s|s.bg(rgb(LINE))).on_click(cx.listener(|b,_,_,cx|b.setting_request(json!({"action":"login","provider":b.provider}),cx))))));
        if self.connected(&self.provider) {
            let mut manage = row().flex_wrap().gap(px(8.));
            if self.settings["active"] != self.provider {
                manage = manage.child(button("Make default").id("default-provider").when(
                    !pending,
                    |el| {
                        el.on_click(cx.listener(|b, _, _, cx| {
                            b.setting_request(json!({"action":"default","provider":b.provider}), cx)
                        }))
                    },
                ));
            }
            manage = manage.child(
                ghost()
                    .child("Disconnect")
                    .text_color(rgb(RED))
                    .id("disconnect-provider")
                    .when(!pending, |el| {
                        el.on_click(cx.listener(|b, _, _, cx| {
                            b.setting_request(
                                json!({"action":"disconnect","provider":b.provider}),
                                cx,
                            )
                        }))
                    }),
            );
            body=body.child(manage).child(label("Disconnecting leaves the CLI signed in. If you disconnect the default, the remaining provider becomes the default.",MUTED,12.).whitespace_normal());
        }
        body = body.child(col().flex_none().gap(px(4.))
            .child(preferences::pref_row("Full access by default in Agent mode")
                .child(self.preference_toggle("agent-full-access".into(), self.preferences.agent_full_access,
                    |p| p.agent_full_access = !p.agent_full_access, cx)))
            .child(label("Applies to all chats and providers. Agents can run commands outside the worktree, access credentials and the network, and publish Git changes. The chat shield is hidden while enabled.", MUTED, 12.).whitespace_normal()));
        if let Some(e) = self.error {
            body = body.child(div().text_size(px(13.)).text_color(rgb(RED)).child(e))
        }
        let title = if self.saved {
            "Saved ✓"
        } else if !self.connected(&self.provider) {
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
