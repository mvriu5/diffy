use super::*;
pub(super) fn draft(
    key: &str,
    name: &str,
    reply: String,
    cx: &mut Context<Board>,
) -> impl IntoElement + use<> {
    button(name.to_owned())
        .id(element_id(key))
        .max_w_full()
        .on_click(cx.listener(move |b, _, _, cx| {
            let prompt = &mut b.chat_mut().prompt;
            if !prompt.is_empty() {
                prompt.push('\n');
            }
            prompt.push_str(&reply);
            b.autofocus = Some(Field::Prompt);
            cx.notify();
        }))
}
fn hint() -> Div {
    caption("Adds a draft to chat for you to review and send.").text_size(px(11.))
}
#[derive(Deserialize)]
pub(super) struct Selection {
    text: String,
    items: Vec<String>,
    #[serde(default)]
    checked: Vec<usize>,
}
impl Selection {
    pub(super) fn valid(&self) -> bool {
        named(&self.text)
            && valid_items(&self.items, |s| named(s))
            && self.checked.len() <= self.items.len()
            && self.checked.iter().all(|i| *i < self.items.len())
    }
    pub(super) fn render(
        &self,
        kind: &Widget,
        b: &Board,
        key: &str,
        cx: &mut Context<Board>,
    ) -> Div {
        let mut out = tile().child(title(self.text.clone()).flex_none());
        if matches!(kind, Widget::Actions(_)) {
            let mut actions = line().flex_wrap();
            for (i, s) in self.items.iter().enumerate() {
                actions = actions.child(draft(
                    &format!("{key}-{i}"),
                    s,
                    format!("{} — {s}", self.text),
                    cx,
                ));
            }
            return out.child(actions).child(hint());
        }
        let checklist = matches!(kind, Widget::Checklist(_));
        let initial: HashSet<_> = self.checked.iter().copied().collect();
        let selected = b
            .conversation()
            .inspector
            .selections
            .get(key)
            .unwrap_or(&initial);
        let mut reply = vec![];
        let mut count = 0;
        for (i, s) in self.items.iter().enumerate() {
            let checked = selected.contains(&i);
            if checked {
                count += 1;
            }
            if checklist {
                reply.push(format!("- [{}] {s}", if checked { "x" } else { " " }));
            } else if checked {
                reply.push(s.clone());
            }
            let k = key.to_owned();
            let defaults = initial.clone();
            let color = if checked { b.accent.light } else { DIM };
            out = out.child(
                line()
                    .id(element_id(&format!("{key}-check-{i}")))
                    .cursor_pointer()
                    .rounded(px(6.))
                    .p(px(5.))
                    .when(checked, |r| r.bg(tinted(color, 16)))
                    .hover(|r| r.bg(rgb(HOVER)))
                    .child(
                        row()
                            .size(px(16.))
                            .flex_none()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(color))
                            .justify_center()
                            .when(checked, |s| s.child(motion::tick(color))),
                    )
                    .child(title(s.clone()))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let set = b
                            .chat_mut()
                            .inspector
                            .selections
                            .entry(k.clone())
                            .or_insert_with(|| defaults.clone());
                        if !set.remove(&i) {
                            set.insert(i);
                        }
                        cx.notify();
                    })),
            );
        }
        out = out.child(progress(
            count as f32 / self.items.len() as f32,
            b.accent.light,
        ));
        let mut footer = line()
            .flex_wrap()
            .child(caption(format!("{count} / {}", self.items.len())));
        if !reply.is_empty() {
            footer = footer.child(draft(
                key,
                if checklist {
                    "Share checklist"
                } else {
                    "Use selection"
                },
                format!("{}\n{}", self.text, reply.join("\n")),
                cx,
            ));
        }
        out.child(footer).child(hint())
    }
}
#[derive(Deserialize)]
pub(super) struct Question {
    text: String,
}
impl Question {
    pub(super) fn valid(&self) -> bool {
        named(&self.text)
    }
    pub(super) fn render(&self, _: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        tile()
            .child(
                line()
                    .child(badge("Approval", GOLD))
                    .child(title(self.text.clone())),
            )
            .child(
                line()
                    .flex_wrap()
                    .child(draft(
                        key,
                        "Approve",
                        format!("Approved — {}", self.text),
                        cx,
                    ))
                    .child(draft(
                        &format!("{key}-no"),
                        "Decline",
                        format!("Declined — {}", self.text),
                        cx,
                    )),
            )
            .child(hint())
    }
}
#[derive(Deserialize)]
pub(super) struct Choices {
    text: String,
    items: Vec<Choice>,
}
#[derive(Deserialize)]
struct Choice {
    label: String,
    description: Option<String>,
    #[serde(default)]
    recommended: bool,
    #[serde(default)]
    pros: Vec<String>,
    #[serde(default)]
    cons: Vec<String>,
}
impl Choices {
    pub(super) fn valid(&self) -> bool {
        named(&self.text)
            && (2..=8).contains(&self.items.len())
            && self
                .items
                .iter()
                .all(|i| named(&i.label) && i.pros.len() + i.cons.len() <= 16)
    }
    pub(super) fn render(
        &self,
        kind: &Widget,
        b: &Board,
        key: &str,
        cx: &mut Context<Board>,
    ) -> Div {
        let mut group = line().items_start().flex_wrap();
        for (i, item) in self.items.iter().enumerate() {
            let mut option = tile()
                .min_w(px(if matches!(kind, Widget::Comparison(_)) {
                    150.
                } else {
                    125.
                }))
                .flex_1()
                .border_1()
                .border_color(rgb(if item.recommended {
                    b.accent.light
                } else {
                    LINE
                }));
            option = option
                .when(item.recommended, |el| el.bg(tinted(b.accent.light, 18)))
                .child(
                    line()
                        .child(badge(
                            format!("{:02}", i + 1),
                            if item.recommended {
                                b.accent.light
                            } else {
                                MUTED
                            },
                        ))
                        .when(item.recommended, |el| {
                            el.child(badge("Recommended", b.accent.light))
                        }),
                )
                .child(title(item.label.clone()).flex_none());
            if let Some(desc) = &item.description {
                option = option.child(caption(desc.clone()));
            }
            for (mark, c, list) in [("+", GREEN, &item.pros), ("−", RED, &item.cons)] {
                for s in list {
                    option = option.child(
                        line()
                            .items_start()
                            .child(label(mark, c, 13.))
                            .child(caption(s.clone()).flex_1().min_w_0()),
                    );
                }
            }
            group = group.child(option.child(draft(
                &format!("{key}-{i}"),
                "Choose",
                format!("{} — {}", self.text, item.label),
                cx,
            )));
        }
        stack()
            .child(title(self.text.clone()).flex_none())
            .child(group)
            .child(hint())
    }
}
#[derive(Deserialize)]
pub(super) struct Commit {
    message: String,
}
impl Commit {
    pub(super) fn valid(&self) -> bool {
        !self.message.trim().is_empty() && self.message.len() <= 8192
    }
    pub(super) fn render(&self, b: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        let mut out = tile().child(caption("Commit message"));
        let k = key.to_owned();
        if let Some(editor) = b.conversation().inspector.commit_editors.get(key) {
            let text = editor.read(cx).text().to_owned();
            let copy = format!("{key}-copy");
            let mut actions = line().flex_wrap().child(b.copy_button(
                copy.clone(),
                text.clone(),
                element_id(&copy),
                cx,
            ));
            if b.conversation().tree.is_some()
                && b.conversation().commit_message.is_empty()
                && !text.trim().is_empty()
            {
                let editor = editor.clone();
                actions = actions.child(button("Use in Changes").id(element_id(key)).on_click(
                    cx.listener(move |b, _, _, cx| {
                        let text = editor.read(cx).text().to_owned();
                        let t = b.chat_mut();
                        if t.commit_message.is_empty() && !text.trim().is_empty() {
                            t.commit_message = text;
                            t.edit_commit_message();
                            t.inspector.open_changes();
                            cx.notify();
                        }
                    }),
                ));
            }
            out = out.child(editor.clone()).child(actions);
        } else {
            let msg = self.message.clone();
            out = out
                .child(
                    caption(msg.clone())
                        .text_color(rgb(FG))
                        .font_family("Geist Mono"),
                )
                .child(
                    line().child(
                        button("Edit message")
                            .id(element_id(key))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                let editor = cx.new(|cx| {
                                    let mut t =
                                        textfield::TextField::new("Commit message", true, cx);
                                    t.max_height = Some(px(200.));
                                    t.set_text(&msg, cx);
                                    t
                                });
                                cx.observe(&editor, |_, _, cx| cx.notify()).detach();
                                b.chat_mut()
                                    .inspector
                                    .commit_editors
                                    .insert(k.clone(), editor);
                                cx.notify();
                            })),
                    ),
                );
        }
        out
    }
}
