//! Everything around merging: missing steps, commit message, auto-merge and branch cleanup.
use super::*;
use gpui::Entity;
use textfield::TextField;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Step {
    Ready,
    Update,
    DisableAuto,
}

/// A step stays pending until GitHub's data reflects it, so it cannot be sent twice.
pub(crate) struct StepState {
    step: Step,
    head: String,
    sending: bool,
    at: std::time::Instant,
}
impl StepState {
    fn pending(&self, step: Step, item: &V) -> bool {
        self.step == step
            && self.at.elapsed().as_secs() < 60
            && (self.sending || step == Step::DisableAuto || self.head == text(item, "headRefOid"))
    }
}

type Request<'a> = &'a dyn Fn(V) -> Result<V>;

const OPTIONS: &str = r#"query($id:ID!){node(id:$id){... on PullRequest{
 mergeHeadline:viewerMergeHeadlineText(mergeType:MERGE) mergeBody:viewerMergeBodyText(mergeType:MERGE)
 squashHeadline:viewerMergeHeadlineText(mergeType:SQUASH) squashBody:viewerMergeBodyText(mergeType:SQUASH)
 BRANCH
}}}"#;
const BRANCH: &str = "state headRefOid headRefName baseRefName isCrossRepository viewerCanDeleteHeadRef headRef{target{oid}} repository{id viewerPermission deleteBranchOnMerge defaultBranchRef{name}}";

/// GraphQL reports refusals next to the data. Known ones get a useful explanation.
pub(super) fn refusal(reply: &V, fallback: &'static str) -> &'static str {
    let message = nodes(&reply["errors"])
        .iter()
        .map(|e| text(e, "message").to_lowercase())
        .collect::<Vec<_>>()
        .join("\n");
    for (part, reason) in [
        (
            "clean status",
            "This pull request has no open requirements. Merge it directly.",
        ),
        (
            "unstable status",
            "Auto-merge needs an open requirement, but this pull request can already be merged.",
        ),
        (
            "auto merge is not allowed",
            "Auto-merge is disabled in the repository settings.",
        ),
        (
            "head branch was modified",
            "The branch received new commits. Refresh and check them first.",
        ),
        (
            "expected head",
            "The branch received new commits. Refresh and check them first.",
        ),
        (
            "merge conflict",
            "The branch has merge conflicts that must be resolved first.",
        ),
        (
            "merge queue",
            "This branch uses a merge queue. Add the pull request on GitHub.",
        ),
        ("protected branch", "Branch protection rules block this."),
        (
            "rate limit",
            "GitHub's rate limit was reached. Try again later.",
        ),
    ] {
        if message.contains(part) {
            return reason;
        }
    }
    fallback
}

fn step_request(step: Step, item: &V) -> (V, &'static str) {
    let id = &item["id"];
    match step {
        Step::Ready => (
            json!({"query":"mutation($id:ID!){markPullRequestReadyForReview(input:{pullRequestId:$id}){pullRequest{isDraft}}}","variables":{"id":id}}),
            "/data/markPullRequestReadyForReview/pullRequest/isDraft",
        ),
        Step::Update => (
            json!({"query":"mutation($id:ID!,$head:GitObjectID!){updatePullRequestBranch(input:{pullRequestId:$id,expectedHeadOid:$head}){pullRequest{id}}}","variables":{"id":id,"head":item["headRefOid"]}}),
            "/data/updatePullRequestBranch/pullRequest/id",
        ),
        Step::DisableAuto => (
            json!({"query":"mutation($id:ID!){disablePullRequestAutoMerge(input:{pullRequestId:$id}){pullRequest{id}}}","variables":{"id":id}}),
            "/data/disablePullRequestAutoMerge/pullRequest/id",
        ),
    }
}

fn perform_step(request: Request, step: Step, item: &V) -> Result<()> {
    if step == Step::Update && text(item, "headRefOid").is_empty() {
        return Err("Waiting for pull request details.");
    }
    let (body, field) = step_request(step, item);
    let reply = request(body)?;
    let confirmed = match reply.pointer(field) {
        Some(V::Bool(draft)) => !draft,
        Some(V::String(_)) => true,
        _ => false,
    };
    if confirmed {
        return Ok(());
    }
    Err(refusal(
        &reply,
        match step {
            Step::Ready => "GitHub did not mark this pull request as ready.",
            Step::Update => "GitHub could not update the branch. It may have changed or conflict.",
            Step::DisableAuto => "GitHub did not disable auto-merge.",
        },
    ))
}

/// Auto-merge is only useful while requirements are open, not for drafts or conflicts.
fn can_enable_auto(item: &V, extra: &V) -> bool {
    merge_blocker(item).is_some()
        && item["isDraft"] == false
        && !conflicting(item)
        && (item["state"].is_null() || item["state"] == "OPEN")
        && extra["repository"]["autoMergeAllowed"] == true
        && extra["viewerCanEnableAutoMerge"] == true
        && !extra["autoMergeRequest"].is_object()
        && METHODS.iter().any(|m| item["repository"][m.1] == true)
}

pub(super) fn enable_auto(request: Request, item: &V, choice: usize, message: V) -> Result<V> {
    let latest = request(
        json!({"query":"query($id:ID!){node(id:$id){... on PullRequest{state isDraft headRefOid viewerCanEnableAutoMerge repository{autoMergeAllowed mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed}}}}","variables":{"id":item["id"]}}),
    )?;
    let now = &latest["data"]["node"];
    if now["state"] != "OPEN" || now["isDraft"] != false || now["headRefOid"] != item["headRefOid"]
    {
        return Err("The pull request changed. Please refresh.");
    }
    if now["repository"]["autoMergeAllowed"] != true
        || now["viewerCanEnableAutoMerge"] != true
        || now["repository"][METHODS[choice].1] != true
    {
        return Err("Auto-merge is not available for this pull request right now.");
    }
    let mut input = message;
    input["pullRequestId"] = item["id"].clone();
    input["mergeMethod"] = METHODS[choice].0.into();
    input["expectedHeadOid"] = item["headRefOid"].clone();
    let reply = request(
        json!({"query":"mutation($input:EnablePullRequestAutoMergeInput!){enablePullRequestAutoMerge(input:$input){pullRequest{autoMergeRequest{mergeMethod enabledBy{login}}}}}","variables":{"input":input}}),
    )?;
    reply
        .pointer("/data/enablePullRequestAutoMerge/pullRequest/autoMergeRequest")
        .filter(|v| v.is_object())
        .cloned()
        .ok_or_else(|| refusal(&reply, "GitHub did not enable auto-merge."))
}

/// Whether the branch may be offered for deletion at all.
fn deletable(pull: &V) -> bool {
    let repo = &pull["repository"];
    let head = text(pull, "headRefName");
    let default = text(&repo["defaultBranchRef"], "name");
    pull["isCrossRepository"] == false
        && !head.is_empty()
        && !default.is_empty()
        && head != default
        && head != text(pull, "baseRefName")
        && repo["deleteBranchOnMerge"] == false
        && matches!(
            text(repo, "viewerPermission"),
            "WRITE" | "MAINTAIN" | "ADMIN"
        )
}

/// Runs only after a confirmed merge. The ref update carries the merged commit as its
/// expected value, so new commits on the branch are never thrown away.
pub(super) fn delete_branch(request: Request, item: &V) -> Result<()> {
    let query = format!("query($id:ID!){{node(id:$id){{... on PullRequest{{{BRANCH}}}}}}}");
    let latest = request(json!({"query":query,"variables":{"id":item["id"]}}))?;
    let now = &latest["data"]["node"];
    if now["state"] != "MERGED" {
        return Err("Merged, but the branch was kept: GitHub has not confirmed its state yet.");
    }
    if now["headRef"].is_null() || now["repository"]["deleteBranchOnMerge"] == true {
        return Ok(());
    }
    let head = &item["headRefOid"];
    if &now["headRefOid"] != head || &now["headRef"]["target"]["oid"] != head {
        return Err("Merged, but the branch was kept because it has new commits.");
    }
    if !deletable(now) || now["viewerCanDeleteHeadRef"] != true {
        return Err("Merged, but you are not allowed to delete the branch.");
    }
    // GitHub may close pull requests that lose their target branch.
    let based = request(json!({
        "query":"query($id:ID!,$base:String!){node(id:$id){... on Repository{pullRequests(states:OPEN,baseRefName:$base,first:1){totalCount}}}}",
        "variables":{"id":now["repository"]["id"],"base":now["headRefName"]}
    }))?;
    match based["data"]["node"]["pullRequests"]["totalCount"].as_u64() {
        Some(0) => {}
        Some(_) => {
            return Err("Merged, but the branch was kept because other pull requests target it.");
        }
        None => return Err("Merged, but the branch could not be checked and was kept."),
    }
    let reply = request(json!({
        "query":"mutation($input:UpdateRefsInput!){updateRefs(input:$input){clientMutationId}}",
        "variables":{"input":{"repositoryId":now["repository"]["id"],"refUpdates":[{
            "name":format!("refs/heads/{}", text(now, "headRefName")),
            "beforeOid":head,"afterOid":"0".repeat(40)
        }]}}
    }))?;
    if reply["errors"].is_null() && reply["data"]["updateRefs"].is_object() {
        Ok(())
    } else {
        Err("Merged, but the branch could not be deleted.")
    }
}

/// The commit message GitHub would use; rebasing keeps the original commits.
fn prefill(options: &V, choice: usize) -> Option<(String, String)> {
    let (headline, body) = match METHODS[choice].0 {
        "MERGE" => ("mergeHeadline", "mergeBody"),
        "SQUASH" => ("squashHeadline", "squashBody"),
        _ => return None,
    };
    Some((
        options[headline].as_str()?.replace(['\r', '\n'], " "),
        options[body].as_str()?.replace("\r\n", "\n"),
    ))
}

/// Only edited parts are sent, so GitHub keeps generating the rest.
fn commit_input(options: &V, choice: usize, headline: &str, body: &str) -> V {
    let mut input = json!({});
    if METHODS[choice].0 == "REBASE" {
        return input;
    }
    let default = prefill(options, choice);
    if !headline.trim().is_empty() && default.as_ref().is_none_or(|d| d.0 != headline) {
        input["commitHeadline"] = headline.trim().into();
    }
    let changed = match &default {
        Some(d) => d.1 != body,
        None => !body.trim().is_empty(),
    };
    if changed {
        input["commitBody"] = body.into();
    }
    input
}

pub(super) struct Message {
    token: Arc<()>,
    options: Option<Result<V>>,
    headline: Entity<TextField>,
    body: Entity<TextField>,
    pub delete: bool,
}
impl Message {
    pub fn input(&self, choice: usize, cx: &App) -> V {
        let options = match &self.options {
            Some(Ok(v)) => v,
            _ => &V::Null,
        };
        commit_input(
            options,
            choice,
            self.headline.read(cx).text(),
            self.body.read(cx).text(),
        )
    }
    pub fn deletes(&self) -> bool {
        self.delete && matches!(&self.options, Some(Ok(v)) if deletable(v))
    }
    /// Follows the chosen method unless the text was edited.
    fn fill(&mut self, choice: usize, cx: &mut App) {
        let Some(Ok(options)) = &self.options else {
            return;
        };
        let Some((headline, body)) = prefill(options, choice) else {
            return;
        };
        let known: Vec<_> = (0..METHODS.len())
            .filter_map(|i| prefill(options, i))
            .collect();
        for (field, new, unedited) in [
            (
                &self.headline,
                headline,
                known.iter().map(|d| &d.0).collect::<Vec<_>>(),
            ),
            (&self.body, body, known.iter().map(|d| &d.1).collect()),
        ] {
            field.update(cx, |f, cx| {
                if f.text().is_empty() || unedited.iter().any(|t| *t == f.text()) {
                    f.set_text(&new, cx)
                }
            });
        }
    }
}

impl Board {
    fn open_merge(&mut self, item: V, choice: usize, auto: bool, cx: &mut Context<Self>) {
        self.panel = "item-action".into();
        cx.notify();
        let last = &self.item_action;
        // Keep the message of an attempt that failed.
        if last.error.is_some()
            && last.message.is_some()
            && last.auto == auto
            && last.item["id"] == item["id"]
            && last.item["repository"] == item["repository"]
        {
            self.item_action.item = item;
            return;
        }
        let token = Arc::new(());
        let message = Message {
            token: token.clone(),
            options: None,
            headline: self.text_entry("Default title from GitHub", false, "", cx),
            body: self.text_entry("Default description from GitHub", true, "", cx),
            delete: false,
        };
        let id = item["id"].clone();
        self.item_action = Action {
            item,
            merge: true,
            auto,
            choice,
            message: Some(message),
            ..Default::default()
        };
        let Some(api) = self.api.clone() else { return };
        let task = cx.background_spawn(async move {
            let reply = api.json(
                "/graphql",
                Some(json!({"query":OPTIONS.replace("BRANCH", BRANCH),"variables":{"id":id}})),
            )?;
            let node = &reply["data"]["node"];
            if node["state"].is_string() {
                Ok(node.clone())
            } else {
                Err("Could not load the commit message.")
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                let choice = b.item_action.choice;
                if let Some(message) = &mut b.item_action.message
                    && Arc::ptr_eq(&message.token, &token)
                {
                    message.options = Some(result);
                    message.fill(choice, cx);
                    cx.notify()
                }
            });
        })
        .detach();
    }

    fn choose_method(&mut self, choice: usize, cx: &mut Context<Self>) {
        self.item_action.choice = choice;
        if let Some(message) = &mut self.item_action.message {
            message.fill(choice, cx)
        }
        cx.notify()
    }

    fn run_step(&mut self, item: &V, step: Step, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let key = text(item, "id").to_owned();
        let Some(d) = self.details.get_mut(&key) else {
            return;
        };
        if d.step
            .as_ref()
            .is_some_and(|s| s.pending(step, item) || s.sending)
        {
            return;
        }
        d.step_error = None;
        d.step = Some(StepState {
            step,
            head: text(item, "headRefOid").to_owned(),
            sending: true,
            at: std::time::Instant::now(),
        });
        cx.notify();
        let (client, item) = (api.clone(), item.clone());
        let task = cx.background_spawn(async move {
            perform_step(&|body| client.json("/graphql", Some(body)), step, &item)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                if let Some(d) = b.details.get_mut(&key) {
                    d.step_error = result.err();
                    if let Some(state) = &mut d.step {
                        state.sending = false;
                    }
                    if result.is_err() {
                        d.step = None;
                    } else if step == Step::DisableAuto {
                        d.step = None;
                        d.set_auto_merge(V::Null);
                    }
                }
                b.changed_detail(&key, true, cx);
                b.manual_refresh(cx);
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn confirm_auto(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let a = &mut self.item_action;
        let Some(message) = &a.message else { return };
        if a.busy {
            return;
        }
        let (item, choice, input) = (a.item.clone(), a.choice, message.input(a.choice, cx));
        a.busy = true;
        a.error = None;
        cx.notify();
        let key = text(&item, "id").to_owned();
        let client = api.clone();
        let task = cx.background_spawn(async move {
            enable_auto(
                &|body| client.json("/graphql", Some(body)),
                &item,
                choice,
                input,
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.item_action.busy = false;
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                match result {
                    Ok(auto) => {
                        if b.panel == "item-action" {
                            b.panel.clear();
                        }
                        if let Some(d) = b.details.get_mut(&key) {
                            d.set_auto_merge(auto);
                        }
                        b.pulse.confirm("Auto-merge enabled");
                        // The pull request stays on the dashboard until GitHub merges it.
                        b.changed_detail(&key, true, cx);
                        b.manual_refresh(cx);
                    }
                    Err(e) => b.item_action.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn merge_controls(&self, mut actions: Div, item: &V, cx: &mut Context<Self>) -> Div {
        let detail = self.details.get(text(item, "id"));
        let extra = detail.map_or(&V::Null, |d| d.extra());
        let pending = |step| {
            detail
                .and_then(|d| d.step.as_ref())
                .is_some_and(|s| s.pending(step, item))
        };
        let step = |step, id: &'static str, title, wait, cx: &mut Context<Self>| {
            let busy = pending(step);
            let target = item.clone();
            pending_button(if busy { wait } else { title }, busy)
                .id(id)
                .when(!busy, |el| {
                    el.on_click(cx.listener(move |b, _, _, cx| b.run_step(&target, step, cx)))
                })
        };
        if extra["autoMergeRequest"].is_object() {
            let method = METHODS
                .iter()
                .position(|m| extra["autoMergeRequest"]["mergeMethod"] == m.0)
                .map_or("", |i| [" · Merge", " · Squash", " · Rebase"][i]);
            actions = actions.child(label(
                format!("Auto-merge on{method}"),
                self.accent.light,
                13.,
            ));
            if extra["viewerCanDisableAutoMerge"] == true {
                actions = actions.child(step(
                    Step::DisableAuto,
                    "disable-auto-merge",
                    "Disable auto-merge",
                    "Disabling …",
                    cx,
                ));
            }
        }
        if item["isDraft"] == true && extra["viewerCanUpdate"] == true {
            actions = actions.child(step(
                Step::Ready,
                "ready-for-review",
                "Ready for review",
                "Marking as ready …",
                cx,
            ));
        }
        let behind = item["mergeStateStatus"] == "BEHIND" && !conflicting(item);
        if behind && extra["viewerCanUpdateBranch"] == true {
            actions = actions.child(step(
                Step::Update,
                "update-branch",
                "Update branch",
                "Updating branch …",
                cx,
            ));
        }
        let preferred = |usable: &dyn Fn(usize) -> bool| {
            METHODS
                .iter()
                .position(|m| item["repository"]["viewerDefaultMergeMethod"] == m.0)
                .filter(|i| usable(*i))
                .or_else(|| (0..METHODS.len()).find(|i| usable(*i)))
        };
        if can_enable_auto(item, extra)
            && let Some(choice) = preferred(&|i| item["repository"][METHODS[i].1] == true)
        {
            let target = item.clone();
            actions = actions.child(
                button("Enable auto-merge")
                    .id("enable-auto-merge")
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.open_merge(target.clone(), choice, true, cx)
                    })),
            );
        }
        if let Some(reason) = merge_blocker(item) {
            let denied = detail.is_some_and(|d| d.loaded())
                && ((item["isDraft"] == true && extra["viewerCanUpdate"] != true)
                    || (behind && extra["viewerCanUpdateBranch"] != true));
            return actions.child(
                submit("Merge", self.accent, true)
                    .id("merge-item")
                    .side_tip(
                        format!("merge-blocked-{}", text(item, "id")),
                        self,
                        cx,
                        || {
                            let open = detail.map_or(0, |d| d.unresolved());
                            col()
                                .gap(px(4.))
                                .child(tooltip_label(reason, FG))
                                .when(denied, |el| {
                                    el.child(tooltip_label(
                                        "You do not have permission to do this.",
                                        MUTED,
                                    ))
                                })
                                .when(open > 0, |el| {
                                    el.child(tooltip_label(
                                        format!("History · Unresolved review threads: {open}"),
                                        GOLD,
                                    ))
                                })
                        },
                    ),
            );
        }
        if let Some(choice) = preferred(&|i| allowed(item, i)) {
            let target = item.clone();
            actions = actions.child(
                submit("Merge", self.accent, false)
                    .id("merge-item")
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.open_merge(target.clone(), choice, false, cx)
                    })),
            );
        }
        actions
    }

    /// Method, commit message and branch cleanup inside the merge dialog.
    pub(super) fn merge_fields(&self, cx: &mut Context<Self>) -> Div {
        let a = &self.item_action;
        let mut view = col().gap(px(GROUP_GAP));
        if a.auto {
            view = view.child(
                label(
                    "GitHub merges this pull request as soon as all requirements are met.",
                    MUTED,
                    13.,
                )
                .whitespace_normal(),
            );
        } else if let Some(warning) = merge_warning(&a.item) {
            view = view.child(label(warning, GOLD, 13.).whitespace_normal());
        }
        let mut methods = col().gap(px(ICON_GAP));
        for (i, title) in [
            "Create a merge commit",
            "Squash and merge",
            "Rebase and merge",
        ]
        .into_iter()
        .enumerate()
        {
            if a.item["repository"][METHODS[i].1] != true {
                continue;
            }
            methods = methods.child(
                focus::reachable(row())
                    .gap(px(10.))
                    .rounded(px(SMALL_RADIUS))
                    .cursor_pointer()
                    .id(("merge-method", i))
                    .child(radio(self.accent, a.choice == i))
                    .child(title)
                    .when(!a.busy, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| b.choose_method(i, cx)))
                    }),
            );
        }
        view = view.child(methods);
        let Some(message) = &a.message else {
            return view;
        };
        if METHODS[a.choice].0 != "REBASE" {
            view = view.child(match &message.options {
                None => loading_lines(3),
                Some(result) => col()
                    .gap(px(ICON_GAP))
                    .child(label("Commit message", MUTED, 13.))
                    .child(div().text_size(px(13.)).child(message.headline.clone()))
                    .child(div().text_size(px(13.)).child(message.body.clone()))
                    .when(result.is_err(), |el| {
                        el.child(label(
                            "The suggestion could not be loaded. Empty fields use GitHub's default.",
                            GOLD,
                            12.,
                        ))
                    }),
            });
        }
        match &message.options {
            Some(Ok(options)) if !a.auto && deletable(options) => {
                let name = text(options, "headRefName");
                view = view.child(
                    focus::reachable(row())
                        .gap(px(10.))
                        .min_w_0()
                        .rounded(px(SMALL_RADIUS))
                        .cursor_pointer()
                        .id("delete-branch")
                        .child(focus::checkbox(self.accent, message.delete))
                        .child(
                            label(format!("Delete branch {name} after merging"), FG, 13.)
                                .min_w_0()
                                .truncate(),
                        )
                        .when(!a.busy, |el| {
                            el.on_click(cx.listener(|b, _, _, cx| {
                                if let Some(m) = &mut b.item_action.message {
                                    m.delete = !m.delete;
                                }
                                cx.notify()
                            }))
                        }),
                );
            }
            Some(Ok(options))
                if options["repository"]["deleteBranchOnMerge"] == true
                    && options["isCrossRepository"] == false =>
            {
                view = view.child(label(
                    "GitHub deletes the branch automatically after merging.",
                    MUTED,
                    12.,
                ));
            }
            _ => {}
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn pull() -> V {
        json!({"id":"P","headRefOid":"sha","isDraft":false,"state":"OPEN","mergeable":"MERGEABLE",
            "mergeStateStatus":"BLOCKED","repository":{"viewerPermission":"WRITE","squashMergeAllowed":true}})
    }

    #[test]
    fn steps_use_the_expected_head_and_need_confirmation() {
        let sent = RefCell::new(V::Null);
        let run = |step, reply: V| {
            perform_step(
                &|body| {
                    *sent.borrow_mut() = body;
                    Ok(reply.clone())
                },
                step,
                &pull(),
            )
        };
        let ready = |draft: bool| json!({"data":{"markPullRequestReadyForReview":{"pullRequest":{"isDraft":draft}}}});
        assert!(run(Step::Ready, ready(false)).is_ok());
        assert!(run(Step::Ready, ready(true)).is_err());
        let updated = json!({"data":{"updatePullRequestBranch":{"pullRequest":{"id":"P"}}}});
        assert!(run(Step::Update, updated).is_ok());
        assert_eq!(sent.borrow()["variables"], json!({"id":"P","head":"sha"}));
        let conflict =
            json!({"data":null,"errors":[{"message":"merge conflict between base and head"}]});
        assert_eq!(
            run(Step::Update, conflict),
            Err("The branch has merge conflicts that must be resolved first.")
        );
    }

    #[test]
    fn a_step_stays_pending_until_the_head_changes() {
        let mut item = pull();
        let state = StepState {
            step: Step::Update,
            head: "sha".into(),
            sending: false,
            at: std::time::Instant::now(),
        };
        assert!(state.pending(Step::Update, &item));
        assert!(!state.pending(Step::Ready, &item));
        item["headRefOid"] = json!("new");
        assert!(!state.pending(Step::Update, &item));
    }

    #[test]
    fn auto_merge_is_only_offered_while_requirements_are_open() {
        let extra = json!({"viewerCanEnableAutoMerge":true,"repository":{"autoMergeAllowed":true}});
        let mut item = pull();
        assert!(can_enable_auto(&item, &extra));
        for (field, value) in [
            ("isDraft", json!(true)),
            ("mergeable", json!("CONFLICTING")),
            ("mergeStateStatus", json!("CLEAN")),
            ("state", json!("MERGED")),
        ] {
            let mut other = item.clone();
            other[field] = value;
            assert!(!can_enable_auto(&other, &extra));
        }
        let mut active = extra.clone();
        active["autoMergeRequest"] = json!({"mergeMethod":"SQUASH"});
        assert!(!can_enable_auto(&item, &active));
        item["repository"]["squashMergeAllowed"] = json!(false);
        assert!(!can_enable_auto(&item, &extra));
    }

    #[test]
    fn auto_merge_rechecks_and_reports_known_refusals() {
        let now = json!({"state":"OPEN","isDraft":false,"headRefOid":"sha","viewerCanEnableAutoMerge":true,
            "repository":{"autoMergeAllowed":true,"squashMergeAllowed":true}});
        let sent = RefCell::new(vec![]);
        let run = |now: &V, reply: V| {
            sent.borrow_mut().clear();
            enable_auto(
                &|body| {
                    let query = text(&body, "query").starts_with("query");
                    sent.borrow_mut().push(body);
                    Ok(if query {
                        json!({"data":{"node":now}})
                    } else {
                        reply.clone()
                    })
                },
                &pull(),
                1,
                json!({"commitHeadline":"Mine"}),
            )
        };
        let done = json!({"data":{"enablePullRequestAutoMerge":{"pullRequest":{"autoMergeRequest":{"mergeMethod":"SQUASH"}}}}});
        assert!(run(&now, done.clone()).is_ok());
        assert_eq!(
            sent.borrow()[1]["variables"]["input"],
            json!({"commitHeadline":"Mine","pullRequestId":"P","mergeMethod":"SQUASH","expectedHeadOid":"sha"})
        );
        let clean = json!({"data":{"enablePullRequestAutoMerge":null},"errors":[{"message":"Pull request Pull request is in clean status"}]});
        assert_eq!(
            run(&now, clean),
            Err("This pull request has no open requirements. Merge it directly.")
        );
        let mut moved = now.clone();
        moved["headRefOid"] = json!("other");
        assert!(run(&moved, done).is_err());
        assert_eq!(sent.borrow().len(), 1);
    }

    #[test]
    fn only_edited_message_parts_are_sent() {
        let options = json!({"mergeHeadline":"Merge #1","mergeBody":"Title","squashHeadline":"Title (#1)","squashBody":"a\r\nb"});
        assert_eq!(commit_input(&options, 1, "Title (#1)", "a\nb"), json!({}));
        assert_eq!(
            commit_input(&options, 1, "Mine", "a\nb"),
            json!({"commitHeadline":"Mine"})
        );
        // Clearing the description is a deliberate choice, an empty title is not.
        assert_eq!(commit_input(&options, 0, " ", ""), json!({"commitBody":""}));
        assert_eq!(commit_input(&options, 2, "Mine", "text"), json!({}));
        assert_eq!(commit_input(&V::Null, 1, "", ""), json!({}));
        assert_eq!(
            commit_input(&V::Null, 1, "Mine", "b"),
            json!({"commitHeadline":"Mine","commitBody":"b"})
        );
    }

    #[test]
    fn branch_deletion_is_limited_to_the_merged_head() {
        let now = json!({"state":"MERGED","headRefOid":"sha","headRefName":"feat","baseRefName":"main","isCrossRepository":false,
            "viewerCanDeleteHeadRef":true,"headRef":{"target":{"oid":"sha"}},
            "repository":{"id":"R","viewerPermission":"WRITE","deleteBranchOnMerge":false,"defaultBranchRef":{"name":"main"}}});
        let sent = RefCell::new(vec![]);
        let stacked = std::cell::Cell::new(0);
        let run = |now: &V| {
            sent.borrow_mut().clear();
            let result = delete_branch(
                &|body| {
                    let query = text(&body, "query").starts_with("query");
                    let based = body["variables"]["base"] == "feat";
                    sent.borrow_mut().push(body);
                    Ok(if based {
                        json!({"data":{"node":{"pullRequests":{"totalCount":stacked.get()}}}})
                    } else if query {
                        json!({"data":{"node":now}})
                    } else {
                        json!({"data":{"updateRefs":{"clientMutationId":null}}})
                    })
                },
                &pull(),
            );
            (result.is_ok(), sent.borrow().len())
        };
        assert_eq!(run(&now), (true, 3));
        assert_eq!(
            sent.borrow()[2]["variables"]["input"]["refUpdates"][0],
            json!({"name":"refs/heads/feat","beforeOid":"sha","afterOid":"0".repeat(40)})
        );
        stacked.set(1);
        assert_eq!(run(&now), (false, 2));
        stacked.set(0);
        let with = |path: &str, value: V| {
            let mut v = now.clone();
            *v.pointer_mut(path).unwrap() = value;
            run(&v)
        };
        // Already gone, or GitHub removes it on its own.
        assert_eq!(with("/headRef", V::Null), (true, 1));
        assert_eq!(
            with("/repository/deleteBranchOnMerge", json!(true)),
            (true, 1)
        );
        for (path, value) in [
            ("/state", json!("OPEN")),
            ("/headRef/target/oid", json!("new")),
            ("/isCrossRepository", json!(true)),
            ("/headRefName", json!("main")),
            ("/viewerCanDeleteHeadRef", json!(false)),
            ("/repository/viewerPermission", json!("READ")),
        ] {
            assert_eq!(with(path, value), (false, 1), "{path}");
        }
    }
}
