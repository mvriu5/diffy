use super::*;
pub(crate) fn radio(accent: settings::Accent, selected: bool) -> Div {
    row()
        .flex_none()
        .size(px(13.))
        .rounded_full()
        .justify_center()
        .border_1()
        .border_color(rgb(if selected { accent.light } else { DIM }))
        .bg(rgb(if selected { accent.dark } else { CONTROL_LINE }))
        .when(selected, |el| el.child(dot(accent.light)))
}
/// Leading file icon as in the review file tree: green plus, yellow dot, red minus.
pub(crate) fn file_mark(status: &str) -> Div {
    let (mark, color) = match status {
        "added" => ("+", GREEN),
        "removed" => ("−", RED),
        _ => ("•", GOLD),
    };
    row()
        .size(px(13.))
        .flex_none()
        .justify_center()
        .rounded(px(2.))
        .border_1()
        .border_color(rgb(color))
        .child(label(mark, color, 11.).line_height(px(11.)))
}
pub(crate) fn bone(width: f32, height: f32) -> Div {
    div()
        .w(px(width))
        .h(px(height))
        .rounded(px(SMALL_RADIUS))
        .bg(rgb(ACTIVE))
}
/// Compact placeholder for an inline menu, preview or panel.
pub(crate) fn loading_lines(lines: usize) -> Div {
    let mut list = col().gap(px(12.)).p(px(10.));
    for n in 0..lines {
        list = list.child(bone(0., 10.).w(gpui::relative([0.72, 0.9, 0.54, 0.8][n % 4])));
    }
    col().flex_none().w_full().child(motion::loading(list))
}
pub(crate) fn dashboard_placeholder() -> Div {
    skeleton_rows(false, col().gap(px(DASHBOARD_GAP)))
}
pub(crate) fn skeleton(actions: bool) -> Div {
    let list = col().gap(px(GROUP_GAP)).child(
        row()
            .h(px(BUTTON_HEIGHT))
            .gap(px(CONTROL_GAP))
            .child(bone(if actions { 52. } else { 58. }, 12.))
            .when(!actions, |el| {
                el.child(bone(104., 12.)).child(bone(66., 12.))
            }),
    );
    skeleton_rows(actions, list)
}
fn skeleton_rows(actions: bool, mut list: Div) -> Div {
    let mut at = 0;
    for count in if actions { [3, 6, 4] } else { [4, 3, 2] } {
        let mut group = card();
        if !actions {
            group = group.child(
                row()
                    .h(px(ROW_HEIGHT))
                    .px(px(INSET))
                    .gap(px(10.))
                    .child(bone(12., 12.))
                    .child(bone(142., 13.))
                    .child(div().flex_1())
                    .child(bone(78., 11.)),
            )
        }
        for i in 0..count {
            let width = [398., 308., 455., 354., 256., 422., 334.][at % 7];
            at += 1;
            group = group.child(
                row()
                    .h(px(if actions { 60. } else { ROW_HEIGHT }))
                    .px(px(INSET))
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .gap(px(10.))
                    .child(bone(16., 16.).rounded_full())
                    .when(!actions, |el| el.child(bone(30., 12.)))
                    .child(
                        col()
                            .gap(px(ICON_GAP))
                            .child(bone(
                                if actions {
                                    [230., 342., 270.][i % 3]
                                } else {
                                    width
                                },
                                12.,
                            ))
                            .when(actions, |el| el.child(bone(170., 10.))),
                    )
                    .child(div().flex_1())
                    .when(actions, |el| el.child(bone(86., 20.).rounded_full()))
                    .when(!actions, |el| {
                        el.child(bone(12., 12.).rounded_full())
                            .child(bone(56., 10.))
                    })
                    .when(!actions, |el| el.child(bone(8., 8.).rounded_full()))
                    .child(bone(12., 12.)),
            )
        }
        list = list.child(group)
    }
    list
}
