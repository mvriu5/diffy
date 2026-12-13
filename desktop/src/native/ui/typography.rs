use super::*;
pub(crate) fn label(t: impl Into<gpui::SharedString>, color: u32, size: f32) -> Div {
    div()
        .text_color(rgb(color))
        .text_size(px(size))
        .whitespace_nowrap()
        .child(t.into())
}
pub(crate) const HEADING: f32 = 16.;
pub(crate) const TITLE: f32 = 14.;
pub(crate) const CONTROL: f32 = 13.;
pub(crate) const META: f32 = 12.;
pub(crate) const BADGE: f32 = 11.;
pub(crate) fn heading(title: impl Into<gpui::SharedString>) -> Div {
    label(title, FG, HEADING).font_weight(FontWeight::SEMIBOLD)
}
