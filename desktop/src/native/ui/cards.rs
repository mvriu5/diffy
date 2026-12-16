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
