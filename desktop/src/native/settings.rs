use super::*;
use gpui::{Animation, AnimationExt};
use std::time::Duration;

pub(super) fn group() -> Div {
    col()
        .flex_none()
        .gap(px(10.))
        .p(px(15.))
        .rounded(px(CARD_RADIUS))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(SURFACE))
}

fn caption(title: &'static str) -> Div {
    label(title, FG, 14.).font_weight(FontWeight::SEMIBOLD)
}

fn hint(text: impl Into<gpui::SharedString>) -> Div {
    label(text, MUTED, 12.)
        .line_height(px(18.))
        .whitespace_normal()
}

fn reveal(view: Div, key: (&'static str, usize), reduce: bool) -> gpui::AnyElement {
    if reduce {
        return view.into_any_element();
    }
    view.with_animation(
        key,
        Animation::new(Duration::from_millis(220)).with_easing(|t| 1. - (1. - t).powi(3)),
        |el, t| {
            el.relative()
                .top(px(7. * (1. - t)))
                .opacity(0.35 + 0.65 * t)
        },
    )
    .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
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
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Appearance,
    Dashboard,
    Notifications,
    Repositories,
    Ai,
}

impl Tab {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Dashboard => "Dashboard",
            Self::Notifications => "Notifications",
            Self::Repositories => "Repositories",
            Self::Ai => "AI",
        }
    }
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
    if used > 0. && used < 1. {
        return "<1%".into();
    }
    format!("{:.0}%", used.clamp(0., 100.).floor())
}
pub(super) fn provider_mark(id: &str) -> gpui::Svg {
    let claude = id == "claude";
    let paths = if id == "grok" {
        r#"<path d="M20 3 4 21M19 11a7.5 7.5 0 1 1-6-6" fill="none" stroke="black" stroke-width="2.4" stroke-linecap="round"/>"#.to_string()
    } else if claude {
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
                        if self.id == "grok" {
                            "Grok Build"
                        } else if self.id == "claude" {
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
            .child(usage_grids(self.windows, self.loading, self.accent, false))
    }
}
// A diagonal wave catches each occupied cell once, then settles at full size.
fn cell_wave(index: usize, t: f32) -> (f32, f32) {
    let diagonal = (index % 10 + index / 10) as f32;
    let phase = ((t - diagonal * 0.035) / 0.36).clamp(0., 1.);
    let light = (phase / 0.35).min((1. - phase) / 0.65);
    (1. - (1. - phase).powi(3), light)
}

fn usage_grid(name: &'static str, used: f64, accent: u32, delay: u64) -> impl IntoElement {
    let count = used.clamp(0., 100.) as usize;
    let color = limit_color(used, accent);
    let duration = 560 + delay;
    div().size(px(58.)).flex_none().with_animation(
        (name, count),
        Animation::new(Duration::from_millis(duration)),
        move |el, progress| {
            let t = (progress * duration as f32 - delay as f32) / 560.;
            el.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let empty = rgb(CONTROL_LINE);
                        for i in 0..100 {
                            let (fill, light) = if i < count { cell_wave(i, t) } else { (0., 0.) };
                            let side = if i < count {
                                2.5 + 1.5 * fill + light
                            } else {
                                4.
                            };
                            let x = (i % 10) as f32 * 6. + (4. - side) / 2.;
                            let y = (i / 10) as f32 * 6. + (4. - side) / 2.;
                            let rect = Bounds::new(
                                bounds.origin + gpui::point(px(x), px(y)),
                                size(px(side), px(side)),
                            );
                            let ink = if i < count {
                                motion::blend(CONTROL_LINE, color, fill)
                                    .blend(tinted(FG, (light * light * 92.) as u8))
                            } else {
                                empty
                            };
                            if light > 0. {
                                window.paint_quad(
                                    gpui::fill(
                                        rect.dilate(px(1.5)),
                                        tinted(color, (light * 46.) as u8),
                                    )
                                    .corner_radii(px(3.)),
                                );
                            }
                            window.paint_quad(gpui::fill(rect, ink).corner_radii(px(1.)));
                        }
                    },
                )
                .size_full(),
            )
        },
    )
}

fn usage_grids(windows: ai::usage::Usage, loading: bool, accent: u32, horizontal: bool) -> Div {
    let mut list = if horizontal {
        div().flex().gap(px(20.))
    } else {
        col().gap(px(10.))
    };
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
    let mut delay = 0;
    for (w, name) in windows.into_iter().zip(["5 hours", "Weekly"]) {
        if let Some(w) = w {
            let mut details = col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(label(name, FG, 13.).font_weight(FontWeight::SEMIBOLD));
            if let Some(reset) = w.reset {
                let local = reset.to_zoned(jiff::tz::TimeZone::system());
                details = details.child(hint(format!(
                    "Resets {}",
                    local.strftime(if horizontal {
                        "%a %d %b, %H:%M"
                    } else {
                        "%a, %H:%M"
                    })
                )));
            }
            if !horizontal && delay > 0 {
                list = list.child(div().h(px(1.)).bg(rgb(LINE)));
            }
            let section = row()
                .gap(px(10.))
                .when(horizontal, |el| el.flex_1().min_w_0())
                .child(usage_grid(name, w.used, accent, delay))
                .child(details)
                .child(
                    col()
                        .items_end()
                        .flex_none()
                        .child(
                            label(percent(w.used), limit_color(w.used, FG), 20.)
                                .line_height(px(24.))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(label("used", MUTED, 12.)),
                );
            list = list.child(section);
            delay = 85;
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
fn usage_wave_is_staggered_and_settles() {
    assert_eq!(cell_wave(0, 0.), (0., 0.));
    assert!(cell_wave(0, 0.12).1 > 0.9);
    assert_eq!(cell_wave(9, 0.12), (0., 0.));
    assert_eq!(cell_wave(1, 0.2), cell_wave(10, 0.2));
    for index in 0..100 {
        assert_eq!(cell_wave(index, 1.), (1., 0.));
    }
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
        let mut themes = row().gap(px(10.));
        for (title, theme) in [
            ("System", Theme::System),
            ("Dark", Theme::Dark),
            ("White", Theme::White),
        ] {
            let selected = self.preferences.theme == theme;
            let mut preview = row().h(px(58.)).overflow_hidden().rounded(px(5.));
            for light in [false, true] {
                if theme != Theme::System && light != (theme == Theme::White) {
                    continue;
                }
                let (base, rail, ink) = if light {
                    (0xfafafa, 0xe6e6e6, 0xbababa)
                } else {
                    (0x131313, 0x262626, 0x555555)
                };
                let mut lines = col().flex_1().gap(px(6.)).p(px(10.)).bg(gpui::rgb(base));
                for (n, width) in [0.65, 0.92, 0.76, 0.48].into_iter().enumerate() {
                    lines =
                        lines.child(div().rounded_full().h(px(4.)).w(gpui::relative(width)).bg(
                            if n == 0 {
                                rgb(self.accent.base)
                            } else {
                                gpui::rgb(ink)
                            },
                        ));
                }
                preview = preview.child(
                    row()
                        .flex_1()
                        .h_full()
                        .child(div().h_full().w(px(14.)).bg(gpui::rgb(rail)))
                        .child(lines.h_full()),
                );
            }
            themes = themes.child(
                col()
                    .id(title)
                    .flex_1()
                    .gap(px(7.))
                    .p(px(6.))
                    .border_1()
                    .rounded(px(CARD_RADIUS))
                    .cursor_pointer()
                    .border_color(rgb(if selected { self.accent.base } else { LINE }))
                    .bg(rgb(if selected { self.accent.dark } else { SURFACE }))
                    .hover(|el| el.border_color(rgb(MUTED)))
                    .child(preview)
                    .child(
                        row()
                            .px(px(4.))
                            .justify_between()
                            .child(label(title, FG, 13.))
                            .child(radio(self.accent, selected)),
                    )
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.apply_preference(|prefs| prefs.theme = theme, cx)
                    })),
            );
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
                            .when(selected, |el| el.child(motion::check(color.foreground()))),
                    )
                    .child(label(color.name, if selected { FG } else { MUTED }, 12.))
                    .on_click(cx.listener(move |b, _, window, cx| {
                        b.life.wave =
                            Some((std::time::Instant::now(), b.accent, window.mouse_position()));
                        b.accent = color;
                        pip::set_window_icon(window, color);
                        if portable::update(|file| file.accent = color.name.into()).is_err() {
                            b.error = Some("Could not save the color.")
                        }
                        cx.notify()
                    })),
            );
        }
        let images = group()
            .child(caption("Images"))
            .child(self.setting(
                "gh-images",
                preferences::pref_row("Load GitHub images").child(self.preference_toggle(
                    "gh-images".into(),
                    self.preferences.github_images,
                    |p| p.github_images = !p.github_images,
                    cx,
                )),
                cx,
            ))
            .child(
                self.setting(
                    "external-images",
                    col()
                        .child(preferences::pref_row("Load external images").child(
                            self.preference_toggle(
                                "external-images".into(),
                                self.preferences.external_images,
                                |p| p.external_images = !p.external_images,
                                cx,
                            ),
                        ))
                        .child(hint(
                            "External hosts can see your IP address when images load.",
                        )),
                    cx,
                ),
            )
            .child(self.setting(
                "animate-gifs",
                preferences::pref_row("Play animated GIFs").child(self.preference_toggle(
                    "animate-gifs".into(),
                    self.preferences.animate_gifs,
                    |p| p.animate_gifs = !p.animate_gifs,
                    cx,
                )),
                cx,
            ))
            .child(
                self.setting("image-cache", self.cache_control(cx), cx)
                    .pt(px(9.))
                    .border_t_1()
                    .border_color(rgb(LINE)),
            );
        let file=group().child(row().justify_between().child(caption("Settings file"))
            .when_some(portable::path(), |el,path|el.child(button("Show in folder").id("settings-location")
                .on_click(move |_,_,cx|cx.reveal_path(path)))))
            .child(hint(portable::location()))
            .child(hint("To move settings, close Diffy on both devices and copy this file to the other installation. Only use trusted files. They include agent permissions."));
        col()
            .flex_none()
            .p(px(22.))
            .gap(px(16.))
            .child(self.setting(
                "theme",
                col().gap(px(10.)).child(heading("Theme")).child(themes),
                cx,
            ))
            .child(self.setting(
                "accent",
                group().child(caption("Accent color")).child(choices),
                cx,
            ))
            .child(self.update_settings(cx))
            .child(images)
            .child(self.setting("settings-file", file, cx))
    }

    pub(super) fn settings_drawer(&self, width: gpui::Pixels, cx: &mut Context<Self>) -> Div {
        let wide = width >= px(760.);
        let header = row()
            .flex_none()
            .h(px(56.))
            .px(px(18.))
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(sidebar_icon("settings", MUTED))
            .child(heading("Settings"))
            .child(div().flex_1())
            .child(self.settings_search_box())
            .child(
                dismiss()
                    .id("dismiss")
                    .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
            );
        let mut tabs = if wide {
            col()
                .w(px(168.))
                .h_full()
                .p(px(10.))
                .pt(px(18.))
                .gap(px(4.))
                .border_r_1()
        } else {
            row().justify_between().px(px(10.)).h(px(49.)).border_b_1()
        }
        .flex_none()
        .border_color(rgb(LINE))
        .bg(rgb(SURFACE));
        let searching = self.settings_search.active();
        for (tab, symbol) in [
            (Tab::Appearance, "appearance"),
            (Tab::Dashboard, "home"),
            (Tab::Notifications, "bell"),
            (Tab::Repositories, "repo"),
            (Tab::Ai, "spark"),
        ] {
            let name = tab.title();
            let active = !searching && self.settings_tab == tab;
            let ink = if active { self.accent.light } else { MUTED };
            tabs = tabs.child(
                row()
                    .id(("settings-tab", tab as usize))
                    .h(px(35.))
                    .flex_none()
                    .gap(px(9.))
                    .px(px(if wide { 11. } else { 8. }))
                    .rounded(px(BUTTON_RADIUS))
                    .cursor_pointer()
                    .when(active, |el| el.bg(rgb(self.accent.dark)))
                    .when(!active, |el| el.hover(|s| s.bg(rgb(HOVER))))
                    .when(wide || tab == Tab::Ai, |el| {
                        el.child(
                            if symbol == "home" {
                                sidebar_icon(symbol, ink)
                            } else {
                                icon(symbol, ink)
                            }
                            .size(px(15.)),
                        )
                    })
                    .child(motion::tab_label(
                        label(name, if active { ink } else { FG }, 13.)
                            .font_weight(FontWeight::MEDIUM),
                        active,
                    ))
                    .on_click(cx.listener(move |b, _, _, cx| b.show_settings_tab(tab, cx))),
            );
        }
        let content = match self.settings_tab {
            _ if searching => self.settings_results(cx),
            Tab::Appearance => col().min_h_0().flex_1().child(
                col()
                    .id("appearance-body")
                    .track_scroll(&self.settings_search.scroll)
                    .overflow_y_scroll()
                    .min_h_0()
                    .child(self.color_picker(cx)),
            ),
            Tab::Dashboard => self.dashboard_settings(cx),
            Tab::Notifications => self.notification_settings(cx),
            Tab::Repositories => self.repositories(cx),
            Tab::Ai => self.ai_settings(cx),
        };
        let layout = if wide { div().flex() } else { col() };
        let panel = col()
            .w(px(if wide { 752. } else { 584. }))
            .max_w_full()
            .h_full()
            .bg(rgb(BG))
            .border_r_1()
            .border_color(rgb(LINE))
            .shadow_lg()
            .child(header)
            .child(layout.flex_1().min_h_0().child(tabs).child(reveal(
                col().min_w_0().min_h_0().flex_1().child(content),
                (
                    "settings-page",
                    if searching {
                        5
                    } else {
                        self.settings_tab as usize
                    },
                ),
                cx.reduce_motion(),
            )));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .child(if cx.reduce_motion() {
                panel.into_any_element()
            } else {
                motion::drawer(panel).into_any_element()
            })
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
        for id in ["codex", "claude", "grok"] {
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
            .child(Refresh::new(pending))
            .when(!pending, |el| {
                el.on_click(cx.listener(|b, _, _, cx| b.load_usage(cx)))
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
            .child(usage_grids(
                self.limits(&self.provider),
                pending,
                self.accent.base,
                true,
            ))
    }
    fn provider_choices(&self, cx: &mut Context<Self>) -> Div {
        let mut choices = row().flex_none().gap(px(12.));
        for (id, title, agent) in [
            ("codex", "ChatGPT", "Codex"),
            ("claude", "Claude", "Claude Code"),
            ("grok", "Grok", "Grok Build"),
        ] {
            let selected = self.provider == id;
            let connected = self.connected(id);
            let default = self.settings["active"] == id;
            let accent = self.accent;
            let status = if connected {
                "Connected"
            } else if self.settings_pending && self.settings["connected"].is_null() {
                "Checking…"
            } else {
                "Not connected"
            };
            let tile = col()
                .id(id)
                .min_w_0()
                .flex_1()
                .gap(px(6.))
                .p(px(12.))
                .rounded(px(CARD_RADIUS))
                .border_1()
                .border_color(rgb(if selected { accent.base } else { CONTROL_LINE }))
                .bg(rgb(if selected { accent.dark } else { SURFACE }))
                .child(
                    row()
                        .gap(px(10.))
                        .child(provider_mark(id).size(px(26.)).flex_none())
                        .child(col().flex_1().child(caption(title)).child(hint(agent)))
                        .child(radio(accent, selected).flex_none()),
                )
                .child(signal(id, selected, accent, cx.reduce_motion()))
                .child(
                    row()
                        .gap(px(6.))
                        .h(px(20.))
                        .child(dot(if connected { GREEN } else { DIM }))
                        .child(label(status, if selected { FG } else { MUTED }, 12.))
                        .child(div().flex_1())
                        .when(default, |el| {
                            el.child(
                                label("Default", accent.light, 11.)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .px(px(5.))
                                    .bg(rgb(if selected { BG } else { accent.dark }))
                                    .rounded_full()
                                    .flex_none(),
                            )
                        }),
                )
                .child(row().h(px(16.)).when(connected, |el| {
                    if self.limits(id).iter().any(Option::is_some) {
                        el.child(self.usage_summary(id))
                    } else {
                        el.child(label(
                            if self.usage_loading.contains(id) {
                                "Loading usage…"
                            } else {
                                "Usage unavailable"
                            },
                            MUTED,
                            11.,
                        ))
                    }
                }))
                .when(!self.settings_pending && !selected, |el| {
                    el.cursor_pointer()
                        .hover(|style| style.border_color(rgb(accent.light)).bg(rgb(HOVER)))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.provider = id.into();
                            b.error = None;
                            b.saved = false;
                            b.options_open = false;
                            b.select_model(cx);
                            cx.notify()
                        }))
                });
            choices = choices.child(tile);
        }
        choices
    }

    fn model_field(&self, service: &'static str, cx: &mut Context<Self>) -> Div {
        let pending = self.settings_pending;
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
                el.on_click(cx.listener(|b, _, _, cx| {
                    if b.just_closed("model") {
                        return;
                    }
                    b.options_open = !b.options_open;
                    b.models_scroll.set_offset(Default::default());
                    cx.notify()
                }))
            });
        let mut model_field = col().flex_none().child(model);
        if self.options_open {
            let mut list = select_list("choices", 364.)
                .track_scroll(&self.models_scroll)
                .max_h(px(280.))
                .overflow_y_scroll()
                .pr(px(16.))
                .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                    if b.options_open {
                        b.options_open = false;
                        b.note_closed("model".into());
                        cx.notify();
                    }
                }));
            for (idx, v) in std::iter::once(&V::Null).chain(options).enumerate() {
                let key = text(v, "id").to_owned();
                let active = key == self.model;
                list = list.child(
                    select_option(("option", idx), active)
                        .justify_between()
                        .child(label(
                            v["label"].as_str().unwrap_or(&fallback).to_owned(),
                            FG,
                            13.,
                        ))
                        .when(active, |el| el.child(motion::tick(self.accent.light)))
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
        let show_id = !loading && !self.model.is_empty() && current != self.model;
        col()
            .flex_none()
            .gap(px(6.))
            .child(
                row()
                    .gap(px(10.))
                    .child(caption("Model"))
                    .when(show_id, |el| {
                        el.child(hint(self.model.clone()).min_w_0().truncate())
                    }),
            )
            .child(model_field)
    }

    fn cli_setup(&self, grok: bool, cx: &mut Context<Self>) -> Div {
        let (guide, action, install, hint_text) = if grok {
            (
                "https://github.com/xai-org/grok-build",
                "install-grok",
                "Install Grok Build",
                "Install Grok Build for Diffy using npm. This requires Node.js and leaves global packages unchanged.",
            )
        } else {
            (
                "https://code.claude.com/docs/en/setup",
                "install-claude",
                "Install Claude Code",
                if cfg!(windows) {
                    "Claude Code is missing. Install it with WinGet or follow the guide and check again."
                } else {
                    "Claude Code is missing. Follow the installation guide, then check again."
                },
            )
        };
        let busy = self.settings_pending;
        let controls = row()
            .flex_wrap()
            .gap(px(8.))
            .child(
                button("Installation guide")
                    .id("cli-guide")
                    .on_click(move |_, _, cx| cx.open_url(guide)),
            )
            .child(div().flex_1())
            .child(
                pending_button("Check again", busy)
                    .id("check-cli")
                    .when(!busy, |el| {
                        el.on_click(cx.listener(|b, _, _, cx| {
                            b.setting_request(json!({"action":"settings"}), cx)
                        }))
                    }),
            );
        let controls = controls.when(grok || cfg!(windows), |el| {
            el.child(
                submit(install, self.accent, busy)
                    .id(action)
                    .when(!busy, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            b.setting_request(json!({"action":action}), cx)
                        }))
                    }),
            )
        });
        col().gap(px(8.)).child(hint(hint_text)).child(controls)
    }

    fn ai_settings(&self, cx: &mut Context<Self>) -> Div {
        let pending = self.settings_pending;
        let claude = self.provider == "claude";
        let grok = self.provider == "grok";
        let missing = (claude && self.settings["claudeInstalled"] == false)
            || (grok && self.settings["grokInstalled"] == false);
        let (service, title) = if grok {
            ("Grok Build", "Grok")
        } else if claude {
            ("Claude Code", "Claude")
        } else {
            ("Codex", "ChatGPT")
        };
        let connected = self.connected(&self.provider);
        let default = self.settings["active"] == self.provider;
        let changed = text(&self.settings["models"], &self.provider) != self.model;
        let mut details =
            group()
                .gap(px(7.))
                .child(self.setting("model", self.model_field(service, cx), cx));
        if connected {
            let actions = row()
                .gap(px(8.))
                .when(!default, |el| {
                    el.child(
                        button("Make default")
                            .when(pending, |el| {
                                el.tab_stop(false).opacity(0.45).cursor_default()
                            })
                            .id("default-provider")
                            .when(!pending, |el| {
                                el.on_click(cx.listener(|b, _, _, cx| {
                                    b.setting_request(
                                        json!({"action":"default","provider":b.provider}),
                                        cx,
                                    )
                                }))
                            }),
                    )
                })
                .child(div().flex_1())
                .child(
                    ghost()
                        .child("Disconnect")
                        .text_color(rgb(RED))
                        .id("disconnect-provider")
                        .when(pending, |el| {
                            el.opacity(0.5).tab_stop(false).cursor_default()
                        })
                        .when(!pending, |el| {
                            el.on_click(cx.listener(|b, _, _, cx| {
                                b.setting_request(
                                    json!({"action":"disconnect","provider":b.provider}),
                                    cx,
                                )
                            }))
                        }),
                );
            let disconnect_hint = if default {
                "The CLI stays signed in. Another provider becomes default if connected."
            } else {
                "Disconnecting keeps the CLI signed in."
            };
            details = details
                .child(
                    self.setting("usage", self.usage_view(cx), cx)
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .pt(px(6.)),
                )
                .child(actions.pt(px(8.)).border_t_1().border_color(rgb(LINE)))
                .child(hint(disconnect_hint));
        } else if !missing {
            let login_hint = format!(
                "Diffy uses your local {service} sign-in. If you’re already signed in, choose Check and enable."
            );
            let sharing = "AI actions send relevant drafts, filtered changes or log excerpts to the provider. Filters can miss secrets. Your subscription limits apply.";
            details = details.child(hint(login_hint)).child(hint(sharing));
        }
        let full = self.preferences.agent_full_access;
        let warning = "Applies to all chats. Agents can run commands outside the worktree, access credentials and the network, and publish Git changes. The chat shield is hidden while enabled.";
        let access = group()
            .gap(px(6.))
            .when(full, |el| el.border_color(rgb(GOLD)))
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("shield", if full { GOLD } else { MUTED }))
                    .child(caption("Agent permissions"))
                    .child(div().flex_1())
                    .child(hint("All providers")),
            )
            .child(
                preferences::pref_row("Full access by default in Agent mode").child(
                    self.preference_toggle(
                        "agent-full-access".into(),
                        full,
                        |p| p.agent_full_access = !p.agent_full_access,
                        cx,
                    ),
                ),
            )
            .child(hint(warning));
        let intro = "Select a provider to configure it. New chats and AI actions use the default.";
        let body = col()
            .id("settings-body")
            .track_scroll(&self.settings_search.scroll)
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .p(px(22.))
            .gap(px(14.))
            .child(
                col()
                    .flex_none()
                    .gap(px(3.))
                    .child(heading("AI providers"))
                    .child(hint(intro)),
            )
            .child(self.setting("providers", self.provider_choices(cx), cx))
            .child(reveal(
                details,
                ("provider-details", claude as usize + 2 * grok as usize),
                cx.reduce_motion(),
            ))
            .child(self.setting("agent-access", access, cx));
        let action = if !connected {
            "Check and enable"
        } else if changed {
            "Save model"
        } else {
            "Check connection"
        };
        let disabled = pending || self.provider.is_empty();
        let save = submit(action, self.accent, disabled)
            .id("save")
            .when(!disabled, |el| {
                el.on_click(cx.listener(|b, _, _, cx| {
                    b.setting_request(
                        json!({"action":"save","provider":b.provider,"model":b.model}),
                        cx,
                    )
                }))
            });
        let mut controls = row().gap(px(8.));
        if connected {
            controls = controls
                .child(provider_mark(&self.provider))
                .child(label(title, FG, 13.))
                .when(self.saved, |el| {
                    el.child(motion::tick(GREEN))
                        .child(label("Saved", GREEN, 12.))
                })
                .when(changed, |el| el.child(hint("Unsaved model")));
        } else {
            let login = button(format!("Sign in with {title}"))
                .id("login")
                .when(disabled, |el| {
                    el.tab_stop(false).opacity(0.45).cursor_default()
                })
                .when(!disabled, |el| {
                    el.on_click(cx.listener(|b, _, _, cx| {
                        b.setting_request(json!({"action":"login","provider":b.provider}), cx)
                    }))
                });
            controls = controls.child(login);
        }
        let footer = col()
            .flex_none()
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(LINE))
            .px(px(22.))
            .py(px(14.))
            .when_some(self.error, |el, e| el.child(error_notice(e)))
            .when(missing, |el| el.child(self.cli_setup(grok, cx)))
            .when(!missing, |el| {
                el.child(
                    controls
                        .child(div().flex_1())
                        .when(pending, |el| {
                            el.child(div().id("ai-pending").child(Refresh::new(true)))
                        })
                        .child(save),
                )
            });
        col().flex_1().min_h_0().child(body).child(footer)
    }
}

// A single pulse travels through the selected provider's waveform, then settles.
fn signal(id: &'static str, selected: bool, accent: Accent, reduce: bool) -> gpui::AnyElement {
    let draw = move |mut line: Div, t: f32| {
        for i in 0..40 {
            let x = i as f32 / 39.;
            let phase = if id == "claude" { 2.4 } else { 0. };
            let wave = (x * 13. + phase).sin().abs() * (x * 25. + phase).cos().abs();
            let pulse = (1. - ((t * 1.5 - 0.25 - x) * 4.).abs()).max(0.);
            let height = 3. + wave * 13. + pulse * 9.;
            line = line.child(
                div()
                    .flex_1()
                    .rounded_full()
                    .h(px(height))
                    .bg(rgb(if selected { accent.light } else { DIM }))
                    .opacity(if selected {
                        0.45 + wave * 0.25 + pulse * 0.3
                    } else {
                        0.32
                    }),
            );
        }
        line
    };
    let line = row().gap(px(2.)).h(px(26.)).flex_none();
    if reduce || !selected {
        return draw(line, 1.).into_any_element();
    }
    line.with_animation(
        "provider-wave",
        Animation::new(Duration::from_millis(650)),
        draw,
    )
    .into_any_element()
}
