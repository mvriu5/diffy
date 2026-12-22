use super::*;
#[derive(Clone)]
enum Pick {
    Locate(Option<String>),
    Scan,
    Clone(String),
}
impl Board {
    pub(super) fn choose_chat_folder(&mut self, cx: &mut Context<Self>) {
        self.pick_folder(Pick::Locate(None), Some(self.conversation().id), cx);
    }
    fn choose_folder(&mut self, how: Pick, cx: &mut Context<Self>) {
        self.pick_folder(how, None, cx);
    }
    fn pick_folder(&mut self, how: Pick, chat_id: Option<u64>, cx: &mut Context<Self>) {
        if self.chat.scanning {
            return;
        }
        let owner = self.chat.file.clone();
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose folder".into()),
        });
        self.chat.scanning = true;
        self.chat.status = "Choose a directory…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let folder = picker
                .await
                .ok()
                .and_then(|v| v.ok())
                .flatten()
                .and_then(|v| v.into_iter().next());
            let result = if let Some(path) = folder {
                let _ = this.update(cx, |b, cx| {
                    b.chat.status = "Checking repositories…".into();
                    cx.notify();
                });
                Some(
                    cx.background_spawn(async move {
                        match how {
                            Pick::Scan => projects::scan(&path),
                            Pick::Locate(expected) => projects::inspect(&path).and_then(|p| {
                                if expected.is_some_and(|name| !name.eq_ignore_ascii_case(&p.name))
                                {
                                    Err("This folder belongs to a different GitHub repository.")
                                } else {
                                    Ok(vec![p])
                                }
                            }),
                            Pick::Clone(name) => {
                                projects::clone_repo(&path, &name).map(|p| vec![p])
                            }
                        }
                    })
                    .await,
                )
            } else {
                None
            };
            let _ = this.update(cx, |b, cx| {
                if b.chat.file != owner {
                    return;
                }
                b.chat.scanning = false;
                if let Some(id) = chat_id {
                    let t = b.chat_mut();
                    if t.id == id && !t.busy && t.tree.is_none() {
                        match &result {
                            Some(Ok(list)) => {
                                if t.project.as_ref() != list.first() {
                                    t.base.clear();
                                }
                                t.project = list.first().cloned();
                                t.project_from_folder = t.project.is_some();
                                t.notice.clear();
                            }
                            Some(Err(e)) => t.notice = (*e).into(),
                            None => {}
                        }
                    }
                }
                match result {
                    None => b.chat.status.clear(),
                    Some(Err(e)) => b.chat.status = e.into(),
                    Some(Ok(list)) => {
                        let n = list.len();
                        for p in list {
                            b.chat.store.projects.retain(|old| old.path != p.path);
                            b.chat.store.projects.push(p);
                        }
                        b.chat.status = format!("{n} local repositories verified.");
                        b.chat.repo_name.clear();
                        b.save_chat();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(crate) fn repositories(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .gap(px(12.))
            .p(px(22.))
            .id("repository-folders")
            .track_scroll(&self.settings_search.scroll)
            .overflow_y_scroll();
        let scan = submit("Scan directory", self.accent, false)
            .id("scan")
            .on_click(cx.listener(|b, _, _, cx| b.choose_folder(Pick::Scan, cx)));
        let locate = button("Locate folder")
            .id("locate")
            .on_click(cx.listener(|b, _, _, cx| b.choose_folder(Pick::Locate(None), cx)));
        let clone = button("Clone repository")
            .id("clone-custom")
            .on_click(cx.listener(|b, _, _, cx| {
                let name = b.chat.repo_name.trim().to_owned();
                if projects::valid(&name) {
                    b.choose_folder(Pick::Clone(name), cx)
                } else {
                    b.chat.status = "Enter owner/repository.".into();
                    cx.notify();
                }
            }));
        let help = "Connect trusted folders by their GitHub origin. Scans search up to six levels. Agent changes go into a separate worktree.";
        let folders = settings::group()
            .child(heading("Local repositories"))
            .child(label(help, MUTED, 13.).whitespace_normal())
            .child(self.setting("scan", row().gap(px(8.)).child(scan).child(locate), cx))
            .child(
                label("Clone from GitHub", FG, 13.)
                    .font_weight(FontWeight::SEMIBOLD)
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(rgb(LINE)),
            )
            .child(
                self.setting(
                    "clone",
                    row()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().child(self.input(Field::RepoName)))
                        .child(clone),
                    cx,
                ),
            )
            .when(!self.chat.status.is_empty(), |el| {
                el.child(
                    label(self.chat.status.clone(), self.accent.light, 13.).whitespace_normal(),
                )
            });
        list = list.child(folders);
        if !self.chat.store.projects.is_empty() {
            list = list.child(heading("Connected repositories").mt(px(6.)));
        }
        for (i, p) in self.chat.store.projects.iter().enumerate() {
            list = list.child(
                card().px(px(12.)).py(px(8.)).child(
                    row()
                        .gap(px(6.))
                        .child(dot(GREEN))
                        .child(label(p.name.clone(), FG, 13.).min_w_0().truncate())
                        .child(
                            row()
                                .id(("repo-path", i))
                                .size(px(22.))
                                .flex_none()
                                .justify_center()
                                .child(icon("paperclip", MUTED).size(px(14.)))
                                .side_tip(format!("repo-path-{i}"), self, cx, || {
                                    let path = p.path.display().to_string().replace(
                                        std::path::MAIN_SEPARATOR,
                                        &format!("{}\u{200b}", std::path::MAIN_SEPARATOR),
                                    );
                                    tooltip_panel().child(label(path, FG, 13.).whitespace_normal())
                                }),
                        )
                        .child(div().flex_1())
                        .child(
                            ghost()
                                .size(px(28.))
                                .px_0()
                                .id(("disconnect", i))
                                .child(icon("unlink", MUTED))
                                .side_tip(format!("disconnect-{i}"), self, cx, || {
                                    tooltip_label("Disconnect repository", FG)
                                })
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.hover_tip(&format!("disconnect-{i}"), false, cx);
                                    b.chat.store.projects.remove(i);
                                    b.save_chat();
                                    cx.notify();
                                })),
                        ),
                ),
            );
        }
        let mut worktrees = self
            .chat
            .store
            .threads
            .iter()
            .filter_map(|t| t.tree.as_ref().map(|tree| (t, tree)))
            .peekable();
        if worktrees.peek().is_some() {
            list = list.child(label("Agent worktrees", FG, 15.).mt(px(6.)));
        }
        for (t, tree) in worktrees {
            let id = t.id;
            let open = button("Open chat")
                .id(gpui::SharedString::from(format!("workspace-{id}")))
                .on_middle(cx, move |b, cx| b.open_chat(id, TabMode::Background, cx))
                .on_click(cx.listener(move |b, _, _, cx| {
                    b.panel.clear();
                    b.open_chat(id, TabMode::Foreground, cx);
                }));
            list = list.child(
                card()
                    .p(px(12.))
                    .gap(px(6.))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(icon("branch", self.accent.light))
                            .child(
                                label(t.title.clone(), FG, 13.)
                                    .min_w_0()
                                    .flex_1()
                                    .truncate(),
                            )
                            .child(open),
                    )
                    .child(
                        label(
                            format!("{} / {}", tree.project.name, tree.branch),
                            MUTED,
                            12.,
                        )
                        .truncate(),
                    )
                    .child(label(tree.path.display().to_string(), DIM, 12.).whitespace_normal()),
            );
        }
        let names: std::collections::BTreeSet<_> = self
            .data
            .assigned
            .iter()
            .chain(&self.data.reviews)
            .map(|v| repo(v))
            .filter(|n| {
                !self
                    .chat
                    .store
                    .projects
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case(n))
            })
            .collect();
        if !names.is_empty() {
            list = list.child(label("From your dashboard", MUTED, 13.).mt(px(6.)));
        }
        for (i, name) in names.into_iter().enumerate() {
            let a = name.to_owned();
            let b = a.clone();
            list = list.child(
                row()
                    .gap(px(6.))
                    .child(icon("repo", DIM))
                    .child(
                        label(name.to_owned(), FG, 13.)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        ghost()
                            .id(("find", i))
                            .child("Locate")
                            .on_click(cx.listener(move |board, _, _, cx| {
                                board.choose_folder(Pick::Locate(Some(a.clone())), cx)
                            })),
                    )
                    .child(button("Clone").id(("clone", i)).on_click(cx.listener(
                        move |board, _, _, cx| board.choose_folder(Pick::Clone(b.clone()), cx),
                    ))),
            );
        }
        col().min_h_0().flex_1().child(list)
    }
    pub(super) fn choose_source(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach files or images".into()),
        });
        let owner = self.chat.file.clone();
        let id = self.tabs.chat_id();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(files))) = pick.await {
                let _ = this.update(cx, |b, cx| {
                    if b.chat.file == owner && b.tabs.chat_id() == id {
                        b.attach_files(
                            files.into_iter().map(attachments::Source::File).collect(),
                            cx,
                        );
                    }
                });
            }
        })
        .detach();
    }
}
