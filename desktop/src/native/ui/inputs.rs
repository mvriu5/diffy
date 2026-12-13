use super::*;
/// The closed face of a select: same height, border and hover everywhere.
pub(crate) fn select_box(
    id: impl Into<gpui::ElementId>,
    open: bool,
    disabled: bool,
) -> gpui::Stateful<Div> {
    row()
        .id(id)
        .justify_between()
        .gap(px(ICON_GAP))
        .h(px(INPUT_HEIGHT))
        .px(px(10.))
        .border_1()
        .border_color(rgb(if open { FOCUS } else { CONTROL_LINE }))
        .rounded(px(CARD_RADIUS))
        .bg(rgb(BG))
        .when(disabled, |el| el.opacity(0.45))
        .when(!disabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.border_color(rgb(DIM)).bg(rgb(SURFACE)))
        })
}
/// The open list of a select.
pub(crate) fn select_list(id: impl Into<gpui::ElementId>, width: f32) -> gpui::Stateful<Div> {
    col()
        .id(id)
        .occlude()
        .w(px(width))
        .max_w(px(width))
        .p(px(4.))
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(CONTROL_LINE))
        .rounded(px(CARD_RADIUS))
        .shadow_lg()
        .text_size(px(13.))
}
pub(crate) fn select_option(id: impl Into<gpui::ElementId>, chosen: bool) -> gpui::Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .gap(px(CONTROL_GAP))
        .px(px(8.))
        .h(px(32.))
        .rounded(px(SMALL_RADIUS))
        .cursor_pointer()
        .when(chosen, |el| el.bg(rgb(HOVER)))
        .hover(|s| s.bg(rgb(ACTIVE)))
}
/// Floats a select's list right under the field it belongs to, above everything else.
pub(crate) fn floating(list: impl IntoElement + Styled + 'static) -> Div {
    div().relative().child(
        gpui::deferred(
            gpui::anchored()
                .snap_to_window_with_margin(px(8.))
                .child(div().mt(px(4.)).child(motion::dialog(list, true))),
        )
        .with_priority(1),
    )
}
