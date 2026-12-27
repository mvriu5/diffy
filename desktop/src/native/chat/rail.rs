use super::*;

const ROW_HEIGHT: f32 = 36.;

// Keep only identifiers for conversations. The list builds controls and tooltips
// for visible rows, even when a profile has years of saved conversations.
enum Item {
    Heading {
        key: String,
        title: String,
        count: usize,
        folded: bool,
        unread: bool,
        waiting: bool,
    },
    Chat(u64),
}

impl Board {
    pub(crate) fn chat_rail(&self, cx: &mut Context<Self>) -> Div {
        let rail = &self.chat.rail;
        let searching = !rail.query.trim().is_empty();
        let mut items = Vec::new();
        for group in self.chat.chat_groups(&rail.query) {
            let folded = self.chat.rail_collapsed(&group.key, group.archive);
            items.push(Item::Heading {
                key: group.key,
                title: group.title,
                count: group.threads.len(),
                folded,
                unread: folded && group.threads.iter().any(|t| t.unread),
                waiting: folded && group.threads.iter().any(|t| t.waiting()),
            });
            if !folded {
                items.extend(group.threads.iter().map(|t| Item::Chat(t.id)));
            }
        }
        if let Some(id) = rail.reveal.take()
            && let Some(i) = items
                .iter()
                .position(|item| matches!(item, Item::Chat(n) if *n == id))
        {
            rail.scroll.scroll_to_item(i, gpui::ScrollStrategy::Center);
        }

        let header = col()
            .flex_none()
            .px(px(10.))
            .pt(px(8.))
            .pb(px(10.))
            .gap(px(8.))
            .child(
                row()
                    .justify_between()
                    .pl(px(4.))
                    .child(heading("Chats"))
                    .child(
                        ghost()
                            .id("collapse-chat-rail")
                            .size(px(26.))
                            .px_0()
                            .child(icon("left", MUTED).size(px(16.)))
                            .side_tip("collapse-chat-rail", self, cx, || {
                                tooltip_label("Hide chat sidebar", FG)
                            })
                            .on_click(cx.listener(|b, _, _, cx| b.toggle_chat_rail(cx))),
                    ),
            )
            .child(
                button_base()
                    .id("new-rail-chat")
                    .justify_start()
                    .gap(px(8.))
                    .bg(rgb(self.accent.dark))
                    .hover(|s| s.bg(rgb(ACTIVE)))
                    .child(icon("plus", self.accent.light))
                    .child(label("New chat", FG, 13.))
                    .on_click(cx.listener(|b, _, _, cx| b.new_chat(cx))),
            )
            .child(
                row()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.input(Field::ChatFilter)),
                    )
                    .when(!rail.query.is_empty(), |el| {
                        el.child(
                            ghost()
                                .id("clear-chat-filter")
                                .size(px(24.))
                                .px_0()
                                .child(icon("close", MUTED).size(px(14.)))
                                .side_tip("clear-chat-filter", self, cx, || {
                                    tooltip_label("Clear search", FG)
                                })
                                .on_click(cx.listener(|b, _, _, cx| {
                                    b.chat.rail.query.clear();
                                    b.reset_rail_scroll();
                                    b.autofocus = Some(Field::ChatFilter);
                                    cx.notify();
                                })),
                        )
                    }),
            );

        let mut list = div().flex_1().min_h_0().px(px(6.)).pb(px(6.));
        if items.is_empty() {
            let message = if searching {
                "No matching chats"
            } else {
                "No chats yet"
            };
            list = list.child(label(message, MUTED, 13.).p(px(10.)));
        } else {
            list = list.child(
                gpui::uniform_list(
                    "chat-rail-list",
                    items.len(),
                    cx.processor(move |b, range: std::ops::Range<usize>, _, cx| {
                        range.map(|i| b.rail_item(&items[i], cx)).collect()
                    }),
                )
                .track_scroll(&rail.scroll)
                .size_full(),
            );
        }
        let mut sidebar = col()
            .size_full()
            .min_w_0()
            .bg(rgb(SURFACE))
            .child(header)
            .child(list);
        if self.chat.draft.menu == "recent"
            && let Some(chat) = self.chat.get(self.chat.target_id)
        {
            sidebar = sidebar.child(self.rail_menu(chat, cx));
        }
        sidebar
    }

    fn rail_item(&self, item: &Item, cx: &mut Context<Self>) -> gpui::AnyElement {
        match item {
            Item::Heading {
                key,
                title,
                count,
                folded,
                unread,
                waiting,
            } => {
                let glyph = match key.as_str() {
                    "archive" => "archive",
                    "general" => "discussion",
                    _ => "folder",
                };
                let id = format!("chat-group-{key}");
                let searching = !self.chat.rail.query.trim().is_empty();
                row()
                    .id(gpui::SharedString::from(id.clone()))
                    .h(px(ROW_HEIGHT))
                    .px(px(8.))
                    .gap(px(6.))
                    .rounded(px(BUTTON_RADIUS))
                    .when(!searching, |el| {
                        let key = key.clone();
                        el.cursor_pointer()
                            .hover(|s| s.bg(rgb(HOVER)))
                            .child(motion::chevron(!folded, MUTED))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.toggle_chat_group(&key, cx);
                            }))
                    })
                    .child(icon(glyph, MUTED).size(px(14.)))
                    .child(
                        label(title.clone(), MUTED, 12.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .when(*waiting, |el| el.child(icon("alert", GOLD).size(px(13.))))
                    .when(*unread, |el| el.child(dot(self.accent.light).size(px(6.))))
                    .child(label(count.to_string(), DIM, 12.).flex_none())
                    .when_some(key.strip_prefix("path:"), |el, path| {
                        el.side_tip(id, self, cx, || {
                            tooltip_panel()
                                .child(label(path.to_owned(), FG, 12.).whitespace_normal())
                        })
                    })
                    .into_any_element()
            }
            Item::Chat(id) => match self.chat.get(*id) {
                Some(chat) => self.rail_chat(chat, cx).into_any_element(),
                None => div().h(px(ROW_HEIGHT)).into_any_element(),
            },
        }
    }

    fn rail_chat(&self, chat: &Thread, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let id = chat.id;
        let selected = self.tabs.thread_id() == Some(id);
        let (rank, status, tint) = chat.agent_status();
        let mut marker = row().w(px(16.)).flex_none().justify_center();
        if rank == 0 {
            marker = marker.child(icon("alert", tint).size(px(14.)));
        } else if rank == 1 {
            marker = marker.child(Refresh::loading(13.));
        } else {
            let (glyph, color) = if chat.outcome == Some(false)
                || chat.turns.last().is_some_and(|t| t.interrupted)
            {
                ("alert", GOLD)
            } else if chat.temporary {
                ("clock", MUTED)
            } else if chat.mode == Mode::Agent && (rank == 2 || status != "Idle") {
                ("check", GREEN)
            } else {
                ("discussion", if selected { self.accent.light } else { DIM })
            };
            marker = marker.child(icon(glyph, color).size(px(14.)));
        }
        let mut info = col().flex_1().min_w_0().child(
            label(chat.title.clone(), FG, 13.)
                .line_height(px(17.))
                .when(chat.unread, |el| el.font_weight(FontWeight::SEMIBOLD))
                .truncate(),
        );
        if rank <= 1 {
            let detail = chat
                .agent_activity()
                .filter(|_| rank == 1)
                .map(interface::activity_label)
                .unwrap_or(status);
            info = info.child(
                label(detail.to_owned(), tint, 11.)
                    .line_height(px(14.))
                    .truncate(),
            );
        }

        row()
            .id(("rail-chat", id))
            .h(px(ROW_HEIGHT))
            .pl(px(24.))
            .pr(px(9.))
            .gap(px(7.))
            .rounded(px(BUTTON_RADIUS))
            .cursor_pointer()
            .when(selected, |el| el.bg(rgb(self.accent.dark)))
            .when(!selected, |el| el.hover(|s| s.bg(rgb(HOVER))))
            .child(marker)
            .child(info)
            .when(chat.unread, |el| {
                el.child(dot(self.accent.light).size(px(7.)))
            })
            .when(self.chat.draft.menu != "recent", |el| {
                el.side_tip(format!("rail-chat-{id}"), self, cx, || {
                    tooltip_panel()
                        .child(label(chat.title.clone(), FG, 13.).whitespace_normal())
                        .child(label(status, tint, 12.))
                        .when_some(chat.worktree_label(), |el, name| {
                            el.child(label(name, MUTED, 12.).whitespace_normal())
                        })
                        .when_some(chat.tree.as_ref(), |el, tree| {
                            el.child(
                                label(tree.path.display().to_string(), MUTED, 12.)
                                    .whitespace_normal(),
                            )
                        })
                })
            })
            .on_drag(flow::Source::Chat(id), flow::drag)
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                    b.chat.menu_position = e.position;
                    b.chat.target_id = id;
                    b.chat.draft.menu = "recent";
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_tab_click(cx, move |b, mode, cx| b.open_chat(id, mode, cx))
    }

    fn rail_menu(&self, chat: &Thread, cx: &mut Context<Self>) -> Div {
        let id = chat.id;
        let mut menu = context_list("rail-chat-menu")
            .on_mouse_down_out(cx.listener(move |b, _, _, cx| {
                if b.chat.draft.menu == "recent" && b.chat.target_id == id {
                    b.chat.draft.menu = "";
                    cx.notify();
                }
            }))
            .child(
                context_option("open-chat-tab", "open-external", "Open in new tab").on_click(
                    cx.listener(move |b, _, _, cx| {
                        b.chat.draft.menu = "";
                        b.dedicated_chat(id, cx);
                    }),
                ),
            );
        if let Some(tree) = &chat.tree {
            let name = tree.project.name.clone();
            menu = menu.child(
                context_option("rail-changes", "branch", "View changes").on_tab_click(
                    cx,
                    move |b, mode, cx| {
                        b.chat.draft.menu = "";
                        match mode {
                            TabMode::Background => b.background_changes(id, None),
                            TabMode::Foreground => {
                                b.tabs.changes(id, name.clone());
                                b.populate_changes(None);
                            }
                        }
                        cx.notify();
                    },
                ),
            );
        }
        let pr = if chat.pr.is_empty() {
            &chat.target_pr
        } else {
            &chat.pr
        };
        for (key, caption, url) in [
            ("issue", "Open issue", &chat.origin_issue),
            ("pr", "Open PR", pr),
        ] {
            if !url.is_empty() {
                let url = url.clone();
                menu = menu.child(context_option(key, key, caption).on_tab_click(
                    cx,
                    move |b, mode, cx| {
                        b.chat.draft.menu = "";
                        b.open_target(&url, mode, cx);
                        cx.notify();
                    },
                ));
            }
        }
        let archived = chat.archived;
        for (key, glyph, caption, disabled) in [
            ("rename", "pencil", "Rename", false),
            (
                "archive",
                "archive",
                if archived { "Unarchive" } else { "Archive" },
                !archived && !chat.can_archive(),
            ),
            ("delete", "trash", "Delete", chat.busy),
        ] {
            if key == "archive" && chat.temporary {
                continue;
            }
            menu = menu.child(
                context_option(key, glyph, caption)
                    .when(disabled, |el| el.opacity(0.45).cursor_default())
                    .when(!disabled, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            b.chat.draft.menu = "";
                            if key == "archive" {
                                b.archive_chat(id, !archived, cx);
                            } else {
                                b.chat_action(id, key, cx);
                            }
                        }))
                    }),
            );
        }
        context_popup(self.chat.menu_position, menu)
    }
}

#[test]
#[ignore = "requires a desktop graphics session"]
fn chat_rail_search_archive_and_new_chat() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("rail.json");
    let finished = Arc::new(AtomicBool::new(false));
    let done = finished.clone();
    gpui_platform::application().run(move |cx| {
        let board = cx.new(|cx| {
            let mut b = Board {
                focus: Some(cx.focus_handle()),
                chat: State::load(file),
                api: Some(Arc::new(api::test_backend("test"))),
                ..Default::default()
            };
            b.init_fields(cx);
            b.chat.store.threads = (1..=64)
                .map(|id| Thread {
                    id,
                    title: format!("Conversation {id}"),
                    ..Default::default()
                })
                .collect();
            b.chat.get_mut(64).unwrap().turns.push(Turn::request(
                "Find this message".into(),
                &[],
                &[],
            ));
            b.open_chat(64, TabMode::Foreground, cx);
            b
        });
        let page = board.clone();
        let opened = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1200.), px(760.)),
                    cx,
                ))),
                ..Default::default()
            },
            move |_, _| page,
        );
        cx.spawn(async move |cx| {
            let handle: gpui::AnyWindowHandle = opened.await.unwrap().into();
            // Ensure the hidden window has received its native size before measuring the list.
            handle
                .update(cx, |_, window, _| window.resize(size(px(900.), px(560.))))
                .unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            handle
                .update(cx, |_, window, cx| {
                    let draw = |window: &mut Window, cx: &mut App| {
                        window.refresh();
                        window.draw(cx).clear(cx);
                    };
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        assert_eq!(b.tabs.chat_id(), Some(64));
                        assert!(
                            b.chat.rail.scroll.is_scrollable(),
                            "window {:?}, sidebar {}, list {:?}",
                            window.viewport_size(),
                            b.docked_chat_width(window),
                            b.chat.rail.scroll.0.borrow().last_item_size
                        );
                        b.toggle_chat_group("general", cx);
                        assert!(b.chat.rail_collapsed("general", false));
                    });
                    draw(window, cx);
                    board.update(cx, |b, _| {
                        b.chat.rail.query = "this message".into();
                        b.reset_rail_scroll();
                        assert!(!b.chat.rail_collapsed("general", false));
                        let groups = b.chat.chat_groups(&b.chat.rail.query);
                        assert_eq!(groups[0].threads.len(), 1);
                        assert_eq!(groups[0].threads[0].id, 64);
                        b.chat.target_id = 64;
                        b.chat.draft.menu = "recent";
                        b.chat.menu_position = gpui::point(px(50.), px(150.));
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        assert!(b.dismiss_chat_popup(cx));
                        b.archive_chat(64, true, cx);
                        assert_ne!(b.tabs.chat_id(), Some(64));
                        assert!(b.chat.chat_groups(&b.chat.rail.query)[0].archive);
                        assert!(!b.chat.rail_collapsed("archive", true));
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        b.chat.draft.prompt = "Unsent".into();
                        b.new_chat(cx);
                        assert!(b.chat.rail_collapsed("archive", true));
                        assert!(b.chat.rail_collapsed("general", false));
                        assert!(b.chat.rail.query.is_empty());
                        assert_eq!(b.tabs.chat_id(), Some(0));
                        assert_eq!(b.conversation().prompt, "Unsent");
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        b.open_chat(2, TabMode::Foreground, cx);
                        b.chat_mut().prompt = "B".into();
                        b.open_chat(1, TabMode::Foreground, cx);
                        b.chat_mut().prompt = "A".into();
                        b.toggle_chat_rail(cx);
                        assert_eq!(b.docked_chat_width(window), 0.);
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        b.visit_section(5, cx);
                        assert!(!b.showing_chat());
                        assert_eq!(b.docked_chat_width(window), 0.);
                        b.visit_section(4, cx);
                        assert_eq!(b.tabs.chat_id(), Some(1));
                        assert_eq!(b.conversation().prompt, "A");
                        assert!(b.docked_chat_width(window) > 0.);
                        b.dedicated_chat(2, cx);
                        assert_eq!(b.conversation().prompt, "B");
                        assert_eq!(b.tabs.shared_chat_id(), Some(1));
                    });
                    draw(window, cx);
                    window.resize(size(px(620.), px(560.)));
                })
                .unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            handle
                .update(cx, |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                    board.update(cx, |b, cx| {
                        assert_eq!(b.docked_chat_width(window), 0.);
                        b.toggle_chat_rail(cx);
                        assert!(b.chat.rail.drawer);
                        b.toggle_chat_group("general", cx);
                    });
                    window.refresh();
                    window.draw(cx).clear(cx);
                    board.update(cx, |b, cx| {
                        assert!(b.chat.rail.scroll.is_scrollable());
                        b.open_chat(1, TabMode::Foreground, cx);
                        assert!(!b.chat.rail.drawer);
                        assert_eq!(b.conversation().prompt, "A");
                    });
                    done.store(true, Ordering::Relaxed);
                })
                .unwrap();
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(finished.load(Ordering::Relaxed));
}
