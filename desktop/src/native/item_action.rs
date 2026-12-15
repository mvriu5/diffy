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

pub(super) fn conflicting(item: &V) -> bool {
    item["mergeable"] == "CONFLICTING" || item["mergeStateStatus"] == "DIRTY"
}

pub(super) fn green(item: &V) -> bool {
    item["isDraft"] == false
        && !conflicting(item)
        && matches!(text(item, "mergeStateStatus"), "CLEAN" | "HAS_HOOKS")
        && !matches!(
            text(item, "reviewDecision"),
            "CHANGES_REQUESTED" | "REVIEW_REQUIRED"
        )
        && item["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] == "SUCCESS"
        && !text(item, "headRefOid").is_empty()
}
fn allowed(item: &V, i: usize) -> bool {
    let repo = &item["repository"];
    green(item)
        && matches!(
            text(repo, "viewerPermission"),
            "WRITE" | "ADMIN" | "MAINTAIN"
        )
        && repo[METHODS[i].1] == true
}
fn perform(api: &api::Backend, item: &V, merge: bool, choice: usize) -> Result<()> {
    let id = &item["id"];
    let (query, variables, field) = if merge {
        let latest=api.json("/graphql",Some(json!({"query":"query($id:ID!){node(id:$id){... on PullRequest{state isDraft headRefOid mergeStateStatus mergeable reviewDecision repository{viewerPermission mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed} commits(last:1){nodes{commit{statusCheckRollup{state}}}}}}}","variables":{"id":id}})))?;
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
    } else {
        Err("GitHub did not confirm the action. Please check status and permissions.")
    }
}

impl Board {
    pub(super) fn close_control(
        &self,
        item: &V,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let target = item.clone();
        button(if pr(item) { "Close PR" } else { "Close" })
            .gap(px(ICON_GAP))
            .when(!pr(item), |el| {
                el.child(motion::dropdown(
                    self.panel == "item-action" && self.item_action.item["id"] == item["id"],
                ))
            })
            .id("close-item")
            .on_click(cx.listener(move |b, _, _, cx| {
                b.item_action = Action {
                    item: target.clone(),
                    ..Default::default()
                };
                b.panel = "item-action".into();
                cx.notify()
            }))
    }
    pub(super) fn item_buttons(&self, actions: Div, item: &V, cx: &mut Context<Self>) -> Div {
        let mut actions = actions;
        if !pr(item) {
            actions = actions.child(self.close_control(item, cx));
        }
        if pr(item) {
            let target = item.clone();
            let preferred = METHODS
                .iter()
                .position(|m| item["repository"]["viewerDefaultMergeMethod"] == m.0)
                .filter(|i| allowed(item, *i))
                .or_else(|| (0..METHODS.len()).find(|&i| allowed(item, i)));
            if let Some(choice) = preferred {
                actions = actions.child(
                    primary(self.accent, button("Merge").id("merge-item")).on_click(cx.listener(
                        move |b, _, _, cx| {
                            b.item_action = Action {
                                item: target.clone(),
                                merge: true,
                                choice,
                                ..Default::default()
                            };
                            b.panel = "item-action".into();
                            cx.notify()
                        },
                    )),
                );
            }
        }
        actions
    }
    pub(super) fn item_action_panel(&self, cx: &mut Context<Self>) -> Div {
        let a = &self.item_action;
        let item = &a.item;
        let title = if a.merge {
            "Do you really want to merge this pull request?"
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
            .when_some(a.error, |el, e| {
                el.child(div().text_size(px(13.)).text_color(rgb(RED)).child(e))
            })
            .child(
                row()
                    .justify_end()
                    .gap(px(CONTROL_GAP))
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        button(confirm)
                            .id("confirm")
                            .bg(rgb(if a.merge { self.accent.base } else { 0x902d2a }))
                            .when(a.merge, |el| primary(self.accent, el))
                            .when(!a.merge, |el| el.hover(|s| s.bg(rgb(0xb13734))))
                            .when(a.busy, |el| {
                                el.tab_stop(false).cursor_default().opacity(0.45)
                            })
                            .when(!a.busy, |el| {
                                el.on_click(cx.listener(|b, _, _, cx| b.confirm_item(cx)))
                            }),
                    ),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_center()
            .occlude()
            .p(px(16.))
            .child(motion::dialog(panel, false))
    }
    fn confirm_item(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let a = &mut self.item_action;
        if a.busy {
            return;
        }
        let (item, merge, choice) = (a.item.clone(), a.merge, a.choice);
        a.busy = true;
        a.error = None;
        cx.notify();
        let merged_tip =
            merge.then(|| (repo(&item).to_owned(), text(&item, "headRefOid").to_owned()));
        let task = cx.background_spawn(async move { perform(&api, &item, merge, choice) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.item_action.busy = false;
                match result {
                    Ok(()) => {
                        if let Some((repo, head)) = &merged_tip {
                            b.push_generation += 1;
                            b.pushes.retain(|p| &p.repo != repo || &p.head != head);
                        }
                        b.open_row = None;
                        b.panel.clear();
                        b.refresh(cx)
                    }
                    Err(e) => b.item_action.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
    }
}
#[test]
fn merge_requires_green_head_and_allowed_method() {
    let mut item = json!({"isDraft":false,"headRefOid":"sha","mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","repository":{"viewerPermission":"WRITE","squashMergeAllowed":true},"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]}});
    assert!(allowed(&item, 1));
    assert!(!allowed(&item, 0));
    item["reviewDecision"] = json!("CHANGES_REQUESTED");
    assert!(!allowed(&item, 1));
    item["reviewDecision"] = json!("APPROVED");
    item["mergeStateStatus"] = json!("BEHIND");
    assert!(!allowed(&item, 1));
}
