use super::*;
use gpui::relative;
use std::path::{Component, Path};

fn permitted(path: &str) -> bool {
    let p = Path::new(path);
    named(path)
        && !path.contains([':', '\0'])
        && p.components().all(|c| matches!(c, Component::Normal(_)))
        && p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp"
            )
        })
}
fn picture(path: &str, b: &Board) -> Div {
    let t = b.conversation();
    let image = t
        .tree
        .as_ref()
        .map(|t| &t.path)
        .or_else(|| t.project.as_ref().map(|p| &p.path))
        .and_then(|root| {
            let root = root.canonicalize().ok()?;
            let file = root.join(path).canonicalize().ok()?;
            (file.starts_with(root) && file.is_file()).then_some(file)
        });
    let frame = row()
        .size_full()
        .justify_center()
        .bg(rgb(BG))
        .overflow_hidden();
    if let Some(file) = image {
        frame.child(
            img(file)
                .size_full()
                .object_fit(gpui::ObjectFit::Contain)
                .with_fallback(|| caption("Cannot decode image").into_any_element()),
        )
    } else {
        frame.child(caption(format!("Image unavailable · {path}")))
    }
}
#[derive(Deserialize)]
pub(super) struct Picture {
    path: String,
    label: Option<String>,
}
impl Picture {
    pub(super) fn valid(&self) -> bool {
        permitted(&self.path)
    }
    fn name(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.path)
    }
    pub(super) fn render(&self, b: &Board, _: &str, _: &mut Context<Board>) -> Div {
        stack()
            .child(
                div()
                    .h(px(310.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .child(picture(&self.path, b)),
            )
            .child(caption(self.name().to_owned()))
    }
}
#[derive(Deserialize)]
pub(super) struct Pictures {
    items: Vec<Picture>,
}
impl Pictures {
    pub(super) fn valid(&self) -> bool {
        self.items.len() <= 12 && valid_items(&self.items, Picture::valid)
    }
    pub(super) fn render(
        &self,
        kind: &Widget,
        b: &Board,
        key: &str,
        cx: &mut Context<Board>,
    ) -> Div {
        let active = b
            .conversation()
            .inspector
            .component_tabs
            .get(key)
            .copied()
            .unwrap_or(0)
            .min(self.items.len() - 1);
        let mut strip = line().flex_wrap();
        for (i, p) in self.items.iter().enumerate() {
            let k = key.to_owned();
            strip = strip.child(
                div()
                    .id(element_id(&format!("{key}-{i}")))
                    .cursor_pointer()
                    .w(px(76.))
                    .h(px(54.))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .border_2()
                    .border_color(rgb(if i == active { b.accent.light } else { LINE }))
                    .child(picture(&p.path, b))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.chat_mut().inspector.component_tabs.insert(k.clone(), i);
                        cx.notify();
                    })),
            );
        }
        let p = &self.items[active];
        let mut out = stack().child(p.render(b, key, cx)).child(strip);
        if matches!(kind, Widget::Designvariants(_)) {
            out = out.child(line().child(draft(
                key,
                "Choose design",
                format!("Selected design: {} ({})", p.name(), p.path),
                cx,
            )));
        }
        out
    }
}
#[derive(Deserialize)]
pub(super) struct Pair {
    before: String,
    after: String,
}
struct Divider(String);
impl gpui::Render for Divider {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
impl Pair {
    pub(super) fn valid(&self) -> bool {
        permitted(&self.before) && permitted(&self.after)
    }
    pub(super) fn render(&self, b: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        let k = key.to_owned();
        let fraction = (*b
            .conversation()
            .inspector
            .component_tabs
            .get(key)
            .unwrap_or(&50) as f32
            / 100.)
            .clamp(0.01, 0.99);
        let handle = row()
            .absolute()
            .left(relative(fraction))
            .ml(px(-10.))
            .w(px(20.))
            .h_full()
            .justify_center()
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .id(element_id(key))
            .on_drag(Divider(k.clone()), |drag, _, _, cx| {
                cx.new(|_| Divider(drag.0.clone()))
            })
            .child(div().h_full().w(px(2.)).bg(rgb(FG)))
            .child(
                row()
                    .absolute()
                    .rounded_full()
                    .bg(rgb(FG))
                    .size(px(20.))
                    .justify_center()
                    .child(label("↔", BG, 12.)),
            );
        stack()
            .child(
                line()
                    .justify_between()
                    .child(caption("Before"))
                    .child(caption("After")),
            )
            .child(
                div()
                    .relative()
                    .h(px(290.))
                    .overflow_hidden()
                    .rounded(px(8.))
                    .child(picture(&self.after, b))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .w(relative(fraction))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(1. / fraction))
                                    .child(picture(&self.before, b)),
                            ),
                    )
                    .child(handle)
                    .on_drag_move(cx.listener(
                        move |b, e: &gpui::DragMoveEvent<Divider>, _, cx| {
                            if e.drag(cx).0 == k {
                                let pct = 100. * f32::from(e.event.position.x - e.bounds.left())
                                    / f32::from(e.bounds.size.width).max(1.);
                                b.chat_mut()
                                    .inspector
                                    .component_tabs
                                    .insert(k.clone(), pct.clamp(1., 99.).round() as usize);
                                cx.notify();
                            }
                        },
                    )),
            )
    }
}
#[derive(Deserialize)]
pub(super) struct Device {
    url: String,
}
impl Device {
    pub(super) fn valid(&self) -> bool {
        browser::http_url(&self.url).is_some()
    }
    pub(super) fn render(&self, _: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        let out = tile().child(caption(self.url.clone()));
        if cfg!(windows) {
            out.child(device_buttons(&self.url, key, None, cx))
        } else {
            let url = self.url.clone();
            out.child(
                button("Open in browser")
                    .id(element_id(key))
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url))),
            )
        }
    }
}
pub(in crate::chat) fn device_buttons(
    url: &str,
    key: &str,
    current: Option<f32>,
    cx: &mut Context<Board>,
) -> Div {
    let mut toolbar = line().flex_wrap().p(px(4.));
    for (name, width) in [("Mobile", 390.), ("Tablet", 768.), ("Desktop", 1440.)] {
        let url = url.to_owned();
        toolbar = toolbar.child(
            ghost()
                .id(element_id(&format!("{key}-{name}")))
                .when(current == Some(width), |s| s.bg(rgb(ACTIVE)))
                .child(label(format!("{name} {width}"), FG, 11.))
                .on_click(cx.listener(move |b, _, _, cx| {
                    let state = &mut b.chat_mut().inspector;
                    if current.is_none() {
                        state.open_url(url.clone());
                    }
                    state.device_width = Some(width);
                    cx.notify();
                })),
        );
    }
    toolbar
}
