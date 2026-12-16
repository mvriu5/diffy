use super::*;

impl Thread {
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

    fn show_in_agents(&self) -> bool {
        if self.pr.is_empty() {
            return self.mode == Mode::Agent || self.tree.is_some();
        }
        // Keep the PR in chat history and Related work, but only surface follow-up work here.
        self.busy
            || self.cancel.is_some()
            || !self.diff.is_empty()
            || (self.tree.is_some() && self.pushed.is_empty() && !self.message.is_empty())
    }

    fn agent_status(&self) -> (u8, &'static str, u32) {
        if self.cancel.is_some() {
            return (1, "Working", 0x54a7ff);
        }
        if self.busy {
            return (1, "Running Git", 0x54a7ff);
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
        self.store
            .threads
            .iter()
            .any(|t| t.mode == Mode::Agent && t.cancel.is_some())
    }
}
impl Board {
    pub(crate) fn agent_list(&self, issue: Option<&str>, cx: &mut Context<Self>) -> Option<Div> {
        let mut threads: Vec<_> = self
            .chat
            .store
            .threads
            .iter()
            .filter(|t| {
                if let Some(url) = issue {
                    return t.linked_to(url);
                }
                t.show_in_agents()
            })
            .collect();
        if threads.is_empty() {
            return None;
        }
        threads.sort_by_key(|t| t.agent_status().0);
        let mut list = col().gap(px(6.)).child(
            label(
                if issue.is_some() {
                    "Related work"
                } else {
                    "Agents"
                },
                MUTED,
                13.,
            )
            .font_weight(FontWeight::SEMIBOLD),
        );
        let mut rows = col()
            .id("agents")
            .max_h(px(268.))
            .overflow_y_scroll()
            .gap(px(4.));
        for t in threads {
            let id = t.id;
            let (_, status, tint) = t.agent_status();
            let repo = t
                .tree
                .as_ref()
                .map(|tree| format!("{}  /  {}", tree.project.name, tree.branch))
                .or_else(|| t.project.as_ref().map(|p| p.name.clone()))
                .unwrap_or_default();
            let info = col()
                .id("agent-title")
                .cursor_pointer()
                .on_click(cx.listener(move |b, _, _, cx| b.open_chat(id, cx)))
                .flex_1()
                .min_w(px(110.))
                .child(label(t.title.clone(), FG, 13.).truncate())
                .when(!repo.is_empty(), |el| {
                    el.child(label(repo, DIM, 12.).font_family("Geist Mono").truncate())
                });
            let status = if !t.diff.is_empty()
                && t.live.file_count() > 0
                && !t.busy
                && !t.needs_attention
                && t.live.error.is_none()
            {
                let n = t.live.file_count();
                if n == 1 {
                    "1 file changed".into()
                } else {
                    format!("{n} files changed")
                }
            } else {
                status.to_owned()
            };
            let status = label(status, tint, 12.).flex_none();
            let mut line = row()
                .id(("agent", id))
                .flex_none()
                .flex_wrap()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(BUTTON_RADIUS))
                .bg(rgb(SURFACE))
                .child(info)
                .child(if t.cancel.is_some() {
                    motion::loading(status).into_any_element()
                } else {
                    status.into_any_element()
                })
                .child(
                    ghost()
                        .child("Chat")
                        .id("open-agent")
                        .on_click(cx.listener(move |b, _, _, cx| b.open_chat(id, cx))),
                );
            if let Some(tree) = &t.tree {
                let name = tree.project.name.clone();
                let caption = if !t.diff.is_empty() {
                    "Review changes"
                } else if t.pr.is_empty() && !t.pushed.is_empty() {
                    "Prepare PR"
                } else {
                    "View changes"
                };
                line = line.child(button(caption).id("review-work").on_click(cx.listener(
                    move |b, _, _, cx| {
                        b.tabs.changes(id, name.clone());
                        b.populate_changes(None);
                        cx.notify();
                    },
                )));
            }
            if issue.is_none() && !t.origin_issue.is_empty() {
                let url = t.origin_issue.clone();
                line = line.child(
                    ghost()
                        .child("Issue")
                        .id("open-agent-issue")
                        .on_click(cx.listener(move |b, _, _, cx| b.open_target(&url, cx))),
                );
            }
            if !t.pr.is_empty() {
                let url = t.pr.clone();
                line = line.child(
                    button("Open PR")
                        .id("open-agent-pr")
                        .on_click(cx.listener(move |b, _, _, cx| b.open_target(&url, cx))),
                );
            }
            rows = rows.child(line);
        }
        list = list.child(rows);
        Some(list)
    }
}

#[test]
fn published_agent_leaves_overview_until_follow_up_work() {
    let issue = "https://github.com/org/repo/issues/1";
    let mut t = Thread {
        origin_issue: issue.into(),
        mode: Mode::Agent,
        pushed: "abc".into(),
        ..Default::default()
    };
    assert!(t.show_in_agents());
    t.pr = "https://github.com/org/repo/pull/2".into();
    assert!(!t.show_in_agents());
    assert!(t.linked_to(issue));
    let mut restored: Thread = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
    assert!(!restored.show_in_agents());
    restored.busy = true;
    assert!(restored.show_in_agents());
    restored.busy = false;
    restored.diff = "new edits".into();
    assert!(restored.show_in_agents());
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
