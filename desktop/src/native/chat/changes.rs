use super::*;

#[derive(Default)]
pub(super) enum CommitState {
    #[default]
    Empty,
    Pending(Arc<()>),
    Generated,
    Edited,
    Failed(&'static str),
}

impl Thread {
    pub(crate) fn edit_commit_message(&mut self) {
        self.commit_state = CommitState::Edited;
    }
    pub(super) fn reset_commit_message(&mut self) {
        self.commit_state = CommitState::Empty;
        self.commit_message.clear();
    }
    fn receive_message(&mut self, request: &Arc<()>, result: Result<String>) {
        if !matches!(&self.commit_state, CommitState::Pending(current) if Arc::ptr_eq(current, request))
        {
            return;
        }
        match result {
            Ok(msg) => {
                self.commit_message = msg;
                self.commit_state = CommitState::Generated;
            }
            Err(e) => {
                self.commit_message = self.live.local_message();
                self.commit_state = CommitState::Failed(e);
            }
        }
    }
}

#[test]
fn commit_suggestions_respect_edits_and_diff_changes() {
    let old = Arc::new(());
    let mut t = Thread::default();
    let current = Arc::new(());
    t.commit_state = CommitState::Pending(current.clone());
    t.receive_message(&old, Ok("Old".into()));
    assert!(t.commit_message.is_empty());
    t.receive_message(&current, Ok("Update tabs\n\nKeep the order.".into()));
    assert_eq!(t.commit_message.lines().count(), 3);
    t.reset_commit_message();
    t.commit_state = CommitState::Pending(old.clone());
    t.commit_message = "Manual".into();
    t.edit_commit_message();
    t.receive_message(&old, Ok("Late".into()));
    assert_eq!(t.commit_message, "Manual");
}

impl Board {
    pub(super) fn suggest_commit(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.changes_id() else {
            return;
        };
        let t = self.chat_mut();
        if t.busy || t.diff.is_empty() || !matches!(t.commit_state, CommitState::Empty) {
            return;
        }
        let request = Arc::new(());
        t.commit_state = CommitState::Pending(request.clone());
        let files = V::Array(self.tabs.review().files.clone());
        let task = cx.background_spawn(async move {
            let context = compose::context(&files);
            if context.is_empty() {
                return Err("No suitable diff excerpts. Using a local file summary.");
            }
            ai::suggest(ai::Task::Commit, context)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if let Some(t) = b.chat.get_mut(id) {
                    t.receive_message(&request, result);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn changes_page(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let Some(tree) = &t.tree else {
            return col().child(label("Worktree unavailable.", MUTED, 14.));
        };
        let id = t.id;
        let mut page = col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        ghost()
                            .id("return-chat")
                            .child(icon("left", MUTED))
                            .child("Chat")
                            .on_click(cx.listener(move |b, _, _, cx| b.open_chat(id, cx))),
                    )
                    .child(
                        self.repo_link(&tree.project.name, MUTED, 13., cx)
                            .min_w_0()
                            .truncate(),
                    )
                    .when(!t.origin_issue.is_empty(), |el| {
                        let url = t.origin_issue.clone();
                        el.child(
                            ghost()
                                .id("origin-issue")
                                .child("Issue")
                                .on_click(cx.listener(move |b, _, _, cx| b.open_target(&url, cx))),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        ghost()
                            .size(px(28.))
                            .px_0()
                            .id("refresh-worktree")
                            .child(icon("refresh", MUTED))
                            .side_tip("refresh-worktree", self, cx, || {
                                tooltip_label("Refresh changes", FG)
                            })
                            .on_click(cx.listener(|b, _, _, cx| {
                                b.chat.watch = None;
                                cx.notify()
                            })),
                    ),
            )
            .child(
                label(format!("{} → {}", tree.branch, tree.base), FG, HEADING)
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(28.))
                    .truncate()
                    .flex_none(),
            );
        if !self.chat.store.projects.contains(&tree.project) {
            return page.child(label("Reconnect this repository in Settings.", MUTED, 13.));
        }
        if let Some(error) = t.live.error {
            return page.child(retry_row("retry-worktree", error, cx, |b, _| {
                b.chat.watch = None
            }));
        }
        let state = self.tabs.review();
        if !t.live.loaded || !state.loaded {
            return page.child(motion::loading(bone(208., 16.)));
        }
        let total = |key: &str| {
            state
                .files
                .iter()
                .filter_map(|f| f[key].as_u64())
                .sum::<u64>()
        };
        page = page.child(
            row()
                .gap(px(10.))
                .mt(px(18.))
                .mb(px(14.))
                .flex_none()
                .child(label(
                    format!("{} files changed", state.files.len()),
                    MUTED,
                    13.,
                ))
                .child(label(format!("+{}", total("additions")), GREEN, 13.))
                .child(label(format!("−{}", total("deletions")), RED, 13.)),
        );
        let actions = col()
            .id("git-actions-scroll")
            .min_h_0()
            .flex_none()
            .overflow_y_scroll()
            .when(self.tabs.rendering.is_none(), |el| {
                el.child(self.git_controls(t, tree, cx).flex_none())
            });
        let mut body = div().flex().flex_1().min_h_0().gap(px(18.));
        if let Some(file) = state.files.get(state.file) {
            let files = self.file_list(cx);
            if width < 790. {
                body = body
                    .flex_col()
                    .child(files.h(gpui::relative(0.30)).max_h(px(152.)).flex_none());
            } else {
                body = body.child(files.w(px((width * 0.19).clamp(170., 300.))).flex_none());
            }
            body = body.child(motion::file(self.diff(file, cx), state.file));
        } else {
            body = body.child(
                card()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .min_h(px(96.))
                    .child(icon("check", GREEN))
                    .child(label(
                        if tree.merge.as_ref().is_some_and(|m| m.pending) {
                            "No file changes. Commit to finish the merge."
                        } else {
                            "No uncommitted changes"
                        },
                        MUTED,
                        14.,
                    )),
            );
        }
        if width < 980. {
            page.child(body).when(self.tabs.rendering.is_none(), |el| {
                el.child(actions.max_h(gpui::relative(0.3)).mt(px(10.)))
            })
        } else {
            page.child(body.when(self.tabs.rendering.is_none(), |el| {
                el.child(actions.w(px((width * 0.24).clamp(265., 355.))).h_full())
            }))
        }
    }

    fn git_controls(&self, t: &Thread, tree: &Tree, cx: &mut Context<Self>) -> Div {
        let mut panel = card()
            .p(px(14.))
            .gap(px(12.))
            .child(label("Git actions", FG, 14.).font_weight(FontWeight::SEMIBOLD));
        if !t.notice.is_empty() {
            panel = panel.child(label(t.notice.clone(), MUTED, 13.).whitespace_normal());
        }
        if t.busy {
            return panel.child(motion::activity(if t.cancel.is_some() {
                "Agent working…"
            } else {
                "Running Git…"
            }));
        }
        let dirty = !t.diff.is_empty() || tree.merge.as_ref().is_some_and(|m| m.pending);
        let pushed = !t.pushed.is_empty();
        if dirty
            && self
                .tabs
                .review()
                .files
                .iter()
                .any(|f| f["truncated"] == true)
        {
            panel = panel.child(label(
                "Some diffs are shortened. Commit includes all changes. Review the full files in your editor.",
                GOLD, 13.,
            ).whitespace_normal());
        }
        if let Some(action) = t.live.confirm {
            let (title, question) = match action {
                Action::Commit => (
                    "Commit",
                    format!(
                        "Commit all non-ignored changes to {} with message “{}”?",
                        tree.branch, t.commit_message
                    ),
                ),
                Action::Push => (
                    "Push",
                    match &tree.merge {
                        Some(m) => format!(
                            "Update the existing pull request by pushing to {} on {}?",
                            m.branch, m.repo
                        ),
                        None => format!("Push {} to {}?", tree.branch, tree.project.name),
                    },
                ),
                Action::Pr { draft } => (
                    if draft {
                        "Create draft PR"
                    } else {
                        "Create PR"
                    },
                    format!(
                        "Create “{}” from {} into {} on {}{} and assign it to you?",
                        t.message,
                        tree.branch,
                        tree.base,
                        tree.project.name,
                        t.issue_number(&tree.project.name)
                            .map(|n| format!(" with ‘Refs #{n}’ in the description"))
                            .unwrap_or_default()
                    ),
                ),
                Action::Remove => (
                    "Remove worktree",
                    "Remove this clean worktree? The branch will be kept.".to_string(),
                ),
            };
            return panel
                .child(label(question, FG, 13.).whitespace_normal())
                .child(
                    row()
                        .gap(px(6.))
                        .flex_wrap()
                        .justify_end()
                        .child(
                            ghost()
                                .id("cancel-git")
                                .child("Cancel")
                                .on_click(cx.listener(|b, _, _, cx| {
                                    b.chat_mut().live.confirm = None;
                                    cx.notify()
                                })),
                        )
                        .child(
                            button(title)
                                .id("confirm-git")
                                .when(action == Action::Remove, |el| {
                                    el.bg(rgb(0x902d2a))
                                        .text_color(rgb(0xffffff))
                                        .hover(|s| s.bg(rgb(0xb13734)))
                                })
                                .when(action != Action::Remove, |el| primary(self.accent, el))
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    if b.conversation().live.confirm == Some(action) {
                                        b.git_action(action, cx)
                                    }
                                })),
                        ),
                );
        }
        if dirty || (pushed && t.pr.is_empty()) {
            panel = panel
                .child(label(
                    if dirty {
                        "Commit message"
                    } else {
                        "Pull request title"
                    },
                    MUTED,
                    12.,
                ))
                .child(self.input(if dirty {
                    Field::CommitMessage
                } else {
                    Field::GitMessage
                }));
            if dirty {
                match &t.commit_state {
                    CommitState::Pending(_) => {
                        panel = panel.child(motion::activity("Generating commit message…"))
                    }
                    CommitState::Failed(e) => {
                        panel = panel
                            .child(label(*e, MUTED, 12.).whitespace_normal())
                            .child(ghost().id("retry-message").child("Retry").on_click(
                                cx.listener(|b, _, _, cx| {
                                    b.chat_mut().reset_commit_message();
                                    b.suggest_commit(cx);
                                    cx.notify();
                                }),
                            ))
                    }
                    _ => {}
                }
            }
        }
        for (action, key, caption, enabled) in [
            (
                Action::Commit,
                "commit",
                "Commit",
                dirty && !t.commit_message.trim().is_empty(),
            ),
            (Action::Push, "push", "Push", !dirty),
            (
                Action::Pr { draft: false },
                "pr",
                "Create PR",
                !dirty && pushed && t.pr.is_empty() && !t.message.trim().is_empty(),
            ),
            (
                Action::Pr { draft: true },
                "draft-pr",
                "Create draft PR",
                !dirty && pushed && t.pr.is_empty() && !t.message.trim().is_empty(),
            ),
        ] {
            if matches!(action, Action::Pr { draft: true }) && (!pushed || !t.pr.is_empty()) {
                continue;
            }
            if matches!(action, Action::Pr { .. }) && !t.pr.is_empty() {
                let url = t.pr.clone();
                panel = panel.child(
                    button("Open pull request")
                        .id("open-pr")
                        .on_click(cx.listener(move |b, _, _, cx| b.open_target(&url, cx))),
                );
                continue;
            }
            let highlight = match action {
                Action::Commit => dirty,
                Action::Push => !pushed,
                Action::Pr { draft } => pushed && !draft,
                _ => false,
            };
            panel = panel.child(
                button(caption)
                    .id(key)
                    .when(enabled && highlight, |el| primary(self.accent, el))
                    .when(!enabled, |el| {
                        el.opacity(0.45).cursor_default().tab_stop(false)
                    })
                    .when(enabled, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            b.chat_mut().live.confirm = Some(action);
                            cx.notify()
                        }))
                    }),
            );
        }
        panel.when(!dirty, |el| {
            el.child(
                ghost()
                    .id("remove-worktree")
                    .child("Remove worktree…")
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.chat_mut().live.confirm = Some(Action::Remove);
                        cx.notify()
                    })),
            )
        })
    }
}
