use super::*;

impl Thread {
    pub(super) fn reset_resolutions(&mut self) {
        for candidate in self.review_threads.values_mut() {
            if let context::FeedbackThread::Candidate { confirmed, .. } = candidate {
                *confirmed = false;
            }
        }
    }
}

impl Board {
    pub(super) fn review_resolution_options(&self, t: &Thread, cx: &mut Context<Self>) -> Div {
        let mut options = col().gap(px(4.));
        let mut shown = false;
        for (i, (key, candidate)) in t.review_threads.iter().enumerate() {
            let context::FeedbackThread::Candidate {
                label: title,
                confirmed,
                ..
            } = candidate
            else {
                continue;
            };
            if !shown {
                options = options.child(
                    label(
                        "Agent-reported fixes · select to resolve on GitHub after push",
                        MUTED,
                        12.,
                    )
                    .whitespace_normal(),
                );
                shown = true;
            }
            let key = key.clone();
            let id = t.id;
            options = options.child(
                row()
                    .id(("resolve-feedback", i))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .gap(px(6.))
                    .py(px(4.))
                    .justify_start()
                    .child(
                        row()
                            .flex_none()
                            .size(px(16.))
                            .rounded(px(4.))
                            .border_1()
                            .justify_center()
                            .border_color(rgb(if *confirmed { self.accent.light } else { DIM }))
                            .when(*confirmed, |el| el.child(icon("check", self.accent.light))),
                    )
                    .child(
                        label(
                            title.clone(),
                            if *confirmed { self.accent.light } else { FG },
                            12.,
                        )
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal(),
                    )
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if let Some(t) = b.chat.get_mut(id)
                            && !t.busy
                            && let Some(context::FeedbackThread::Candidate { confirmed, .. }) =
                                t.review_threads.get_mut(&key)
                        {
                            *confirmed = !*confirmed;
                            cx.notify();
                        }
                    })),
            );
        }
        options
    }

    pub(super) fn git_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else {
            return;
        };
        if let Some(w) = &self.conversation().tree
            && !self.chat.store.projects.contains(&w.project)
        {
            self.chat_mut().notice = "Reconnect this project before running Git actions.".into();
            cx.notify();
            return;
        }
        let viewer = text(&self.data.viewer, "login").to_owned();
        let t = self.chat_mut();
        let Some(mut tree) = t.tree.clone() else {
            return;
        };
        if t.busy || t.tools.saving {
            return;
        }
        let id = t.id;
        let rename = t.legacy_issue_branch();
        let expected = t.live.head.clone();
        let message = if action == Action::CommitPush {
            t.commit_message.trim().to_owned()
        } else {
            t.message.clone()
        };
        let subject = message.lines().next().unwrap_or_default().to_owned();
        let pushed = t.pushed.clone();
        let issue = t.issue_number(&tree.project.name);
        let preview = t.diff.clone();
        t.needs_attention = false;
        t.busy = true;
        t.notice.clear();
        t.live.confirm = None;
        let owner = api.clone();
        let mut snapshot = t.review_threads.clone();
        snapshot.retain(|_, candidate| candidate.confirmed());
        t.reset_resolutions();
        let target = if t.target_pr.is_empty() {
            t.pr.clone()
        } else {
            t.target_pr.clone()
        };
        // PRs opened via a link may not be included in the dashboard refresh.
        let untracked =
            !target.is_empty() && !self.data.assigned.iter().any(|p| p["url"] == target);
        enum Outcome {
            Renamed(Box<Tree>),
            PushFailed(String, &'static str),
            Pushed(String, usize, Option<Box<(V, V)>>, bool),
            Created(V, bool, bool),
            Removed,
        }
        let task = cx.background_spawn(async move {
            match action {
                Action::RenameBranch => {
                    let issue = rename.ok_or("This branch cannot be renamed.")?;
                    tree.rename_issue_branch(&issue)?;
                    Ok(Outcome::Renamed(Box::new(tree)))
                }
                Action::CommitPush | Action::Push => {
                    if tree.head()? != expected {
                        return Err("The branch changed. Refresh and review the changes again.");
                    }
                    let head = if action == Action::CommitPush {
                        let sha = tree.commit(&message, &preview)?;
                        tree.merged();
                        sha
                    } else {
                        expected
                    };
                    let read_pull = || {
                        let (repo, tail) = context::parse(&target)?;
                        let number = tail.strip_prefix("pull/")?.parse().ok()?;
                        page_data(&api, &repo, Some(number)).ok()
                    };
                    let before = if untracked { read_pull() } else { None };
                    match tree.push(&api, &head) {
                        Err(error) if action == Action::CommitPush => {
                            Ok(Outcome::PushFailed(head, error))
                        }
                        Err(error) => Err(error),
                        Ok(head) => {
                            let remaining =
                                context::resolve_feedback(&api, &snapshot, &head, &target);
                            let update = before.and_then(|old| {
                                let current = read_pull()?;
                                (current["headRefOid"] == head).then(|| Box::new((old, current)))
                            });
                            let status_ok = issue.is_none_or(|n| {
                                editors::workflow::pushed(&api, &tree.project.name, n, &tree.branch)
                                    .is_ok()
                            });
                            Ok(Outcome::Pushed(head, remaining, update, status_ok))
                        }
                    }
                }
                Action::Pr { draft } => tree
                    .create_pr(&api, &message, &pushed, issue, &viewer, draft)
                    .map(|(pr, assigned)| {
                        let status_ok = issue.is_none_or(|n| {
                            editors::workflow::created(
                                &api,
                                &tree.project.name,
                                n,
                                text(&pr, "node_id"),
                                None,
                            )
                            .is_ok()
                        });
                        Outcome::Created(pr, assigned, status_ok)
                    }),
                Action::Remove => tree.remove().map(|_| Outcome::Removed),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                let Some(t) = b.chat.get_mut(id) else {
                    return;
                };
                t.busy = false;
                let refresh = matches!(result, Ok(Outcome::Pushed(..) | Outcome::Created(..)));
                if action == Action::CommitPush && result.is_ok() {
                    if let Some(tree) = t.tree.as_mut() {
                        tree.merged();
                    }
                    t.message = t
                        .tree
                        .as_ref()
                        .and_then(|tree| {
                            let (n, saved) = t.issue_info(&tree.project.name)?;
                            b.data
                                .issue(&tree.project.name, n)
                                .map(|issue| text(issue, "title"))
                                .or(Some(saved))
                                .filter(|title| !title.is_empty())
                                .map(str::to_owned)
                        })
                        .unwrap_or(subject);
                    t.reset_commit_message();
                    t.diff.clear();
                    t.pushed.clear();
                }
                let mut pull_update = None;
                let status_failed = matches!(&result, Ok(Outcome::Pushed(_,_,_,false) | Outcome::Created(_,_,false)));
                match result {
                    Err(e) => {
                        t.needs_attention = true;
                        t.notice = e.into();
                    }
                    Ok(result) => match result {
                        Outcome::PushFailed(sha, error) => {
                            t.notice =
                                format!("Committed {} locally. Push failed. {error}", &sha[..7]);
                            t.live.head = sha;
                            t.needs_attention = true;
                        }
                        Outcome::Pushed(s, remaining, update, _) => {
                            pull_update = update;
                            if let Some(merge) = t.tree.as_mut().and_then(|w| w.merge.as_mut()) {
                                merge.head = s.clone();
                                t.pr = t.target_pr.clone();
                            }
                            t.live.head = s.clone();
                            t.pushed = s;
                            t.review_threads.clear();
                            if !t.selected_threads.is_empty() {
                                t.feedback = false;
                                t.selected_threads.clear();
                            }
                            t.needs_attention = remaining > 0;
                            t.notice = if remaining > 0 {
                                format!(
                                    "Branch pushed. Review threads still to check: {remaining}."
                                )
                            } else if action == Action::CommitPush {
                                "Committed and pushed.".into()
                            } else {
                                "Branch pushed.".into()
                            };
                        }
                        Outcome::Created(pr, assigned, _) => {
                            t.pr = text(&pr, "html_url").to_owned();
                            if let Some(tree) = &t.tree {
                                b.pending_pulls.insert(
                                    Arc::make_mut(&mut b.data),
                                    &pr,
                                    &tree.project.name,
                                    text(&pr, "body"),
                                    &[],
                                );
                                b.push_generation += 1;
                                b.pushes.retain(|p| {
                                    p.repo != tree.project.name || p.branch != tree.branch
                                });
                            }
                            t.needs_attention = !assigned;
                            t.notice = if assigned {
                                "Pull request created and assigned to you."
                            } else {
                                "Pull request created, but GitHub did not confirm your assignment."
                            }
                            .into();
                        }
                        Outcome::Renamed(tree) => {
                            t.tree = Some(*tree);
                            t.notice = "Local branch renamed. Changes preserved.".into();
                        }
                        Outcome::Removed => t.worktree_removed(),
                    },
                }
                if status_failed {
                    t.notice.push_str(" Could not set In Review. Check the issue project, status options and permissions.");
                    t.needs_attention = true;
                }
                if t.tree.is_none() {
                    b.tabs.close_changes(id);
                }
                if b.tabs.thread_id() == Some(id) {
                    b.chat.watch = None;
                }
                if action == Action::RenameBranch {
                    b.chat.other_watch = None;
                }
                b.save_chat_now();
                if let Some(update) = pull_update {
                    b.request_stale_reviews(&update.0, &update.1, cx);
                }
                if refresh {
                    b.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
}
