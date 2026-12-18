use super::*;

pub(super) fn order(color: u32) -> usize {
    match color {
        RED => 0,
        GOLD => 1,
        GREEN => 2,
        _ => 3,
    }
}

pub(super) struct Entry {
    name: String,
    tint: u32,
    nested: bool,
}
impl Entry {
    pub(super) fn new(name: String, tint: u32, nested: bool) -> Self {
        Self { name, tint, nested }
    }
}

#[derive(Default)]
pub(super) struct Tip {
    pub entries: Option<Result<Vec<Entry>>>,
    pub subscription: Option<gpui::Subscription>,
}
pub(super) fn unavailable(cx: &mut App) -> gpui::AnyView {
    cx.new(|_| Tip {
        entries: Some(Err("Pipeline not available.")),
        ..Default::default()
    })
    .into()
}

pub(super) fn indicator(tint: u32, id: &'static str) -> gpui::Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .size(px(20.))
        .when(id != "row-pipeline", |el| el.mx(px(-6.)))
        .justify_center()
        .rounded_full()
        .hover(move |s| s.bg(tinted(tint, 0x24)))
        .map(|el| {
            if id == "row-pipeline" {
                let symbol = match tint {
                    GREEN => "check",
                    RED => "close",
                    GOLD => "clock",
                    _ => "minus",
                };
                el.child(icon(symbol, tint).size(px(15.)))
            } else {
                el.child(dot(tint))
            }
        })
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let panel = tooltip_panel()
            .w(px(332.))
            .p(px(GROUP_GAP))
            .gap(px(CONTROL_GAP))
            .text_color(rgb(FG))
            .font_family("Geist");
        let rows = match &self.entries {
            None => return panel.child(label("Loading pipeline …", MUTED, CONTROL)),
            Some(Err(msg)) => return panel.child(label(*msg, MUTED, CONTROL)),
            Some(Ok(rows)) if rows.is_empty() => {
                return panel.child(label("No checks available.", MUTED, CONTROL));
            }
            Some(Ok(rows)) => rows,
        };
        let failed = rows.iter().filter(|e| !e.nested && e.tint == RED).count();
        let count = rows.iter().filter(|e| !e.nested).count();
        let summary = if failed > 0 {
            format!("{failed} of {count} failed")
        } else {
            let passed = rows.iter().filter(|e| !e.nested && e.tint == GREEN).count();
            format!("{passed} of {count} passed")
        };
        let mut list = col()
            .id("pipeline-preview")
            .overflow_y_scroll()
            .max_h(px(
                (f32::from(window.viewport_size().height) * 0.45).min(360.)
            ))
            .gap(px(4.));
        for e in rows {
            list = list.child(
                row()
                    .flex_none()
                    .gap(px(CONTROL_GAP))
                    .when(e.nested, |el| el.pl(px(INSET)))
                    .child(dot(e.tint).size(px(if e.nested { 6. } else { 8. })))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(px(if e.nested { META } else { CONTROL }))
                            .line_height(px(18.))
                            .text_color(rgb(if e.tint == RED {
                                RED
                            } else if e.nested {
                                MUTED
                            } else {
                                FG
                            }))
                            .child(e.name.clone()),
                    ),
            );
        }
        panel
            .child(
                row()
                    .justify_between()
                    .pb(px(CONTROL_GAP))
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(label("Pipeline", FG, CONTROL).font_weight(FontWeight::SEMIBOLD))
                    .child(label(summary, if failed > 0 { RED } else { MUTED }, META)),
            )
            .child(list)
    }
}
