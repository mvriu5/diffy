use super::*;
pub(crate) fn card() -> Div {
    col()
        .flex_none()
        .overflow_hidden()
        .bg(rgb(BG))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(CARD_RADIUS))
}
fn notice(message: impl Into<gpui::SharedString>, color: u32) -> Div {
    row()
        .flex_none()
        .gap(px(CONTROL_GAP))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(CARD_RADIUS))
        .border_1()
        .bg(tinted(color, 14))
        .border_color(tinted(color, 66))
        .when(color == RED, |el| el.child(icon("alert", RED).flex_none()))
        .when(color == GREEN, |el| el.child(motion::tick(GREEN)))
        .child(
            label(message, FG, CONTROL)
                .whitespace_normal()
                .line_height(px(19.))
                .min_w_0()
                .flex_1(),
        )
}
pub(crate) fn error_notice(message: impl Into<gpui::SharedString>) -> Div {
    notice(message, RED)
}
pub(crate) fn success_notice(message: impl Into<gpui::SharedString>) -> Div {
    notice(message, GREEN)
}
pub(crate) fn dialog_footer() -> Div {
    row()
        .flex_none()
        .justify_end()
        .gap(px(CONTROL_GAP))
        .pt(px(GROUP_GAP))
        .border_t_1()
        .border_color(rgb(LINE))
}
pub(crate) fn dialog_card() -> Div {
    card()
        .bg(rgb(SURFACE))
        .border_color(rgb(CONTROL_LINE))
        .rounded(px(DIALOG_RADIUS))
        .p(px(20.))
        .gap(px(GROUP_GAP))
        .max_w_full()
        .shadow_lg()
}

pub(crate) fn dialog_backdrop(cx: &mut Context<Board>) -> Div {
    div().absolute().inset_0().on_mouse_down(
        gpui::MouseButton::Left,
        cx.listener(|b, _, _, cx| {
            cx.stop_propagation();
            if !b.panel.is_empty() {
                b.action("close", cx);
            }
        }),
    )
}

pub(crate) fn centered_dialog(panel: Div, cx: &mut Context<Board>) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .justify_center()
        .items_center()
        .occlude()
        .p(px(16.))
        .child(dialog_backdrop(cx))
        .child(motion::dialog(panel.occlude(), false))
}
