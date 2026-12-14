use super::*;
use live::Reference;

#[derive(PartialEq, Debug)]
pub(super) struct Menu {
    pub mention: bool,
    range: std::ops::Range<usize>,
    query: String,
    selected: usize,
}

struct Choice {
    label: String,
    text: String,
    link: Option<Reference>,
    glyph: &'static str,
}

impl Menu {
    pub fn at(text: &str, at: usize) -> Option<Self> {
        let prefix = text.get(..at)?;
        let word = prefix.split_whitespace().next_back()?;
        if !prefix.ends_with(word) || !word.starts_with(['/', '@']) || word.starts_with("//") {
            return None;
        }
        let mention = word.starts_with('@');
        if !mention && !word[1..].chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        Some(Self {
            mention,
            range: at - word.len()..at,
            query: word[1..].to_lowercase(),
            selected: 0,
        })
    }

    fn choices(&self, b: &Board) -> Vec<Choice> {
        if self.mention {
            let mut seen = HashSet::new();
            return b
                .note_candidates()
                .filter_map(|item| {
                    let url = text(item, "url");
                    let r = Reference::from_url(url)?;
                    let label = format!("{}  {}", r.token, text(item, "title"));
                    if !seen.insert(url)
                        || !format!("{label} {url}")
                            .to_lowercase()
                            .contains(&self.query)
                    {
                        return None;
                    }
                    Some(Choice {
                        label,
                        text: String::new(),
                        glyph: if r.pull { "pr" } else { "issue" },
                        link: Some(r),
                    })
                })
                .take(8)
                .collect();
        }
        [
            ("Heading 1", "# "),
            ("Heading 2", "## "),
            ("Heading 3", "### "),
            ("Bulleted list", "- "),
            ("Numbered list", "1. "),
            ("Task list", "- [ ] "),
            ("Quote", "> "),
            ("Code block", "```\n\n```"),
            ("Divider", "---\n"),
            ("Table", "| Column 1 | Column 2 |\n| --- | --- |\n|   |   |"),
        ]
        .into_iter()
        .filter(|(name, _)| name.to_lowercase().replace(' ', "").contains(&self.query))
        .map(|(name, insert)| Choice {
            label: name.into(),
            text: insert.into(),
            link: None,
            glyph: "note",
        })
        .collect()
    }
}

impl Board {
    fn current_menu(&self) -> Option<&Menu> {
        self.notes
            .get(self.tabs.note_id()?)?
            .editor
            .as_ref()?
            .menu
            .as_ref()
    }

    pub(super) fn menu_action(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.current_menu() else {
            return;
        };
        let choices = menu.choices(self);
        let count = choices.len();
        if count == 0 && action != "dismiss" {
            return;
        }
        let id = self.tabs.note_id().unwrap();
        let doc = self
            .notes
            .documents
            .iter_mut()
            .find(|d| d.id == id)
            .unwrap();
        let editor = doc.editor.as_mut().unwrap();
        let mut menu = editor.menu.take().unwrap();
        match action {
            "dismiss" => {}
            "up" | "down" => {
                menu.selected =
                    (menu.selected + if action == "up" { count - 1 } else { 1 }) % count;
                editor.menu = Some(menu);
            }
            _ => {
                let choice = &choices[menu.selected.min(count - 1)];
                // The observer commits the badge and removal of the @query together.
                if let Some(link) = &choice.link
                    && !doc.links.contains(link)
                {
                    doc.links.push(link.clone());
                }
                editor.body.update(cx, |field, cx| {
                    field.focus_handle().focus(window, cx);
                    field.complete(menu.range, &choice.text, window, cx);
                });
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn writing_area(
        &self,
        editor: &Editor,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let area = div()
            .relative()
            .text_size(px(16.))
            .line_height(px(26.))
            .child(editor.body.clone());
        let field = editor.body.read(cx);
        if !field.focus_handle().is_focused(window)
            || self.notes.actions.is_some()
            || !self.panel.is_empty()
        {
            return area;
        }
        let Some(anchor) = field.popup_bounds else {
            return area;
        };
        if field.selection().is_some() {
            let mut toolbar = row()
                .p(px(4.))
                .gap(px(2.))
                .occlude()
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(CONTROL_LINE))
                .rounded(px(CARD_RADIUS))
                .shadow_lg();
            for (i, (action, caption)) in [
                ("**", "B"),
                ("*", "I"),
                ("~~", "S"),
                ("`", "</>"),
                ("link", "Link"),
                ("# ", "H1"),
                ("## ", "H2"),
                ("> ", "❝"),
                ("- ", "• List"),
                ("- [ ] ", "Task"),
            ]
            .into_iter()
            .enumerate()
            {
                let field = editor.body.clone();
                toolbar = toolbar.child(
                    ghost()
                        .id(("format-note", i))
                        .px(px(7.))
                        .text_color(rgb(FG))
                        .when(action == "**", |e| e.font_weight(FontWeight::BOLD))
                        .when(action == "*", |e| e.italic())
                        .when(action == "~~", |e| e.line_through())
                        .child(caption)
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |_, _, window, cx| {
                                cx.stop_propagation();
                                field.update(cx, |field, cx| {
                                    field.format_selection(action, window, cx)
                                });
                            }),
                        ),
                );
            }
            return area.child(
                gpui::deferred(
                    gpui::anchored()
                        .anchor(gpui::Anchor::BottomCenter)
                        .attach(anchor, gpui::Anchor::TopCenter)
                        .offset(gpui::point(px(0.), px(-6.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(toolbar),
                )
                .with_priority(2),
            );
        }
        let Some(menu) = &editor.menu else {
            return area;
        };
        let choices = menu.choices(self);
        if choices.is_empty() && !menu.mention {
            return area;
        }
        let mut list = card().w(px(340.)).shadow_lg().p(px(5.)).occlude().child(
            label(
                if menu.mention {
                    "Issues & pull requests"
                } else {
                    "Insert block"
                },
                MUTED,
                12.,
            )
            .px(px(8.)),
        );
        if choices.is_empty() {
            list = list.child(label("No matches yet · Esc to close", DIM, 12.).px(px(8.)));
        }
        for (index, choice) in choices.into_iter().enumerate() {
            list = list.child(
                row()
                    .id(("note-choice", index))
                    .gap(px(8.))
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .when(index == menu.selected, |el| el.bg(rgb(ACTIVE)))
                    .hover(|s| s.bg(rgb(HOVER)))
                    .cursor_pointer()
                    .child(icon(
                        choice.glyph,
                        match choice.glyph {
                            "issue" => GREEN,
                            "pr" => 0xb493fa,
                            _ => MUTED,
                        },
                    ))
                    .child(label(choice.label, FG, 13.).min_w_0().truncate())
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |b, _, window, cx| {
                            let Some(id) = b.tabs.note_id() else { return };
                            if let Some(menu) = b
                                .notes
                                .documents
                                .iter_mut()
                                .find(|d| d.id == id)
                                .and_then(|d| d.editor.as_mut())
                                .and_then(|e| e.menu.as_mut())
                            {
                                menu.selected = index;
                            }
                            b.menu_action("accept", window, cx);
                        }),
                    ),
            );
        }
        area.capture_action(
            cx.listener(|b, _: &textfield::Down, w, cx| b.menu_action("down", w, cx)),
        )
        .capture_action(cx.listener(|b, _: &textfield::Up, w, cx| b.menu_action("up", w, cx)))
        .capture_action(
            cx.listener(|b, _: &textfield::Newline, w, cx| b.menu_action("accept", w, cx)),
        )
        .child(
            gpui::deferred(
                gpui::anchored()
                    .attach(anchor, gpui::Anchor::BottomLeft)
                    .offset(gpui::point(px(0.), px(5.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(list),
            )
            .with_priority(2),
        )
    }
}

#[test]
fn menu_matches_tokens_and_replaces_only_the_query() {
    let text = "Übersicht /task";
    let menu = Menu::at(text, text.len()).unwrap();
    assert_eq!(&text[menu.range.clone()], "/task");
    assert_eq!(menu.choices(&Board::default())[0].text, "- [ ] ");
    for s in ["https://github.com/", "abc@company.com", "/task "] {
        assert!(Menu::at(s, s.len()).is_none());
    }
    let mut b = Board::default();
    let item = Arc::new(json!({"title":"Release","url":"https://github.com/org/repo/pull/12"}));
    Arc::get_mut(&mut b.data)
        .unwrap()
        .assigned
        .push(item.clone());
    Arc::get_mut(&mut b.data).unwrap().reviews.push(item);
    let menu = Menu::at("@rel", 4).unwrap();
    let items = menu.choices(&b);
    assert_eq!(items.len(), 1);
    assert!(items[0].text.is_empty());
    assert_eq!(items[0].link.as_ref().unwrap().token, "@org/repo!12");
}
