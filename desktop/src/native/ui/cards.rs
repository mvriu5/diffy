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

pub(crate) fn centered_dialog(panel: Div) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .justify_center()
        .items_center()
        .occlude()
        .p(px(16.))
        .child(motion::dialog(panel, false))
}
