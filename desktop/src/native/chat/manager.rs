use super::*;

impl State {
    pub(crate) fn pushed_issue(&self, repository: &str, branch: &str) -> Option<(u64, &str)> {
        self.store.threads.iter().find_map(|thread| {
            let tree = thread.tree.as_ref()?;
            if !tree.project.name.eq_ignore_ascii_case(repository)
                || tree.branch != branch
                || tree.merge.is_some()
            {
                return None;
            }
            thread.issue_info(repository)
        })
    }

    pub(crate) fn record_pull(
        &mut self,
        repository: &str,
        branch: &str,
        issue: u64,
        url: &str,
    ) -> bool {
        if issue == 0 || url.is_empty() {
            return false;
        }
        let Some(thread) = self.store.threads.iter_mut().find(|t| {
            t.pr.is_empty()
                && t.target_pr.is_empty()
                && t.issue_number(repository) == Some(issue)
                && t.tree.as_ref().is_some_and(|tree| {
                    tree.branch == branch && tree.project.name.eq_ignore_ascii_case(repository)
                })
        }) else {
            return false;
        };
        thread.pr = url.to_owned();
        true
    }
}

impl Thread {
    pub(super) fn issue_info(&self, repo: &str) -> Option<(u64, &str)> {
        let n = self.issue_number(repo)?;
        let title = if self.issue_title.is_empty() {
            self.title
                .strip_prefix(&format!("#{n} "))
                .unwrap_or_default()
        } else {
            &self.issue_title
        };
        Some((n, title))
    }

    pub(super) fn issue_number(&self, repo: &str) -> Option<u64> {
        let (owner, path) = context::parse(&self.origin_issue)?;
        if !owner.eq_ignore_ascii_case(repo) {
            return None;
        }
        path.strip_prefix("issues/")?.parse().ok()
    }
    fn linked_to(&self, issue: &str) -> bool {
        !issue.is_empty()
            && (self.origin_issue == issue || self.links.iter().any(|url| url == issue))
    }

    pub(super) fn agent_activity(&self) -> Option<&str> {
        self.cancel.as_ref()?;
        self.partial
            .plan
            .iter()
            .find(|(_, state)| state == "inProgress")
            .map(|(step, _)| step.as_str())
            .or_else(|| {
                self.partial
                    .steps
                    .last()
                    .filter(|_| self.partial.active)
                    .map(|(_, step)| step.as_str())
            })
            .filter(|step| !step.trim().is_empty())
    }

    pub(super) fn worktree_label(&self) -> Option<String> {
        self.tree
            .as_ref()
            .map(|tree| {
                format!(
                    "{}  /  {}",
                    self.folder_name().as_deref().unwrap_or(&tree.project.name),
                    tree.branch
                )
            })
            .or_else(|| self.folder_name())
            .or_else(|| self.project.as_ref().map(|p| p.name.clone()))
    }

    pub(super) fn status_label(&self) -> Div {
        let (_, status, tint) = self.agent_status();
        let caption = match (status, self.live.file_count()) {
            ("Changes", 1) => "1 file changed".into(),
            ("Changes", n) if n > 1 => format!("{n} files changed"),
            _ => status.to_owned(),
        };
        row()
            .flex_none()
            .gap(px(5.))
            .when(self.busy || self.cancel.is_some(), |el| {
                el.child(Refresh::loading(12.))
            })
            .child(label(caption, tint, 12.))
    }

    pub(super) fn agent_status(&self) -> (u8, &'static str, u32) {
        if self.partial.permission.is_some() {
            return (0, "Permission needed", GOLD);
        }
        if self.pending_input {
            return (0, "Reply needed", GOLD);
        }
        if self.cancel.is_some() {
            return (1, "Working", 0x54a7ff);
        }
        if self.busy {
            return (1, "Running Git", 0x54a7ff);
        }
        if self.batch.is_some() && !self.needs_attention {
            return (1, "Waiting for group", 0x54a7ff);
        }
        if self.delegated
            && (self.outcome == Some(false)
                || self.turns.last().is_some_and(|turn| turn.interrupted))
        {
            return (0, self.child_status(), GOLD);
        }
        if self.needs_attention
            || self.live.error.is_some()
            || (self.turns.is_empty() && !self.prompt.is_empty())
        {
            return (0, "Needs attention", GOLD);
        }
        if !self.diff.is_empty() {
            return (2, "Changes", GREEN);
        }
        if !self.pr.is_empty() {
            return (3, "PR created", GREEN);
        }
        if !self.pushed.is_empty() {
            return (2, "Pushed", GREEN);
        }
        if self.tree.is_some() && !self.message.is_empty() {
            return (2, "Worktree", MUTED);
        }
        if self.turns.last().is_some_and(|t| !t.user) {
            return (3, "Replied", MUTED);
        }
        (3, "Idle", MUTED)
    }
}
impl State {
    pub(crate) fn has_running_agent(&self) -> bool {
        self.store.threads.iter().any(|t| {
            (t.mode == Mode::Agent || t.researcher || t.batch.is_some()) && t.cancel.is_some()
        })
    }
}
impl Board {
    pub(super) fn changes_button(
        &self,
        id: u64,
        tree: &Tree,
        caption: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = tree.project.name.clone();
        button(caption)
            .id("review-work")
            .on_middle(cx, {
                let name = name.clone();
                move |b, _| b.background_change_page(id, name.clone(), None)
            })
            .on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                b.tabs.changes(id, name.clone());
                b.populate_changes(None);
                cx.notify();
            }))
    }

    pub(crate) fn related_work(&self, issue: &str, cx: &mut Context<Self>) -> Option<Div> {
        let mut threads: Vec<_> = self
            .chat
            .store
            .threads
            .iter()
            .filter(|t| t.linked_to(issue))
            .collect();
        if threads.is_empty() {
            return None;
        }
        threads.sort_by_key(|t| t.agent_status().0);
        let mut list = col()
            .gap(px(6.))
            .child(label("Related work", MUTED, 13.).font_weight(FontWeight::SEMIBOLD));
        let mut rows = col()
            .id("agents")
            .max_h(px(268.))
            .overflow_y_scroll()
            .gap(px(4.));
        for t in threads {
            let id = t.id;
            let repo = t.worktree_label().unwrap_or_default();
            let info = col()
                .id("agent-title")
                .cursor_pointer()
                .on_tab_click(cx, move |b, mode, cx| b.open_chat(id, mode, cx))
                .flex_1()
                .min_w(px(110.))
                .child(label(t.title.clone(), FG, 13.).truncate())
                .when(!repo.is_empty(), |el| {
                    el.child(label(repo, DIM, 12.).font_family("Geist Mono").truncate())
                });
            let mut line = row()
                .id(("agent", id))
                .flex_none()
                .flex_wrap()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(BUTTON_RADIUS))
                .bg(rgb(SURFACE))
                .child(info)
                .child(t.status_label())
                .child(
                    ghost()
                        .child("Chat")
                        .id("open-agent")
                        .on_tab_click(cx, move |b, mode, cx| b.open_chat(id, mode, cx)),
                );
            if let Some(tree) = &t.tree {
                let caption = if !t.diff.is_empty() {
                    "Review changes"
                } else if t.pr.is_empty()
                    && t.target_pr.is_empty()
                    && tree.merge.is_none()
                    && !t.pushed.is_empty()
                {
                    "Prepare PR"
                } else {
                    "View changes"
                };
                line = line.child(self.changes_button(id, tree, caption, cx));
            }
            if !t.pr.is_empty() {
                let url = t.pr.clone();
                line = line.child(
                    button("Open PR")
                        .id("open-agent-pr")
                        .on_tab_click(cx, move |b, mode, cx| b.open_target(&url, mode, cx)),
                );
            }
            rows = rows.child(line);
        }
        list = list.child(rows);
        Some(list)
    }
}

#[test]
fn recent_activity_only_shows_current_work() {
    let mut t = Thread::default();
    t.partial.status("Reading files");
    t.partial.active = true;
    assert_eq!(t.agent_activity(), None);
    t.cancel = Some(Arc::new(AtomicBool::new(false)));
    assert_eq!(t.agent_activity(), Some("Reading files"));
    t.partial
        .plan
        .push(("Run tests".into(), "inProgress".into()));
    assert_eq!(t.agent_activity(), Some("Run tests"));
    t.cancel = None;
    assert_eq!(t.agent_activity(), None);
    t.pr = "https://github.com/org/repo/pull/2".into();
    assert_eq!(t.agent_status().1, "PR created");
}

#[test]
fn build_tracks_its_issue_without_cross_repository_references() {
    let state = State::default();
    let url = "https://github.com/owner/project/issues/42";
    let mut t = state.issue_thread(url, "Fix").unwrap();
    t.links.clear();
    assert!(t.linked_to(url));
    assert_eq!(t.issue_number("Owner/Project"), Some(42));
    assert_eq!(t.issue_number("owner/other"), None);
    assert_eq!(t.agent_status().1, "Needs attention");
    t.cancel = Some(Arc::new(AtomicBool::new(false)));
    assert_eq!(t.agent_status().1, "Working");
    t.cancel = None;
    t.prompt.clear();
    t.diff = "diff".into();
    assert_eq!(t.agent_status().1, "Changes");
    t.needs_attention = true;
    assert_eq!(t.agent_status().1, "Needs attention");
}

#[test]
fn push_banner_restores_old_build_issue_and_records_its_pull() {
    let mut state = State::default();
    let mut t = state
        .issue_thread(
            "https://github.com/org/app/issues/452",
            "Test login and recovery pages",
        )
        .unwrap();
    t.issue_title.clear();
    let branch = "codex/diffy-17-0";
    t.tree = Some(Tree {
        project: Project {
            name: "org/app".into(),
            path: "repo".into(),
        },
        path: "agent".into(),
        issue: None,
        branch: branch.into(),
        base: "main".into(),
        start: "abc".into(),
        merge: None,
        local_merge: None,
    });
    state.store.threads.push(t);
    assert_eq!(
        state.pushed_issue("org/app", branch),
        Some((452, "Test login and recovery pages"))
    );
    assert_eq!(state.pushed_issue("org/else", branch), None);
    let url = "https://github.com/org/app/pull/459";
    assert!(!state.record_pull("org/app", branch, 451, url));
    assert!(state.record_pull("org/app", branch, 452, url));
    assert_eq!(state.store.threads[0].pr, url);
}
