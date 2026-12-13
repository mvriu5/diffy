use super::*;
pub(crate) fn dot(color: u32) -> Div {
    div().size(px(8.)).rounded_full().bg(rgb(color)).flex_none()
}
pub(crate) fn badge(color: u32, name: String) -> Div {
    row()
        .h(px(20.))
        .max_w(px(106.))
        .gap(px(ICON_GAP))
        .px(px(8.))
        .rounded_full()
        .bg(gpui::rgba((color << 8) | 0x1c))
        .child(dot(color).size(px(7.)))
        .child(label(name, FG, BADGE).min_w_0().truncate())
}
