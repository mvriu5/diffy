use super::*;
/// The chat picker accepts a directory even when GitHub integration is unavailable.
/// The repository settings picker still requires a verified GitHub origin.
fn chat_folder(path: &Path) -> Result<Vec<Project>> {
    check_folder(path)?;
    Ok(projects::inspect(path).ok().into_iter().collect())
}

pub(super) fn check_folder(path: &Path) -> Result<()> {
    if !path.is_absolute() || !path.is_dir() || std::fs::read_dir(path).is_err() {
        return Err("The selected folder is unavailable. Choose another folder.");
    }
    Ok(())
}

impl Thread {
    pub(super) fn use_plain_chat(&mut self) {
        self.mode = Mode::Ask;
        self.full_access = false;
        self.compare_model = None;
        self.grants = Default::default();
        self.native_session = None;
    }

    pub(super) fn prepare_chat_mode(&mut self) {
        // Older drafts used Agent by default. Never grant writes in a fallback folder.
        if !self.busy
            && self.mode == Mode::Agent
            && self.workspace_root().is_none()
            && self.target_pr.is_empty()
            && self.origin_issue.is_empty()
            && !self.delegated
            && self.comparison.is_none()
        {
            self.use_plain_chat();
        }
    }

    pub(super) fn workspace_root(&self) -> Option<&PathBuf> {
        self.tree
            .as_ref()
            .map(|w| &w.path)
            .or_else(|| self.project.as_ref().map(|p| &p.path))
            .or(self.folder.as_ref())
    }

    pub(super) fn folder_name(&self) -> Option<String> {
        let path = self.folder.as_ref().or_else(|| {
            self.project
                .as_ref()
                .filter(|_| self.project_from_folder)
                .map(|p| &p.path)
        })?;
        Some(
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
        )
    }

    fn select_folder(&mut self, path: PathBuf, project: Option<Project>) {
        if self.project != project || (project.is_none() && self.folder.as_ref() != Some(&path)) {
            self.base.clear();
        }
        self.folder = project.is_none().then_some(path);
        if self.folder.is_some() {
            self.compare_model = None;
        }
        self.project = project;
        self.project_from_folder = true;
        self.notice.clear();
    }

    pub(super) fn validate_workspace(&self, projects: &[Project]) -> Result<()> {
        if self.temporary && self.mode == Mode::Agent {
            return Err("Temporary chats support Ask and Plan. Start a saved chat to edit files.");
        }
        if self.folder.is_some() {
            if self.project.is_some()
                || self.tree.is_some()
                || !self.target_pr.is_empty()
                || self.agent_review
                || self.comparison.is_some()
            {
                return Err(
                    "This task requires a connected repository. Select it or start a new folder chat.",
                );
            }
        } else if self.mode == Mode::Agent && self.project.is_none() {
            return Err("Choose a folder or a connected repository for Agent mode.");
        }
        if let Some(p) = &self.project
            && !projects.contains(p)
        {
            return Err("This repository was disconnected. Reconnect it or select another folder.");
        }
        Ok(())
    }
}
#[test]
fn folderless_chat_is_read_only_even_for_an_old_agent_draft() {
    let mut t = Thread::default();
    assert_eq!(t.mode, Mode::Ask);
    assert!(t.validate_workspace(&[]).is_ok());
    t.mode = Mode::Agent;
    t.full_access = true;
    t.prepare_chat_mode();
    assert_eq!(t.mode, Mode::Ask);
    assert!(!t.full_access);
    assert!(t.validate_workspace(&[]).is_ok());
    t.mode = Mode::Plan;
    t.prepare_chat_mode();
    assert_eq!(t.mode, Mode::Plan);
    t.mode = Mode::Agent;
    t.target_pr = "https://github.com/org/repo/pull/2".into();
    t.prepare_chat_mode();
    assert_eq!(t.mode, Mode::Agent);
    assert!(t.validate_workspace(&[]).is_err());
    t.target_pr.clear();
    t.folder = Some("project".into());
    t.prepare_chat_mode();
    assert_eq!(t.mode, Mode::Agent);
}

#[test]
fn agent_accepts_plain_folders_and_restores_their_names() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Meine Entwürfe");
    std::fs::create_dir(&path).unwrap();
    let mut t = Thread {
        mode: Mode::Agent,
        ..Default::default()
    };
    assert!(t.validate_workspace(&[]).is_err());
    let candidates = chat_folder(&path).unwrap();
    assert!(candidates.is_empty());
    t.select_folder(path.clone(), candidates.into_iter().next());
    assert!(t.validate_workspace(&[]).is_ok());
    assert_eq!(t.workspace_root(), Some(&path));
    assert_eq!(t.folder_name().as_deref(), Some("Meine Entwürfe"));
    assert!(t.project.is_none() && t.tree.is_none() && !path.join(".git").exists());
    let restored: Thread = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
    assert_eq!(restored.worktree_label(), t.folder_name());
    assert_eq!(restored.workspace_root(), Some(&path));
    std::fs::remove_dir(&path).unwrap();
    assert!(check_folder(&path).is_err());
}

#[test]
fn local_git_without_origin_is_a_folder_but_github_keeps_worktrees() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    projects::git(root, &["init", "-b", "main"]).unwrap();
    assert!(chat_folder(root).unwrap().is_empty());
    projects::git(
        root,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/project.git",
        ],
    )
    .unwrap();
    let projects = chat_folder(root).unwrap();
    let mut t = Thread::default();
    t.select_folder(root.to_owned(), projects.first().cloned());
    assert!(t.folder.is_none());
    assert_eq!(t.project.as_ref().unwrap().name, "example/project");
    assert!(t.validate_workspace(&[]).is_err());
    assert!(t.validate_workspace(&projects).is_ok());
    assert_eq!(
        t.folder_name().unwrap(),
        root.file_name().unwrap().to_string_lossy()
    );
}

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
            let selected_path = folder.clone();
            let result = if let Some(path) = folder {
                let _ = this.update(cx, |b, cx| {
                    b.chat.status = "Checking repositories…".into();
                    cx.notify();
                });
                Some(
                    cx.background_spawn(async move {
                        match how {
                            Pick::Locate(None) if chat_id.is_some() => chat_folder(&path),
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
                                if let Some(path) = selected_path {
                                    t.select_folder(path, list.first().cloned());
                                }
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
                        b.chat.status = if n == 0 && chat_id.is_some() {
                            String::new()
                        } else {
                            format!("{n} local repositories verified.")
                        };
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
