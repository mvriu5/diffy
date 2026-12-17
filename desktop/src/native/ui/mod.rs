use super::*;
mod badges;

pub(crate) fn retry_row(
    id: &'static str,
    message: impl Into<gpui::SharedString>,
    cx: &mut Context<Board>,
    retry: impl Fn(&mut Board, &mut Context<Board>) + 'static,
) -> Div {
    row()
        .gap(px(8.))
        .flex_wrap()
        .child(label(message, RED, 13.).whitespace_normal())
        .child(
            button("Retry")
                .id(id)
                .on_click(cx.listener(move |b, _, _, cx| {
                    retry(b, cx);
                    cx.notify();
                })),
        )
}
mod buttons;
mod refresh;
pub(crate) use refresh::Refresh;
mod cards;
mod primitives;
pub(crate) use primitives::*;
mod colors;
mod inputs;
mod spacing;
mod typography;
pub(crate) use {badges::*, buttons::*, cards::*, colors::*, inputs::*, spacing::*, typography::*};

pub(crate) mod motion;
