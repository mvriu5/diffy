use super::*;
#[derive(Default)]
pub(super) struct Action {
    item: V,
    merge: bool,
    pub busy: bool,
    choice: usize,
    error: Option<&'static str>,
}
const METHODS: [(&str, &str); 3] = [
    ("MERGE", "mergeCommitAllowed"),
    ("SQUASH", "squashMergeAllowed"),
    ("REBASE", "rebaseMergeAllowed"),
];

// Readiness drives the badge and notifications. It is not a permission check.
pub(super) fn green(item: &V) -> bool {
    requirement_blocker(item).is_none()
        && matches!(text(item, "mergeStateStatus"), "CLEAN" | "HAS_HOOKS")
        && details::checks(item)["state"] == "SUCCESS"
}

pub(super) fn conflicting(item: &V) -> bool {
    item["mergeable"] == "CONFLICTING" || item["mergeStateStatus"] == "DIRTY"
}

fn requirement_blocker(item: &V) -> Option<&'static str> {
    if !item["state"].is_null() && item["state"] != "OPEN" {
        return Some("This pull request is no longer open.");
    }
    let status = text(item, "mergeStateStatus");
    if item["isDraft"] == true || status == "DRAFT" {
        return Some("Mark this draft ready for review first.");
    }
    if conflicting(item) {
        return Some("Resolve merge conflicts first.");
    }
    match text(item, "reviewDecision") {
        "REVIEW_REQUIRED" => return Some("A required review is outstanding."),
        "CHANGES_REQUESTED" => return Some("A reviewer requested changes."),
        _ => {}
    }
    if item["isDraft"] != false || text(item, "headRefOid").is_empty() {
        return Some("Waiting for pull request details.");
    }
    match status {
        "CLEAN" | "HAS_HOOKS" | "UNSTABLE" => None,
        "BEHIND" => Some("Update the branch before merging."),
        "BLOCKED" => Some("GitHub is blocking this merge. Check the branch requirements."),
        _ => Some("GitHub has not confirmed the merge status yet."),
    }
}

fn merge_blocker(item: &V) -> Option<&'static str> {
    if let Some(reason) = requirement_blocker(item) {
        return Some(reason);
    }
    let repo = &item["repository"];
    if !matches!(
        text(repo, "viewerPermission"),
        "WRITE" | "ADMIN" | "MAINTAIN"
    ) {
        return Some("Write access is required to merge.");
    }
    if !METHODS.iter().any(|method| repo[method.1] == true) {
        return Some("No merge method is enabled for this repository.");
    }
    None
}

fn allowed(item: &V, i: usize) -> bool {
    merge_blocker(item).is_none() && item["repository"][METHODS[i].1] == true
}

fn merge_warning(item: &V) -> Option<&'static str> {
    match text(details::checks(item), "state") {
        "FAILURE" | "ERROR" => Some("Some checks failed. GitHub will enforce required checks."),
        "PENDING" | "EXPECTED" => {
            Some("Checks are still pending. GitHub will enforce required checks.")
        }
        _ if !matches!(text(item, "mergeStateStatus"), "CLEAN" | "HAS_HOOKS") => {
            Some("GitHub may block this merge under the current branch rules.")
        }
        _ => None,
    }
}

fn perform(api: &api::Backend, item: &V, merge: bool, choice: usize) -> Result<()> {
    let id = &item["id"];
    let (query, variables, field) = if merge {
        let latest=api.json("/graphql",Some(json!({"query":"query($id:ID!){node(id:$id){... on PullRequest{state isDraft headRefOid mergeStateStatus mergeable reviewDecision repository{viewerPermission mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed}}}}","variables":{"id":id}})))?;
        let now = &latest["data"]["node"];
        if now["state"] != "OPEN"
            || now["headRefOid"] != item["headRefOid"]
            || !allowed(now, choice)
        {
            return Err("The PR changed or cannot be merged. Please refresh.");
        }
        (
            "mutation($input:MergePullRequestInput!){mergePullRequest(input:$input){pullRequest{merged}}}",
            json!({"input":{"pullRequestId":id,"mergeMethod":METHODS[choice].0,"expectedHeadOid":item["headRefOid"]}}),
            "/data/mergePullRequest/pullRequest/merged",
        )
    } else if pr(item) {
        (
            "mutation($id:ID!){closePullRequest(input:{pullRequestId:$id}){pullRequest{closed}}}",
            json!({"id":id}),
            "/data/closePullRequest/pullRequest/closed",
        )
    } else {
        (
            "mutation($id:ID!,$reason:IssueClosedStateReason!){closeIssue(input:{issueId:$id,stateReason:$reason}){issue{closed}}}",
            json!({"id":id,"reason":if choice==0{"COMPLETED"}else{"NOT_PLANNED"}}),
            "/data/closeIssue/issue/closed",
        )
    };
    let res = api.json(
        "/graphql",
        Some(json!({"query":query,"variables":variables})),
    )?;
    if res.pointer(field) == Some(&V::Bool(true)) {
        Ok(())
    } else if merge {
        Err(
            "GitHub did not confirm the merge. Check branch rules, required reviews and checks on GitHub.",
        )
    } else {
        Err("GitHub did not confirm the action. Please check status and permissions.")
    }
}

impl Board {
    pub(super) fn more_menu(&self, item: &V, review: bool, cx: &mut Context<Self>) -> Div {
        let key = text(item, "id").to_owned();
        let open = self.item_menu.as_ref() == Some(&key);
        let trigger = ghost()
            .id("toggle-more")
            .child("More")
            .child(motion::dropdown(open))
            .when(open, |el| el.bg(rgb(ACTIVE)).text_color(rgb(FG)))
            .on_click(cx.listener(move |b, _, _, cx| {
                if !b.just_closed(&key) {
                    b.item_menu = (!open).then(|| key.clone());
                    cx.notify()
                }
            }));
        let field = div().flex_none().relative().child(trigger);
        if !open {
            return field;
        }
        let url = text(item, "url").to_owned();
        let mut menu = select_list("item-options", 164.)
            .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                if let Some(key) = b.item_menu.take() {
                    b.note_closed(key);
                    cx.notify();
                }
            }))
            .child(
                select_option("copy-item-link", false)
                    .child(icon("copy", MUTED))
                    .child("Copy link")
                    .on_click(cx.listener(move |b, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
                        b.item_menu = None;
                        b.pulse.confirm("Link copied");
                        cx.notify()
                    })),
            );
        if pr(item) {
            let target = item.clone();
            menu = menu.child(
                select_option("begin", false)
                    .child(icon("pr", MUTED))
                    .child("Start review")
                    .on_middle(cx, {
                        let target = target.clone();
                        move |b, _cx| b.open_review(target.clone(), TabMode::Background, _cx)
                    })
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.item_menu = None;
                        b.open_review(target.clone(), TabMode::Foreground, cx)
                    })),
            );
        }
        if !review {
            let target = item.clone();
            menu = menu.child(
                select_option("close-item", false)
                    .child(icon("close", RED))
                    .child(label(
                        if pr(item) { "Close PR" } else { "Close issue" },
                        RED,
                        13.,
                    ))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.item_menu = None;
                        b.item_action = Action {
                            item: target.clone(),
                            ..Default::default()
                        };
                        b.panel = "item-action".into();
                        cx.notify()
                    })),
            );
        }
        dropdown_right(field, menu)
    }
    pub(super) fn item_buttons(&self, actions: Div, item: &V, cx: &mut Context<Self>) -> Div {
        let mut actions = actions;
        if pr(item) {
            if let Some(reason) = merge_blocker(item) {
                return actions.child(
                    submit("Merge", self.accent, true)
                        .id("merge-item")
                        .side_tip(
                            format!("merge-blocked-{}", text(item, "id")),
                            self,
                            cx,
                            || {
                                let open = self
                                    .details
                                    .get(text(item, "id"))
                                    .map_or(0, |d| d.unresolved());
                                col().gap(px(4.)).child(tooltip_label(reason, FG)).when(
                                    open > 0,
                                    |el| {
                                        el.child(tooltip_label(
                                            format!("History · Unresolved review threads: {open}"),
                                            GOLD,
                                        ))
                                    },
                                )
                            },
                        ),
                );
            }
            let target = item.clone();
            let preferred = METHODS
                .iter()
                .position(|m| item["repository"]["viewerDefaultMergeMethod"] == m.0)
                .filter(|i| allowed(item, *i))
                .or_else(|| (0..METHODS.len()).find(|&i| allowed(item, i)));
            if let Some(choice) = preferred {
                actions = actions.child(
                    submit("Merge", self.accent, false)
                        .id("merge-item")
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.item_action = Action {
                                item: target.clone(),
                                merge: true,
                                choice,
                                ..Default::default()
                            };
                            b.panel = "item-action".into();
                            cx.notify()
                        })),
                );
            }
        }
        actions
    }
    pub(super) fn item_action_panel(&self, cx: &mut Context<Self>) -> Div {
        let a = &self.item_action;
        let item = &a.item;
        let title = if a.merge {
            "Merge pull request?"
        } else if pr(item) {
            "Close pull request"
        } else {
            "Close issue"
        };
        let mut panel = dialog_card()
            .w(px(520.))
            .child(heading(title))
            .child(div().child(text(item, "title").to_owned()))
            .child(label(format!("{} #{}", repo(item), number(item)), MUTED, 13.).truncate());
        if a.merge
            && let Some(warning) = merge_warning(item)
        {
            panel = panel.child(label(warning, GOLD, 13.).whitespace_normal());
        }
        let options = if pr(item) {
            vec![]
        } else {
            vec![(0, "Close as completed"), (1, "Close as not planned")]
        };
        for (i, label) in options {
            panel = panel.child(
                row()
                    .gap(px(10.))
                    .cursor_pointer()
                    .id(("choice", i))
                    .child(radio(self.accent, a.choice == i))
                    .child(label)
                    .when(!a.busy, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            b.item_action.choice = i;
                            cx.notify()
                        }))
                    }),
            );
        }
        let confirm = if a.busy {
            "Please wait …"
        } else if a.merge {
            "Merge"
        } else {
            title
        };
        panel = panel
            .when_some(a.error, |el, e| el.child(error_notice(e)))
            .child(
                dialog_footer()
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        button_base()
                            .child(confirm)
                            .id("confirm")
                            .bg(rgb(if a.merge { self.accent.base } else { 0x902d2a }))
                            .when(a.merge, |el| primary(self.accent, el))
                            .when(!a.merge, |el| {
                                el.text_color(rgb(0xffffff)).hover(|s| s.bg(rgb(0xb13734)))
                            })
                            .when(a.busy, |el| {
                                el.tab_stop(false).cursor_default().opacity(0.45)
                            })
                            .when(!a.busy, |el| {
                                el.on_click(cx.listener(|b, _, _, cx| b.confirm_item(cx)))
                            }),
                    ),
            );
        centered_dialog(panel, cx)
    }
    fn confirm_item(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let a = &mut self.item_action;
        if a.busy {
            return;
        }
        let (item, merge, choice) = (a.item.clone(), a.merge, a.choice);
        let id = text(&item, "id").to_owned();
        if self.pending_pulls.hidden(&id) || id.is_empty() {
            return;
        }
        self.open_row = None;
        self.panel.clear();
        let issues = if merge {
            self.pending_pulls
                .begin_merge_issues(Arc::make_mut(&mut self.data), &item)
        } else {
            vec![]
        };
        let saved = self
            .pending_pulls
            .begin_remove(Arc::make_mut(&mut self.data), &id);
        cx.notify();
        let merged_tip =
            merge.then(|| (repo(&item).to_owned(), text(&item, "headRefOid").to_owned()));
        let url = text(&item, "url").to_owned();
        let owner = api.clone();
        let task = cx.background_spawn(async move { perform(&api, &item, merge, choice) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b
                    .api
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &owner))
                {
                    return;
                }
                b.pending_pulls.finish_remove(
                    Arc::make_mut(&mut b.data),
                    &id,
                    saved,
                    result.is_ok(),
                );
                for (issue, row) in issues.into_iter().rev() {
                    b.pending_pulls.finish_remove(
                        Arc::make_mut(&mut b.data),
                        &issue,
                        row,
                        result.is_ok(),
                    );
                }
                if let Err(e) = result {
                    b.error = Some(e);
                } else {
                    if let Some((repo, head)) = &merged_tip {
                        b.pulse.merged = Some(std::time::Instant::now());
                        if b.preferences.sounds.contains("merge-done") {
                            notifications::cue("merge-done")
                        }
                        b.push_generation += 1;
                        b.pushes.retain(|p| &p.repo != repo || &p.head != head);
                        b.cleanup_merged_pr(&url, cx);
                    }
                    b.refresh(cx);
                }
                cx.notify()
            });
        })
        .detach();
    }
}
#[test]
fn conflict_free_pull_still_needs_required_review() {
    let mut item = json!({"state":"OPEN","isDraft":false,"headRefOid":"sha",
        "mergeable":"MERGEABLE","mergeStateStatus":"BLOCKED","reviewDecision":"REVIEW_REQUIRED",
        "repository":{"viewerPermission":"WRITE","mergeCommitAllowed":true}});
    assert_eq!(
        merge_blocker(&item),
        Some("A required review is outstanding.")
    );
    assert!(!allowed(&item, 0));
    item["reviewDecision"] = json!("APPROVED");
    assert!(!allowed(&item, 0));
    item["mergeStateStatus"] = json!("CLEAN");
    assert!(allowed(&item, 0));
    item["reviewDecision"] = json!("REVIEW_REQUIRED");
    assert!(!allowed(&item, 0));
}

#[test]
fn merge_availability_is_independent_of_check_readiness() {
    let mut item = json!({"state":"OPEN","isDraft":false,"headRefOid":"sha","mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","repository":{"viewerPermission":"WRITE","squashMergeAllowed":true}});
    assert!(allowed(&item, 1));
    assert!(!allowed(&item, 0));
    assert!(!green(&item));
    assert!(merge_warning(&item).is_none());
    for state in ["PENDING", "FAILURE", "ERROR", "SUCCESS"] {
        item["commits"] = json!({"nodes":[{"commit":{"statusCheckRollup":{"state":state}}}]});
        assert!(allowed(&item, 1));
        assert_eq!(green(&item), state == "SUCCESS");
        assert_eq!(merge_warning(&item).is_some(), state != "SUCCESS");
    }
    item["mergeStateStatus"] = json!("UNSTABLE");
    assert!(allowed(&item, 1));
    for state in ["BEHIND", "BLOCKED", "UNKNOWN"] {
        item["mergeStateStatus"] = json!(state);
        assert!(!allowed(&item, 1));
        assert!(!green(&item));
    }
    item["mergeStateStatus"] = json!("CLEAN");
    for (field, value) in [
        ("state", json!("CLOSED")),
        ("state", json!("MERGED")),
        ("isDraft", json!(true)),
        ("mergeable", json!("CONFLICTING")),
        ("mergeStateStatus", json!("DIRTY")),
        ("headRefOid", json!("")),
    ] {
        let mut blocked = item.clone();
        blocked[field] = value;
        assert!(!allowed(&blocked, 1));
    }
    item["repository"]["viewerPermission"] = json!("READ");
    assert!(!allowed(&item, 1));
}
