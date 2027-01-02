use super::*;

const ROW_HEIGHT: f32 = 42.;

fn rail_activity<'a>(chat: &'a Thread, rank: u8, status: &'a str) -> (Option<&'a str>, bool) {
    if rank != 1 {
        return ((rank == 0).then_some(status), false);
    }
    if chat.paused() {
        return (Some("Paused"), false);
    }
    if chat.stopping() {
        return (Some("Stopping"), false);
    }
    if chat.cancel.is_none() {
        return (Some(status), chat.busy);
    }
    let detail = chat
        .agent_activity()
        .map(interface::activity_label)
        .unwrap_or(if chat.partial.text.is_empty() {
            "Thinking"
        } else {
            "Responding"
        });
    (Some(detail), true)
}

// Keep only identifiers for conversations. The list builds controls and tooltips
// for visible rows, even when a profile has years of saved conversations.
#[derive(Clone)]
struct ProjectDrag(String, String);
impl Render for ProjectDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tooltip_panel().child(label(self.1.clone(), FG, 13.).max_w(px(220.)).truncate())
    }
}

enum Item {
    Heading {
        key: String,
        title: String,
        folded: bool,
        unread: bool,
        waiting: bool,
    },
    Chat(u64, usize),
}

impl Board {
    pub(crate) fn chat_rail(&self, cx: &mut Context<Self>) -> Div {
        let rail = &self.chat.rail;
        let mut items = Vec::new();
        for group in self.chat.chat_groups() {
            let folded = self.chat.rail_collapsed(&group.key, group.archive);
            items.push(Item::Heading {
                key: group.key,
                title: group.title,
                folded,
                unread: folded && group.threads.iter().any(|t| t.unread),
                waiting: folded && group.threads.iter().any(|t| t.waiting()),
            });
            if !folded {
                let mut depths = HashMap::new();
                for t in group.threads {
                    let depth = t
                        .parent
                        .as_ref()
                        .and_then(|p| depths.get(&p.id))
                        .map_or(0, |d: &usize| d + 1);
                    depths.insert(t.id, depth);
                    items.push(Item::Chat(t.id, depth));
                }
            }
        }
        if let Some(id) = rail.reveal.take()
            && let Some(i) = items
                .iter()
                .position(|item| matches!(item, Item::Chat(n, _) if *n == id))
        {
            rail.scroll.scroll_to_item(i, gpui::ScrollStrategy::Center);
        }

        let header = row()
            .flex_none()
            .px(px(10.))
            .py(px(8.))
            .gap(px(2.))
            .child(heading("Chats").pl(px(4.)).flex_1())
            .child(
                ghost()
                    .id("new-rail-project")
                    .size(px(26.))
                    .px_0()
                    .child(icon("folder", FG).size(px(15.)))
                    .side_tip("new-rail-project", self, cx, || {
                        tooltip_label("New project", FG)
                    })
                    .on_click(cx.listener(|b, _, window, cx| {
                        b.chat.rail.project_name.clear();
                        b.chat.rail.project_folder = None;
                        b.chat.rail.project_error = None;
                        b.chat.menu_position = window.mouse_position();
                        b.chat.draft.menu = "rail-create";
                        b.autofocus = Some(Field::RailProjectName);
                        cx.notify();
                    })),
            )
            .child(
                ghost()
                    .id("new-rail-chat")
                    .size(px(26.))
                    .px_0()
                    .child(icon("plus", FG).size(px(14.)))
                    .side_tip("new-rail-chat", self, cx, || tooltip_label("New chat", FG))
                    .on_click(cx.listener(|b, _, _, cx| b.new_chat(cx))),
            )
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
            );

        let mut list = div().flex_1().min_h_0().px(px(6.)).pb(px(6.));
        if items.is_empty() {
            let message = "No chats yet";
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
        if matches!(self.chat.draft.menu, "recent" | "rail-move")
            && let Some(chat) = self.chat.get(self.chat.target_id)
        {
            sidebar = sidebar.child(self.rail_menu(chat, cx));
        }
        if matches!(
            self.chat.draft.menu,
            "rail-project" | "rail-remove" | "rail-create"
        ) {
            sidebar = sidebar.child(self.rail_project_menu(cx));
        }
        sidebar
    }

    fn rail_item(&self, item: &Item, cx: &mut Context<Self>) -> gpui::AnyElement {
        match item {
            Item::Heading {
                key,
                title,
                folded,
                unread,
                waiting,
            } => {
                let glyph = match key.as_str() {
                    "archive" => "archive",
                    _ => self
                        .chat
                        .store
                        .rail
                        .projects
                        .get(key)
                        .map(|p| p.icon.as_str())
                        .filter(|i| !i.is_empty())
                        .unwrap_or("folder"),
                };
                let id = format!("chat-group-{key}");
                row()
                    .id(gpui::SharedString::from(id.clone()))
                    .group(id.clone())
                    .w_full()
                    .min_w_0()
                    .h(px(ROW_HEIGHT))
                    .px(px(8.))
                    .gap(px(6.))
                    .cursor_pointer()
                    .on_click(cx.listener({
                        let key = key.clone();
                        move |b, _, _, cx| b.toggle_chat_group(&key, cx)
                    }))
                    .when(key != "general", |el| {
                        el.child(icon(glyph, MUTED).size(px(14.)))
                    })
                    .when(key != "archive", |el| {
                        let target = key.clone();
                        let accent = self.accent.light;
                        el.drag_over(move |s, source: &flow::Source, _, _| {
                            if matches!(source, flow::Source::Chat(_)) {
                                s.border_b_1().border_color(rgb(accent))
                            } else {
                                s
                            }
                        })
                        .on_drop(cx.listener(
                            move |b, source: &flow::Source, _, cx| {
                                if let flow::Source::Chat(id) = source {
                                    b.move_rail_chat(*id, &target, cx);
                                }
                            },
                        ))
                    })
                    .child(
                        label(title.clone(), MUTED, 12.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .group_hover(id.clone(), |s| s.text_color(rgb(FG)))
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .when(*waiting, |el| el.child(icon("alert", GOLD).size(px(13.))))
                    .when(*unread, |el| el.child(dot(self.accent.light).size(px(6.))))
                    .when(organize::is_project(key), |el| {
                        let group = key.clone();
                        let button = format!("new-chat-{group}");
                        el.child(
                            ghost()
                                .id(gpui::SharedString::from(button.clone()))
                                .size(px(22.))
                                .px_0()
                                .child(icon("plus", MUTED).size(px(14.)))
                                .side_tip(button, self, cx, || {
                                    tooltip_label("New chat in this project", FG)
                                })
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    cx.stop_propagation();
                                    b.create_chat(Some(&group), cx);
                                })),
                        )
                    })
                    .child(motion::chevron(!folded, MUTED))
                    .when(organize::is_project(key), |el| {
                        let path = key.strip_prefix("path:").unwrap_or(title);
                        let key = key.clone();
                        let title = title.clone();
                        let target = key.clone();
                        let accent = self.accent.light;
                        el.on_drag(ProjectDrag(key.clone(), title.clone()), |d, _, _, cx| {
                            cx.new(|_| d.clone())
                        })
                        .drag_over(move |s, _: &ProjectDrag, _, _| {
                            s.border_b_1().border_color(rgb(accent))
                        })
                        .on_drop(cx.listener(move |b, project: &ProjectDrag, _, cx| {
                            if b.chat.reorder_projects(&project.0, &target) {
                                b.save_chat();
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                                b.chat.rail.project_key = key.clone();
                                b.chat.rail.project_name = title.clone();
                                b.chat.menu_position = e.position;
                                b.chat.draft.menu = "rail-project";
                                b.autofocus = Some(Field::RailProjectName);
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .side_tip(id, self, cx, || {
                            tooltip_panel()
                                .child(label(path.to_owned(), FG, 12.).whitespace_normal())
                        })
                    })
                    .into_any_element()
            }
            Item::Chat(id, depth) => match self.chat.get(*id) {
                Some(chat) => self.rail_chat(chat, *depth, cx).into_any_element(),
                None => div().h(px(ROW_HEIGHT)).into_any_element(),
            },
        }
    }

    fn rail_chat(
        &self,
        chat: &Thread,
        depth: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let id = chat.id;
        let selected = self.tabs.thread_id() == Some(id);
        let (rank, status, tint) = chat.agent_status();
        let (detail, working) = rail_activity(chat, rank, status);
        let provider = chat
            .followups
            .as_ref()
            .map(|live| live.provider.as_str())
            .unwrap_or_else(|| self.chat_model(chat).0);
        let provider_name = match provider {
            "codex" => Some("Codex"),
            "claude" => Some("Claude Code"),
            "grok" => Some("Grok Build"),
            _ => None,
        };
        let mut marker = row().w(px(16.)).flex_none().justify_center();
        if rank == 0 {
            marker = marker.child(icon("alert", tint).size(px(14.)));
        } else if working {
            marker = marker.child(Refresh::loading(15.));
        } else if rank == 1 {
            marker = marker.child(icon("clock", MUTED).size(px(14.)));
        } else {
            let (glyph, color) = if chat.outcome == Some(false)
                || chat.turns.last().is_some_and(|t| t.interrupted)
            {
                ("alert", GOLD)
            } else if chat.mode == Mode::Agent && (rank == 2 || status != "Idle") {
                ("check", GREEN)
            } else {
                ("discussion", if selected { self.accent.light } else { DIM })
            };
            marker = marker.child(icon(glyph, color).size(px(14.)));
        }
        let mut info = col().flex_1().min_w_0().overflow_hidden().child(
            label(chat.title.clone(), FG, 13.)
                .w_full()
                .min_w_0()
                .line_height(px(17.))
                .when(chat.unread, |el| el.font_weight(FontWeight::SEMIBOLD))
                .truncate(),
        );
        if provider_name.is_some() || detail.is_some() {
            let mut meta = row().w_full().min_w_0().gap(px(4.)).line_height(px(14.));
            if let Some(name) = provider_name {
                meta = meta
                    .child(settings::provider_mark(provider).size(px(12.)).flex_none())
                    .child(label(name, MUTED, 11.).flex_none());
            }
            if let Some(detail) = detail {
                meta = meta
                    .when(provider_name.is_some(), |el| el.child(label("·", DIM, 11.)))
                    .child(
                        label(detail.to_owned(), tint, 11.)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    );
            }
            info = info.child(meta);
        }

        row()
            .id(("rail-chat", id))
            .h(px(ROW_HEIGHT))
            .w_full()
            .min_w_0()
            .pl(px(12. + depth.min(4) as f32 * 14.))
            .relative()
            .when(depth > 0, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(depth.min(4) as f32 * 14. - 2.))
                        .top_0()
                        .h(px(19.))
                        .w(px(9.))
                        .border_l_1()
                        .border_b_1()
                        .border_color(rgb(DIM)),
                )
            })
            .pr(px(9.))
            .gap(px(7.))
            .rounded(px(BUTTON_RADIUS))
            .cursor_pointer()
            .when(selected, |el| el.bg(tinted(self.accent.light, 20)))
            .when(!selected, |el| el.hover(|s| s.bg(rgb(HOVER))))
            .child(info)
            .when(chat.unread, |el| {
                el.child(dot(self.accent.light).size(px(7.)))
            })
            .child(marker)
            .when(self.chat.draft.menu != "recent", |el| {
                el.side_tip(format!("rail-chat-{id}"), self, cx, || {
                    tooltip_panel()
                        .child(label(chat.title.clone(), FG, 13.).whitespace_normal())
                        .child(
                            label(detail.unwrap_or(status).to_owned(), tint, 12.)
                                .whitespace_normal(),
                        )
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
            .on_click(cx.listener(move |b, _, _, cx| b.open_chat(id, TabMode::Foreground, cx)))
    }

    fn pick_project_folder(&mut self, cx: &mut Context<Self>) {
        let owner = self.chat.file.clone();
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let _ = this.update(cx, |b, cx| {
                if b.chat.file == owner && b.chat.draft.menu == "rail-create" {
                    b.chat.rail.project_folder = paths.into_iter().next();
                    b.chat.rail.project_error = None;
                    b.autofocus = Some(Field::RailProjectName);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn save_project_name(&mut self, cx: &mut Context<Self>) {
        let rail = &self.chat.rail;
        if self.chat.draft.menu == "rail-create" {
            let name = rail.project_name.clone();
            let folder = rail.project_folder.clone();
            if let Err(message) = self.chat.add_sidebar_project(&name, folder.as_deref()) {
                self.chat.rail.project_error = Some(message);
                self.autofocus = Some(Field::RailProjectName);
                cx.notify();
                return;
            }
            self.chat
                .rail
                .scroll
                .scroll_to_item(0, gpui::ScrollStrategy::Top);
        } else {
            self.chat
                .store
                .rail
                .projects
                .entry(rail.project_key.clone())
                .or_default()
                .name = rail.project_name.trim().to_owned();
        }
        self.chat.draft.menu = "";
        self.save_chat();
        cx.notify();
    }

    fn rail_project_menu(&self, cx: &mut Context<Self>) -> Div {
        let key = &self.chat.rail.project_key;
        let mut menu = select_list("rail-project-menu", 238.)
            .gap(px(4.))
            .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                if matches!(
                    b.chat.draft.menu,
                    "rail-project" | "rail-remove" | "rail-create"
                ) {
                    b.chat.draft.menu = "";
                    cx.notify();
                }
            }));
        if self.chat.draft.menu == "rail-create" {
            let folder = self.chat.rail.project_folder.as_ref();
            menu = menu
                .w(px(292.))
                .p(px(10.))
                .gap(px(8.))
                .child(heading("New project"))
                .child(self.input(Field::RailProjectName))
                .child(
                    row()
                        .gap(px(4.))
                        .child(
                            context_option(
                                "choose-project-folder",
                                "folder",
                                if folder.is_some() {
                                    "Change folder"
                                } else {
                                    "Choose folder (optional)"
                                },
                            )
                            .flex_1()
                            .on_click(cx.listener(|b, _, _, cx| b.pick_project_folder(cx))),
                        )
                        .when(folder.is_some(), |el| {
                            el.child(
                                ghost()
                                    .id("clear-project-folder")
                                    .size(px(26.))
                                    .px_0()
                                    .child(icon("close", MUTED))
                                    .on_click(cx.listener(|b, _, _, cx| {
                                        b.chat.rail.project_folder = None;
                                        b.chat.rail.project_error = None;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .when_some(folder, |el, path| {
                    el.child(label(path.display().to_string(), MUTED, 12.).truncate())
                })
                .when_some(self.chat.rail.project_error, |el, msg| {
                    el.child(label(msg, RED, 12.).whitespace_normal())
                })
                .child(
                    row()
                        .justify_end()
                        .gap(px(6.))
                        .child(button("Cancel").id("cancel-project").on_click(cx.listener(
                            |b, _, _, cx| {
                                b.chat.draft.menu = "";
                                cx.notify();
                            },
                        )))
                        .child(
                            primary(self.accent, button_base().child("Create project"))
                                .id("create-project")
                                .on_click(cx.listener(|b, _, _, cx| b.save_project_name(cx))),
                        ),
                );
        } else if self.chat.draft.menu == "rail-remove" {
            menu = menu
                .child(
                    label(
                        "Move conversations to Chats? Files and chat history stay intact.",
                        FG,
                        13.,
                    )
                    .whitespace_normal()
                    .p(px(8.)),
                )
                .child(
                    context_option("remove-group", "trash", "Remove from sidebar").on_click(
                        cx.listener(|b, _, _, cx| {
                            let key = b.chat.rail.project_key.clone();
                            let prefs = &mut b.chat.store.rail;
                            prefs.toggled.remove(&key);
                            prefs.toggled.remove("general");
                            prefs.projects.entry(key).or_default().removed = true;
                            b.chat.draft.menu = "";
                            b.save_chat();
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    context_option("cancel-remove", "close", "Cancel").on_click(cx.listener(
                        |b, _, _, cx| {
                            b.chat.draft.menu = "";
                            cx.notify();
                        },
                    )),
                );
        } else {
            let selected = self
                .chat
                .store
                .rail
                .projects
                .get(key)
                .map(|p| p.icon.as_str())
                .filter(|i| !i.is_empty())
                .unwrap_or("folder");
            let mut icons = row().justify_between().px(px(4.));
            for glyph in [
                "folder", "repo", "branch", "command", "spark", "pin", "factory",
            ] {
                let active = glyph == selected;
                icons = icons.child(
                    ghost()
                        .id(gpui::SharedString::from(format!("project-icon-{glyph}")))
                        .size(px(28.))
                        .px_0()
                        .when(active, |el| el.bg(rgb(self.accent.dark)))
                        .child(
                            icon(glyph, if active { self.accent.light } else { MUTED })
                                .size(px(16.)),
                        )
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.chat
                                .store
                                .rail
                                .projects
                                .entry(b.chat.rail.project_key.clone())
                                .or_default()
                                .icon = glyph.into();
                            b.save_chat();
                            cx.notify();
                        })),
                );
            }
            menu = menu
                .child(label("Project name", MUTED, 12.).px(px(6.)).pt(px(5.)))
                .child(
                    row()
                        .gap(px(4.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(self.input(Field::RailProjectName)),
                        )
                        .child(
                            ghost()
                                .id("save-project-name")
                                .size(px(28.))
                                .px_0()
                                .child(icon("check", self.accent.light))
                                .on_click(cx.listener(|b, _, _, cx| b.save_project_name(cx))),
                        ),
                )
                .child(icons);
            let projects: Vec<_> = self
                .chat
                .chat_groups()
                .into_iter()
                .filter(|g| organize::is_project(&g.key))
                .map(|g| g.key)
                .collect();
            if let Some(i) = projects.iter().position(|k| k == key) {
                for (offset, glyph, caption) in
                    [(-1, "arrow-up", "Move up"), (1, "arrow-down", "Move down")]
                {
                    if let Some(target) = i
                        .checked_add_signed(offset)
                        .and_then(|j| projects.get(j))
                        .cloned()
                    {
                        let source = key.clone();
                        menu = menu.child(context_option(glyph, glyph, caption).on_click(
                            cx.listener(move |b, _, _, cx| {
                                b.chat.draft.menu = "";
                                if b.chat.reorder_projects(&source, &target) {
                                    b.save_chat();
                                }
                                cx.notify();
                            }),
                        ));
                    }
                }
            }
            menu = menu.child(
                context_option("ask-remove-group", "trash", "Remove from sidebar").on_click(
                    cx.listener(|b, _, _, cx| {
                        b.chat.draft.menu = "rail-remove";
                        cx.notify();
                    }),
                ),
            );
        }
        context_popup(self.chat.menu_position, menu)
    }

    fn move_rail_chat(&mut self, id: u64, target: &str, cx: &mut Context<Self>) {
        self.chat.draft.menu = "";
        if self.chat.move_sidebar_chat(id, target) {
            self.save_chat();
        }
        cx.notify();
    }

    fn move_menu(&self, chat: &Thread, cx: &mut Context<Self>) -> Div {
        let id = chat.id;
        let mut menu = select_list("rail-move-menu", 238.)
            .max_h(px(320.))
            .overflow_y_scroll()
            .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                if b.chat.draft.menu == "rail-move" {
                    b.chat.draft.menu = "";
                    cx.notify();
                }
            }))
            .child(label("Move to", MUTED, 12.).p(px(8.)));
        for group in self.chat.move_targets().into_iter().filter(|g| !g.archive) {
            let current = group.threads.iter().any(|t| t.id == id);
            let key = group.key;
            let glyph = self
                .chat
                .store
                .rail
                .projects
                .get(&key)
                .map(|p| p.icon.as_str())
                .filter(|i| !i.is_empty())
                .unwrap_or("folder");
            menu = menu.child(
                select_option(gpui::SharedString::from(format!("move-to-{key}")), current)
                    .when(key != "general", |el| {
                        el.child(icon(glyph, MUTED).size(px(14.)))
                    })
                    .child(label(group.title, FG, 13.).min_w_0().flex_1().truncate())
                    .when(current, |el| {
                        el.child(icon("check", self.accent.light).size(px(14.)))
                    })
                    .on_click(cx.listener(move |b, _, _, cx| b.move_rail_chat(id, &key, cx))),
            );
        }
        context_popup(self.chat.menu_position, menu)
    }

    fn rail_menu(&self, chat: &Thread, cx: &mut Context<Self>) -> Div {
        let id = chat.id;
        if self.chat.draft.menu == "rail-move" {
            return self.move_menu(chat, cx);
        }
        let mut menu =
            context_list("rail-chat-menu").on_mouse_down_out(cx.listener(move |b, _, _, cx| {
                if b.chat.draft.menu == "recent" && b.chat.target_id == id {
                    b.chat.draft.menu = "";
                    cx.notify();
                }
            }));
        if self
            .chat
            .move_targets()
            .iter()
            .any(|g| !g.archive && !g.threads.iter().any(|t| t.id == id))
        {
            menu = menu.child(context_option("move-chat", "folder", "Move to…").on_click(
                cx.listener(|b, _, _, cx| {
                    b.chat.draft.menu = "rail-move";
                    cx.notify();
                }),
            ));
        }
        if let Some(key) = chat.project_key().filter(|key| {
            self.chat
                .store
                .rail
                .projects
                .get(key)
                .is_some_and(|p| p.removed)
        }) {
            menu = menu.child(
                context_option("restore-group", "folder", "Restore project").on_click(cx.listener(
                    move |b, _, _, cx| {
                        if let Some(style) = b.chat.store.rail.projects.get_mut(&key) {
                            style.removed = false;
                        }
                        b.chat.draft.menu = "";
                        b.save_chat();
                        cx.notify();
                    },
                )),
            );
        }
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
fn rail_shows_live_work_only_while_running() {
    fn activity(chat: &Thread) -> (Option<&str>, bool) {
        let (rank, status, _) = chat.agent_status();
        rail_activity(chat, rank, status)
    }

    let mut chat = Thread::default();
    assert_eq!(activity(&chat), (None, false));
    chat.cancel = Some(Arc::new(AtomicBool::new(false)));
    assert_eq!(activity(&chat), (Some("Thinking"), true));
    chat.partial.status("Lese Datei");
    chat.partial.active = true;
    assert_eq!(activity(&chat), (Some("Reading file"), true));
    chat.pending_input = true;
    assert_eq!(activity(&chat), (Some("Reply needed"), false));
    chat.pending_input = false;
    chat.cancel.as_ref().unwrap().store(true, Ordering::Relaxed);
    assert_eq!(activity(&chat), (Some("Stopping"), false));
    chat.cancel = None;
    assert_eq!(activity(&chat), (None, false));
    chat.busy = true;
    assert_eq!(activity(&chat), (Some("Running Git"), true));
}

#[test]
#[ignore = "requires a desktop graphics session"]
fn chat_rail_archive_and_new_chat() {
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
                        b.chat.draft.menu = "rail-create";
                        b.chat.rail.project_name = " Ideas ".into();
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        b.save_project_name(cx);
                        assert_eq!(b.chat.chat_groups()[0].title, "Ideas");
                        assert!(b.chat.chat_groups()[0].threads.is_empty());
                    });
                    draw(window, cx);
                    board.update(cx, |b, _| {
                        b.chat.rail.project_key = "path:demo".into();
                        b.chat.rail.project_name = " Studio ".into();
                        b.chat.draft.menu = "rail-project";
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        b.save_project_name(cx);
                        assert_eq!(b.chat.store.rail.projects["path:demo"].name, "Studio");
                        b.chat.target_id = 64;
                        b.chat.draft.menu = "recent";
                        b.chat.menu_position = gpui::point(px(50.), px(150.));
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        assert!(b.dismiss_chat_popup(cx));
                        b.chat.draft.menu = "rail-move";
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        assert!(b.dismiss_chat_popup(cx));
                        b.archive_chat(64, true, cx);
                        assert_ne!(b.tabs.chat_id(), Some(64));
                        assert!(b.chat.chat_groups().last().unwrap().archive);
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        b.chat.draft.prompt = "Unsent".into();
                        b.new_chat(cx);
                        assert!(b.chat.rail_collapsed("archive", true));
                        assert!(b.chat.rail_collapsed("general", false));
                        assert_eq!(b.tabs.chat_id(), Some(0));
                        assert_eq!(b.conversation().prompt, "Unsent");
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        b.open_chat(2, TabMode::Foreground, cx);
                        b.chat_mut().prompt = "B".into();
                        b.open_chat(1, TabMode::Foreground, cx);
                        b.chat_mut().prompt = "A".into();
                    });
                    draw(window, cx);
                    board.update(cx, |b, cx| {
                        b.visit_section(5, cx);
                        assert!(b.docked_chat_width(window) > 0.);
                        b.visit_section(4, cx);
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
                        b.open_chat(2, TabMode::Foreground, cx);
                        assert_eq!(b.conversation().prompt, "B");
                        assert_eq!(b.tabs.shared_chat_id(), Some(2));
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
                    board.update(cx, |b, cx| {
                        b.chat.store.projects = vec![
                            Project {
                                name: "org/other".into(),
                                path: "other".into(),
                            },
                            Project {
                                name: "org/group".into(),
                                path: "group".into(),
                            },
                        ];
                        b.chat_mut().menu = "project";
                        b.chat_mut().search = "group".into();
                        let _popup = b.chat_popup("project", 400., cx);
                        for key in ["tab", "enter"] {
                            assert!(b.chat_picker_key(&gpui::Keystroke::parse(key).unwrap(), cx));
                        }
                        assert_eq!(b.conversation().project.as_ref().unwrap().name, "org/group");
                        b.chat_mut().prompt = "Erstelle einen neuen Chat namens Login".into();
                        assert!(b.requested_chat(cx));
                        assert_eq!(b.conversation().title, "Login");
                        assert_eq!(b.conversation().project.as_ref().unwrap().name, "org/group");
                        assert!(b.conversation().turns.is_empty());
                        b.chat_mut().prompt = "/new general".into();
                        assert!(b.requested_chat(cx));
                        assert!(b.conversation().project.is_none());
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
