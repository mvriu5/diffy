use super::*;

#[derive(Debug, PartialEq, Eq)]
enum PublishStep {
    CommitPush,
    Push,
    NewPull,
    Done,
}

fn publish_step(dirty: bool, existing: bool, head: &str, start: &str, pushed: &str) -> PublishStep {
    if dirty {
        PublishStep::CommitPush
    } else if head.is_empty() || head == start {
        PublishStep::Done
    } else if head != pushed {
        PublishStep::Push
    } else if !existing {
        PublishStep::NewPull
    } else {
        PublishStep::Done
    }
}

#[test]
fn publish_actions_follow_the_destination_and_commit_state() {
    use PublishStep::*;
    for existing in [true, false] {
        assert_eq!(publish_step(true, existing, "old", "old", ""), CommitPush);
        assert_eq!(publish_step(false, existing, "old", "old", ""), Done);
        assert_eq!(publish_step(false, existing, "new", "old", ""), Push);
        assert_eq!(
            publish_step(true, existing, "new", "old", "new"),
            CommitPush
        );
    }
    assert_eq!(publish_step(false, true, "new", "old", "new"), Done);
    assert_eq!(publish_step(false, false, "new", "old", "new"), NewPull);
}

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
        if t.tree.as_ref().is_some_and(Tree::direct) {
            t.commit_message = t.live.local_message();
            t.commit_state = CommitState::Generated;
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
        let mut page =
            col()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(
                    row()
                        .gap(px(8.))
                        .when(!tree.direct(), |el| {
                            el.child(
                                ghost()
                                    .id("return-chat")
                                    .child(icon("left", MUTED))
                                    .child("Chat")
                                    .on_click(cx.listener(move |b, _, _, cx| b.open_chat(id, cx))),
                            )
                        })
                        .when(!t.target_pr.is_empty() || !t.pr.is_empty(), |el| {
                            let url = if t.target_pr.is_empty() {
                                t.pr.clone()
                            } else {
                                t.target_pr.clone()
                            };
                            el.child(
                                ghost().id("existing-pull").child("View PR").on_click(
                                    cx.listener(move |b, _, _, cx| b.open_target(&url, cx)),
                                ),
                            )
                        })
                        .child(
                            self.repo_link(&tree.project.name, MUTED, 13., cx)
                                .min_w_0()
                                .truncate(),
                        )
                        .when(!t.origin_issue.is_empty(), |el| {
                            let url = t.origin_issue.clone();
                            el.child(
                                ghost().id("origin-issue").child("Issue").on_click(
                                    cx.listener(move |b, _, _, cx| b.open_target(&url, cx)),
                                ),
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
                    row()
                        .flex_wrap()
                        .gap(px(8.))
                        .flex_none()
                        .child(label("Commit to", MUTED, 13.))
                        .child(
                            label(tree.branch.clone(), FG, HEADING)
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(px(28.))
                                .whitespace_normal(),
                        ),
                )
                .when(!tree.direct(), |page| {
                    let (caption, branch) = if let Some(target) = &tree.merge {
                        ("Push to", &target.branch)
                    } else if t.pr.is_empty() {
                        ("PR target", &tree.base)
                    } else {
                        ("PR created against", &tree.base)
                    };
                    page.child(
                        row()
                            .gap(px(8.))
                            .flex_none()
                            .child(label(caption, MUTED, 13.))
                            .child(label(branch.clone(), FG, 13.).min_w_0().whitespace_normal()),
                    )
                });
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
                        if tree.merging() {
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
        let dirty = !t.diff.is_empty() || tree.merging();
        let existing = tree.merge.is_some() || !t.target_pr.is_empty() || !t.pr.is_empty();
        let step = publish_step(dirty, existing, &t.live.head, &tree.start, &t.pushed);
        if step == PublishStep::Done && t.notice.is_empty() {
            panel = panel.child(label("No changes to push", MUTED, 13.));
        }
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
                Action::CommitPush | Action::Push => {
                    let destination = match &tree.merge {
                        Some(m) if !t.review_threads.is_empty() => format!(
                            "Push to {} on {} and resolve unchanged review threads ({})?",
                            m.branch,
                            m.repo,
                            t.review_threads.len()
                        ),
                        Some(m) => format!(
                            "Update the existing pull request by pushing to {} on {}?",
                            m.branch, m.repo
                        ),
                        None => format!("Push {} to {}?", tree.branch, tree.project.name),
                    };
                    if action == Action::CommitPush {
                        (
                            "Commit and Push",
                            format!(
                                "Commit all non-ignored changes as “{}”. {destination}",
                                t.commit_message
                            ),
                        )
                    } else {
                        ("Push", destination)
                    }
                }
                Action::Pr { draft } => (
                    if draft {
                        "Create draft PR"
                    } else {
                        "Open Pull Request"
                    },
                    format!(
                        "Create “{}” from {} into {} on {}{} and assign it to you?",
                        t.message,
                        tree.branch,
                        tree.base,
                        tree.project.name,
                        t.issue_number(&tree.project.name)
                            .map(|n| format!(" with ‘Closes #{n}’ in the description"))
                            .unwrap_or_default()
                    ),
                ),
                Action::RenameBranch => {
                    let Some(issue) = t.legacy_issue_branch() else {
                        return panel;
                    };
                    (
                        "Rename branch",
                        format!(
                            "Rename this local branch to {}? A numeric suffix is added if the name is taken. Your changes stay in this worktree.",
                            issue.name
                        ),
                    )
                }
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
        if t.legacy_issue_branch().is_some() {
            panel = panel.child(
                ghost()
                    .id("rename-issue-branch")
                    .child("Use issue branch name")
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.chat_mut().live.confirm = Some(Action::RenameBranch);
                        cx.notify();
                    })),
            );
        }
        if !existing
            && !tree.direct()
            && let Some(base) = &t.live.suggested_target
            && base != &tree.base
        {
            let id = t.id;
            let base = base.clone();
            panel = panel.child(
                ghost().id("use-default-target")
                    .child(format!("Use {base} as PR target"))
                    .side_tip("use-default-target", self, cx, || tooltip_label("Changes only the proposed PR target. Files and commits stay unchanged.", FG))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if let Some(thread) = b.chat.get_mut(id)
                            && !thread.busy && thread.pr.is_empty() && thread.target_pr.is_empty()
                            && thread.live.suggested_target.as_ref() == Some(&base)
                            && let Some(tree) = thread.tree.as_mut()
                            && tree.merge.is_none() && !tree.direct()
                        {
                            tree.base = base.clone();
                            thread.live.confirm = None;
                            thread.live.suggested_target = None;
                            b.save_chat();
                            cx.notify();
                        }
                    })),
            );
        }
        if dirty || step == PublishStep::NewPull {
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
        let actions: &[(Action, &str, &str)] = match step {
            PublishStep::CommitPush => &[(Action::CommitPush, "commit-push", "Commit and Push")],
            PublishStep::Push => &[(Action::Push, "push", "Push")],
            PublishStep::NewPull => &[
                (Action::Pr { draft: false }, "pr", "Open Pull Request"),
                (Action::Pr { draft: true }, "draft-pr", "Create draft PR"),
            ],
            PublishStep::Done => &[],
        };
        for &(action, key, caption) in actions {
            let enabled = match action {
                Action::CommitPush => !t.commit_message.trim().is_empty(),
                Action::Pr { .. } => !t.message.trim().is_empty(),
                _ => true,
            };
            let highlight = !matches!(action, Action::Pr { draft: true });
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
        panel.when(
            !dirty && !tree.direct() && step != PublishStep::Push,
            |el| {
                el.child(
                    ghost()
                        .id("remove-worktree")
                        .child("Remove worktree…")
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.chat_mut().live.confirm = Some(Action::Remove);
                            cx.notify()
                        })),
                )
            },
        )
    }
}
