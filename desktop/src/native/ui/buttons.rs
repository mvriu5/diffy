use super::*;
pub(crate) fn primary<E: Styled + InteractiveElement>(accent: settings::Accent, el: E) -> E {
    // Keep the label paired with the accent across theme and hover changes.
    let ink = gpui::rgb(accent.foreground());
    el.bg(rgb(accent.base))
        .text_color(ink)
        .border_color(gpui::rgba(0x0000001f))
        .hover(|s| {
            s.text_color(ink)
                .bg(rgb(accent.hover))
                .border_color(gpui::rgba(0x0000001f))
        })
}

pub(crate) fn button_base() -> Div {
    row()
        .justify_center()
        .flex_none()
        .relative()
        .tab_index(0)
        .focus_visible(|s| {
            s.shadow(vec![gpui::BoxShadow {
                inset: false,
                color: rgb(FOCUS).into(),
                offset: Default::default(),
                blur_radius: px(0.),
                spread_radius: px(1.),
            }])
        })
        .gap(px(ICON_GAP))
        .h(px(BUTTON_HEIGHT))
        .px(px(10.))
        .rounded(px(BUTTON_RADIUS))
        .text_size(px(CONTROL))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
}
pub(crate) fn button(title: impl Into<gpui::SharedString>) -> Div {
    button_base()
        .border_1()
        .border_color(rgb(CONTROL_LINE))
        .bg(rgb(BG))
        .hover(|s| s.bg(rgb(HOVER)).border_color(rgb(DIM)))
        .child(title.into())
}
pub(crate) fn ghost() -> Div {
    button_base()
        .text_color(rgb(MUTED))
        .hover(|s| s.bg(rgb(HOVER)).text_color(rgb(FG)))
}
pub(crate) fn page_filter(title: &'static str, active: bool, accent: settings::Accent) -> Div {
    button_base()
        .relative()
        .px(px(8.))
        .child(title)
        .when(!active, |el| {
            el.text_color(rgb(MUTED))
                .hover(|s| s.bg(rgb(HOVER)).text_color(rgb(FG)))
        })
        .when(active, |el| {
            el.bg(rgb(accent.dark))
                .text_color(rgb(accent.light))
                .hover(|s| s.bg(rgb(accent.dark)).text_color(rgb(accent.light)))
                .child(motion::tab_light(0, 24., accent.light))
        })
}

#[test]
fn page_filters_build_in_both_states() {
    for active in [false, true] {
        let _ = page_filter("Issues", active, settings::Accent::named("Blue"));
    }
}

pub(crate) fn section_title(title: impl Into<gpui::SharedString>, count: usize) -> Div {
    row()
        .gap(px(8.))
        .child(label(title, MUTED, CONTROL).font_weight(FontWeight::SEMIBOLD))
        .child(count_badge(count, DIM, ACTIVE))
}

pub(crate) fn count_badge(count: usize, color: u32, background: u32) -> Div {
    label(count.to_string(), color, 11.)
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(17.))
        .min_w(px(18.))
        .text_center()
        .px(px(5.))
        .rounded(px(5.))
        .bg(rgb(background))
}

pub(crate) fn dismiss() -> Div {
    ghost()
        .w(px(BUTTON_HEIGHT))
        .px_0()
        .child(icon("close", MUTED))
}
pub(crate) fn submit(
    title: impl Into<gpui::SharedString>,
    accent: settings::Accent,
    disabled: bool,
) -> Div {
    let mut colors = accent;
    if disabled {
        colors.hover = colors.base;
    }
    primary(colors, button_base().child(title.into())).when(disabled, |el| {
        el.tab_stop(false).cursor_default().opacity(0.45)
    })
}

pub(crate) fn pending_button(title: &'static str, busy: bool) -> Div {
    button(title).when(busy, |el| {
        el.tab_stop(false)
            .cursor_default()
            .opacity(0.55)
            .child(Refresh::loading(12.))
    })
}
