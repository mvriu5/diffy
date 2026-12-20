use super::*;
/// The closed face of a select: same height, border and hover everywhere.
pub(crate) fn select_box(
    id: impl Into<gpui::ElementId>,
    open: bool,
    disabled: bool,
) -> gpui::Stateful<Div> {
    row()
        .id(id)
        .active(|s| s.top(px(1.)).opacity(0.84))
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
        .rounded(px(DIALOG_RADIUS))
        .shadow_md()
        .text_color(rgb(FG))
        .text_size(px(13.))
}
pub(crate) fn select_option(id: impl Into<gpui::ElementId>, chosen: bool) -> gpui::Stateful<Div> {
    row()
        .id(id)
        .active(|s| s.top(px(1.)).opacity(0.84))
        .flex_none()
        .gap(px(CONTROL_GAP))
        .px(px(8.))
        .h(px(32.))
        .rounded(px(SMALL_RADIUS))
        .cursor_pointer()
        .when(chosen, |el| el.bg(rgb(HOVER)))
        .hover(|s| s.bg(rgb(ACTIVE)))
}
pub(crate) fn context_list(id: &'static str) -> gpui::Stateful<Div> {
    select_list(id, 210.).gap(px(1.))
}
pub(crate) fn context_option(
    id: impl Into<gpui::ElementId>,
    glyph: &'static str,
    caption: &'static str,
) -> gpui::Stateful<Div> {
    let danger = glyph == "trash";
    select_option(id, false)
        .gap(px(10.))
        .child(icon(glyph, if danger { RED } else { MUTED }).size(px(15.)))
        .child(label(caption, if danger { RED } else { FG }, 13.))
}
pub(crate) fn context_popup(position: gpui::Point<gpui::Pixels>, menu: gpui::Stateful<Div>) -> Div {
    div().absolute().child(
        gpui::deferred(
            gpui::anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.))
                .child(motion::dialog(menu, true)),
        )
        .with_priority(3),
    )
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

pub(crate) fn dropdown_right(field: Div, menu: gpui::Stateful<Div>) -> Div {
    // A zero-size anchor keeps the popup out of the wrapping header row.
    field.child(
        div().absolute().right_0().top_0().size(px(0.)).child(
            gpui::deferred(
                gpui::anchored()
                    .position_mode(gpui::AnchoredPositionMode::Local)
                    .anchor(gpui::Anchor::TopRight)
                    .attach(
                        Bounds::new(gpui::point(px(0.), px(0.)), size(px(0.), px(BUTTON_HEIGHT))),
                        gpui::Anchor::BottomRight,
                    )
                    .offset(gpui::point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(motion::dialog(menu, true)),
            )
            .with_priority(2),
        ),
    )
}
