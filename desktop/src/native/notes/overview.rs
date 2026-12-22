use super::*;

pub(super) fn notice(message: Result<&'static str>) -> Div {
    match message {
        Ok(text) => success_notice(text),
        Err(text) => error_notice(text),
    }
}

impl State {
    // The editor moves modified notes to the front, matching the database load order.
    fn visible_notes(&self) -> Vec<&Document> {
        let query = self.query.trim().to_lowercase();
        let mut visible: Vec<_> = self
            .documents
            .iter()
            .filter(|doc| {
                query.is_empty()
                    || doc.name().to_lowercase().contains(&query)
                    || doc.body.to_lowercase().contains(&query)
            })
            .collect();
        if self.alphabetical {
            visible.sort_by_cached_key(|doc| doc.name().to_lowercase());
        }
        visible
    }
}

// Bound Markdown layout work even when a note contains a very large paste.
fn excerpt(body: &str) -> &str {
    let body = body.trim_start();
    let source = &body[..body.floor_char_boundary(body.len().min(360))];
    let end = source
        .char_indices()
        .filter_map(|(i, c)| (c == '\n').then_some(i))
        .nth(5)
        .unwrap_or(source.len());
    &source[..end]
}

impl Board {
    pub(crate) fn notes_page(&self, window: &Window, width: f32, cx: &mut Context<Self>) -> Div {
        if self.notes.db.is_none() {
            return retry_row(
                "retry-notes",
                "Could not open local notes for this account.",
                cx,
                |b, _| {
                    if let Some(path) = b.notes.path.clone() {
                        b.notes = State::load(path);
                    }
                },
            );
        }
        const GAP: f32 = 18.;
        let actions = || {
            row()
                .gap(px(8.))
                .child(
                    button("Import .md")
                        .id("import-note")
                        .on_click(cx.listener(|b, _, _, cx| b.import_note(cx))),
                )
                .child(
                    submit("+ New note", self.accent, false)
                        .id("new-note")
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.create_note(cx);
                        })),
                )
        };
        let mut page = col().gap(px(GAP)).child(
            row()
                .h(px(BUTTON_HEIGHT))
                .child(heading("Notes"))
                .child(div().flex_1())
                .when(!self.notes.documents.is_empty(), |el| el.child(actions())),
        );
        if let Some((_, msg)) = self.notes.notice {
            page = page.child(notice(msg));
        }
        if self.notes.create_failed {
            page = page.child(error_notice("Could not create a local note."));
        }
        if self.notes.documents.is_empty() {
            return page.child(
                self.empty_state(window, GAP)
                    .gap(px(8.))
                    .child(motion::emblem("note", self.accent))
                    .child(heading("Your first note"))
                    .child(label(
                        "Write in Markdown. Notes stay on this device.",
                        MUTED,
                        CONTROL,
                    ))
                    .child(motion::section(actions().mt(px(10.)), 2)),
            );
        }
        let notes = &self.notes;
        let mut sort = row().gap(px(2.));
        for (alphabetical, title) in [(false, "Recent"), (true, "A–Z")] {
            sort = sort.child(
                page_filter(title, alphabetical == notes.alphabetical, self.accent)
                    .id(("note-sort", alphabetical as usize))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if b.notes.alphabetical != alphabetical {
                            b.notes.alphabetical = alphabetical;
                            b.notes.layout_revision += 1;
                            cx.notify()
                        }
                    })),
            );
        }
        let mut view = row().gap(px(2.));
        for (cards, title, path) in [
            (false, "List", "M2 3h1m3 0h8M2 8h1m3 0h8M2 13h1m3 0h8"),
            (
                true,
                "Cards",
                "M2 2h4.5v4.5H2ZM9.5 2H14v4.5H9.5ZM2 9.5h4.5V14H2ZM9.5 9.5H14V14H9.5Z",
            ),
        ] {
            let active = cards == notes.cards;
            let path = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path d="{path}" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
            );
            let glyph = svg()
                .size(px(15.))
                .text_color(rgb(if active { self.accent.light } else { MUTED }))
                .data(path.as_bytes());
            view = view.child(
                button_base()
                    .gap(px(6.))
                    .px(px(8.))
                    .id(("note-view", cards as usize))
                    .bg(rgb(if active { self.accent.dark } else { BG }))
                    .child(glyph)
                    .child(label(
                        title,
                        if active { self.accent.light } else { MUTED },
                        13.,
                    ))
                    .when(!active, |el| {
                        el.hover(|s| s.bg(rgb(HOVER)))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.notes.cards = cards;
                                b.notes.layout_revision += 1;
                                cx.notify()
                            }))
                    }),
            );
        }
        let clear = dismiss()
            .id("clear-note-search")
            .on_click(cx.listener(|b, _, _, cx| {
                b.notes.query.clear();
                b.autofocus = Some(Field::NotesSearch);
                cx.notify()
            }));
        let search = row()
            .min_w(px(180.))
            .flex_1()
            .gap(px(5.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(self.input(Field::NotesSearch)),
            )
            .child(
                div()
                    .w(px(BUTTON_HEIGHT))
                    .flex_none()
                    .when(!notes.query.is_empty(), |el| el.child(clear)),
            );
        page = page.child(
            row().gap(px(12.)).flex_wrap().child(search).child(
                row()
                    .gap(px(12.))
                    .child(sort)
                    .child(div().h(px(18.)).w(px(1.)).bg(rgb(LINE)))
                    .child(view),
            ),
        );
        let visible = notes.visible_notes();
        if visible.is_empty() {
            return page.child(
                card()
                    .items_center()
                    .p(px(32.))
                    .gap(px(6.))
                    .child(motion::emblem("search", self.accent))
                    .child(heading("No matching notes"))
                    .child(label("Try another title or phrase.", MUTED, 13.)),
            );
        }
        let columns = if width >= 900. {
            3
        } else if width >= 610. {
            2
        } else {
            1
        };
        let mut groups = col().gap(px(GAP)).flex_none();
        for pinned in [true, false] {
            let mut list = if notes.cards {
                div().grid().grid_cols(columns).gap(px(12.))
            } else {
                card().when(pinned, |el| el.border_color(rgb(self.accent.base)))
            };
            let mut count = 0;
            for doc in visible.iter().filter(|d| d.pinned == pinned) {
                list = if visible.len() > 20 {
                    let content = (notes.cards, columns, count > 0, doc.failed);
                    list.child(lazily(("note", doc.id), content, || {
                        self.note_entry(doc, count, cx).into_any_element()
                    }))
                } else {
                    list.child(self.note_entry(doc, count, cx))
                };
                count += 1;
            }
            if count != 0 {
                let title = if pinned {
                    "Pinned"
                } else if notes.alphabetical {
                    "Notes A–Z"
                } else {
                    "Recent notes"
                };
                groups = groups.child(
                    col()
                        .gap(px(8.))
                        .flex_none()
                        .child(section_title(title, count))
                        .child(list),
                );
            }
        }
        if cx.reduce_motion() {
            page.child(groups)
        } else {
            page.child(motion::page(groups, notes.layout_revision))
        }
    }

    fn note_entry(
        &self,
        doc: &Document,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = doc.id;
        let name = doc.name();
        let accent = self.accent;
        let pinned = doc.pinned;
        let cards = self.notes.cards;
        let pin = ghost()
            .id(("note-pin", id as usize))
            .size(px(26.))
            .px_0()
            .child(icon("pin", if pinned { accent.light } else { DIM }))
            .side_tip(format!("note-pin-{id}"), self, cx, move || {
                tooltip_label(if pinned { "Unpin" } else { "Pin" }, FG)
            })
            .on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                b.hover_tip(&format!("note-pin-{id}"), false, cx);
                if !b.notes.toggle_pin(id) {
                    b.error = Some("Could not update the pin.");
                }
                cx.notify()
            }));
        let more = ghost()
            .id(("note-actions", id as usize))
            .size(px(26.))
            .gap(px(3.))
            .px_0()
            .children((0..3).map(|_| dot(MUTED).size(px(3.))))
            .on_click(cx.listener(move |b, _, window, cx| {
                cx.stop_propagation();
                b.notes.actions = Some(Actions {
                    id,
                    position: window.mouse_position(),
                    confirming: false,
                    in_editor: false,
                });
                cx.notify()
            }));
        let title = || {
            label(name.clone(), FG, 14.)
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .min_w_0()
        };
        let bar = row()
            .gap(px(4.))
            .flex_none()
            .when(cards, |el| el.child(title().flex_1()))
            .when(doc.failed, |el| el.child(label("Unsaved", RED, 12.)))
            .child(pin)
            .child(more);
        let source = excerpt(&doc.body);
        let surface = if cards {
            let preview = if source.is_empty() {
                label("Empty note", DIM, 13.)
            } else {
                markdown::body(source)
            };
            col()
                .h(px(174.))
                .gap(px(10.))
                .border_1()
                .border_color(rgb(if pinned { accent.base } else { LINE }))
                .rounded(px(CARD_RADIUS))
                .p(px(14.))
                .child(bar)
                .child(div().overflow_hidden().min_h_0().flex_1().child(preview))
        } else {
            let summary = doc.summary.get_or_init(|| live::project(source, None).text);
            let first = summary
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("Empty note");
            row()
                .gap(px(14.))
                .px(px(16.))
                .py(px(12.))
                .when(index > 0, |el| el.border_t_1().border_color(rgb(LINE)))
                .child(icon("note", accent.light))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(title())
                        .child(label(first.to_owned(), MUTED, 13.).truncate()),
                )
                .child(bar)
        };
        surface
            .min_w_0()
            .overflow_hidden()
            .id(("note", id as usize))
            .bg(rgb(if pinned {
                accent.dark
            } else if cards {
                SURFACE
            } else {
                BG
            }))
            .cursor_pointer()
            .hover(move |el| {
                let el = el.bg(rgb(HOVER));
                if cards {
                    el.border_color(rgb(accent.light))
                } else {
                    el
                }
            })
            .on_drag(chat::flow::Source::Note(id), chat::flow::drag)
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                    b.notes.actions = Some(Actions {
                        id,
                        position: e.position,
                        confirming: false,
                        in_editor: false,
                    });
                    cx.stop_propagation();
                    cx.notify()
                }),
            )
            .on_middle(cx, {
                let name = name.clone();
                move |b, _cx| b.tabs.background_note(id, name.clone())
            })
            .on_click(cx.listener(move |b, _, _, cx| {
                b.tabs.open_note(id, name.clone());
                cx.notify()
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_and_sort_preserve_recency() {
        let mut notes = State::init(Connection::open_in_memory().unwrap()).unwrap();
        let a = notes.insert("Alpha".into(), "Lösung".into()).unwrap();
        let b = notes.insert("Lösung".into(), String::new()).unwrap();
        notes.query = "  LÖSUNG ".into();
        assert_eq!(notes.visible_notes()[0].id, b);
        notes.alphabetical = true;
        assert_eq!(notes.visible_notes()[0].id, a);
        assert_eq!(notes.documents[0].id, b);
        notes.query = "missing".into();
        assert!(notes.visible_notes().is_empty());
    }
    #[test]
    fn previews_bound_lines_and_preserve_utf8() {
        assert_eq!(excerpt("  a\nb\nc\nd\ne\nf\ng"), "a\nb\nc\nd\ne\nf");
        assert_eq!(excerpt(&format!("{}🌿", "a".repeat(359))).len(), 359);
    }
}
