//! Reactions and in-place comment edits.
use super::*;
use gpui::{Entity, SharedString};

const SOCIAL: &str =
    "viewerCanReact viewerCanUpdate reactionGroups{content viewerHasReacted reactors{totalCount}}";
const META: &str = "viewerCanLabel viewerCanAssign labels(first:100){nodes{name color}} assignees(first:100){nodes{login avatarUrl(size:40)}} SOCIAL";
const REACTIONS: [(&str, &str, &str); 8] = [
    ("THUMBS_UP", "👍", "Thumbs up"),
    ("THUMBS_DOWN", "👎", "Thumbs down"),
    ("LAUGH", "😄", "Laugh"),
    ("HOORAY", "🎉", "Hooray"),
    ("CONFUSED", "😕", "Confused"),
    ("HEART", "❤️", "Heart"),
    ("ROCKET", "🚀", "Rocket"),
    ("EYES", "👀", "Eyes"),
];

pub(super) fn expand(query: &str) -> String {
    query.replace("META", META).replace("SOCIAL", SOCIAL)
}

/// Idempotent, so a refresh in between cannot count a reaction twice.
fn set_reaction(subject: &mut V, content: &str, on: bool) {
    let groups = &mut subject["reactionGroups"];
    if !groups.is_array() {
        *groups = json!([]);
    }
    let groups = groups.as_array_mut().unwrap();
    let at = groups
        .iter()
        .position(|g| g["content"] == content)
        .unwrap_or_else(|| {
            groups.push(
                json!({"content":content,"viewerHasReacted":false,"reactors":{"totalCount":0}}),
            );
            groups.len() - 1
        });
    let group = &mut groups[at];
    if (group["viewerHasReacted"] == true) == on {
        return;
    }
    let count = group["reactors"]["totalCount"].as_u64().unwrap_or_default();
    group["viewerHasReacted"] = on.into();
    group["reactors"]["totalCount"] = if on {
        count + 1
    } else {
        count.saturating_sub(1)
    }
    .into();
}

fn reaction_request(id: &str, content: &str, on: bool) -> V {
    let op = if on { "addReaction" } else { "removeReaction" };
    json!({
        "query":format!("mutation($id:ID!,$content:ReactionContent!){{{op}(input:{{subjectId:$id,content:$content}}){{subject{{id}}}}}}"),
        "variables":{"id":id,"content":content}
    })
}

/// A comment, review or the item itself, which is stored under its own detail key.
pub(super) fn subject<'a>(d: &'a mut Detail, key: &str, id: &str) -> Option<&'a mut V> {
    if key == id {
        return d.extra.as_mut();
    }
    let rows = d.comments.as_mut()?.as_mut().ok()?;
    for row in rows {
        if row["id"] == id {
            return Some(row);
        }
        let messages = row
            .get_mut("threads")
            .and_then(V::as_array_mut)
            .into_iter()
            .flatten()
            .filter_map(|t| t.pointer_mut("/comments/nodes")?.as_array_mut())
            .flatten();
        for message in messages {
            if message["id"] == id {
                return Some(message);
            }
        }
    }
    None
}

pub(crate) struct Draft {
    item: String,
    kind: String,
    /// The version this draft started from.
    original: String,
    remote: Option<String>,
    field: Entity<textfield::TextField>,
    open: bool,
    saving: bool,
    error: Option<&'static str>,
}

#[derive(Debug, PartialEq)]
enum Saved {
    Done(String),
    /// Somebody else changed the comment; carries GitHub's current text.
    Changed(String),
}

fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn save(
    request: &impl Fn(V) -> Result<V>,
    id: &str,
    kind: &str,
    original: &str,
    body: &str,
) -> Result<Saved> {
    let (op, key, field) = match kind {
        "IssueComment" => ("updateIssueComment", "id", "issueComment"),
        "PullRequestReviewComment" => (
            "updatePullRequestReviewComment",
            "pullRequestReviewCommentId",
            "pullRequestReviewComment",
        ),
        "PullRequestReview" => (
            "updatePullRequestReview",
            "pullRequestReviewId",
            "pullRequestReview",
        ),
        _ => return Err("This comment cannot be edited."),
    };
    let reply = request(
        json!({"query":"query($id:ID!){node(id:$id){... on Comment{body} ... on Updatable{viewerCanUpdate}}}","variables":{"id":id}}),
    )?;
    let now = &reply["data"]["node"];
    let Some(current) = now["body"].as_str().map(plain) else {
        return Err("This comment is no longer available.");
    };
    if now["viewerCanUpdate"] != true {
        return Err("You are not allowed to edit this comment.");
    }
    if current != original {
        return Ok(Saved::Changed(current));
    }
    let query = format!(
        "mutation($id:ID!,$body:String!){{{op}(input:{{{key}:$id,body:$body}}){{{field}{{id body}}}}}}"
    );
    let reply = request(json!({"query":query,"variables":{"id":id,"body":body}}))?;
    reply["data"][op][field]["body"]
        .as_str()
        .map(|text| Saved::Done(text.to_owned()))
        .ok_or("GitHub did not save the comment.")
}

impl Board {
    /// Lets a finished change win over a conversation that was requested before it.
    pub(crate) fn changed_detail(&mut self, key: &str, reload: bool, cx: &mut Context<Self>) {
        let Some(d) = self.details.get_mut(key) else {
            return;
        };
        d.generation += 1;
        let pending = std::mem::take(&mut d.loading);
        d.requested = None;
        if !(reload || pending) {
            return;
        }
        let item = self
            .tabs
            .items()
            .chain(&self.data.assigned)
            .chain(&self.data.reviews)
            .find(|v| text(v, "id") == key)
            .cloned();
        if let Some(item) = item {
            self.refresh_detail(&item, cx)
        }
    }

    fn react(&mut self, key: &str, id: &str, content: &str, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let Some(d) = self.details.get_mut(key) else {
            return;
        };
        let pending = (id.to_owned(), content.to_owned());
        if d.reacting.contains(&pending) {
            return;
        }
        let Some(target) = subject(d, key, id) else {
            return;
        };
        let on = !nodes(&target["reactionGroups"])
            .iter()
            .any(|g| g["content"] == content && g["viewerHasReacted"] == true);
        set_reaction(target, content, on);
        d.reacting.insert(pending.clone());
        self.edits.flow.reacting = None;
        cx.notify();
        let body = reaction_request(id, content, on);
        let client = api.clone();
        let task = cx.background_spawn(async move {
            let reply = client.json("/graphql", Some(body))?;
            let op = if on { "addReaction" } else { "removeReaction" };
            if reply["data"][op]["subject"]["id"].is_string() {
                Ok(())
            } else {
                Err("GitHub did not save the reaction.")
            }
        });
        let key = key.to_owned();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let Some(d) = b.details.get_mut(&key) else {
                    return;
                };
                d.reacting.remove(&pending);
                if let Some(target) = subject(d, &key, &pending.0) {
                    set_reaction(target, &pending.1, if result.is_ok() { on } else { !on });
                }
                if let Err(e) = result {
                    b.error = Some(e)
                }
                b.changed_detail(&key, false, cx);
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn reactions(&self, key: &str, v: &V, cx: &mut Context<Self>) -> Option<Div> {
        let id = v["id"].as_str().unwrap_or(key);
        let allowed = v["viewerCanReact"] == true && self.api.is_some();
        let groups = nodes(&v["reactionGroups"]);
        let count = |content: &str| {
            groups
                .iter()
                .find(|g| g["content"] == content)
                .map_or((0, false), |g| {
                    (
                        g["reactors"]["totalCount"].as_u64().unwrap_or_default(),
                        g["viewerHasReacted"] == true,
                    )
                })
        };
        if !allowed && REACTIONS.iter().all(|r| count(r.0).0 == 0) {
            return None;
        }
        let open = allowed && self.edits.flow.reacting.as_deref() == Some(id);
        let mut bar = row().flex_wrap().gap(px(5.));
        for (content, emoji, name) in REACTIONS {
            let (n, mine) = count(content);
            if n == 0 && !open {
                continue;
            }
            let (key, id) = (key.to_owned(), id.to_owned());
            let tip = format!("react-{id}-{content}");
            bar = bar.child(
                button_base()
                    .h(px(24.))
                    .px(px(7.))
                    .border_1()
                    .border_color(rgb(if mine { self.accent.base } else { LINE }))
                    .bg(rgb(if mine { self.accent.dark } else { SURFACE }))
                    .text_size(px(12.))
                    .child(emoji)
                    .when(n > 0, |el| {
                        el.child(label(
                            n.to_string(),
                            if mine { self.accent.light } else { MUTED },
                            12.,
                        ))
                    })
                    .id(SharedString::from(tip.clone()))
                    .side_tip(tip, self, cx, || tooltip_label(name, FG))
                    .when(!allowed, |el| el.tab_stop(false).cursor_default())
                    .when(allowed, |el| {
                        el.hover(|s| s.bg(rgb(ACTIVE))).on_click(
                            cx.listener(move |b, _, _, cx| b.react(&key, &id, content, cx)),
                        )
                    }),
            );
        }
        if allowed {
            let id = id.to_owned();
            bar = bar.child(
                ghost()
                    .h(px(24.))
                    .px(px(7.))
                    .text_size(px(12.))
                    .child(if open { "Cancel" } else { "React" })
                    .id(SharedString::from(format!("react-{id}")))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.edits.flow.reacting = (!open).then(|| id.clone());
                        cx.notify()
                    })),
            );
        }
        Some(bar)
    }

    // ---------- editing ----------

    pub(crate) fn focused_draft(&self, window: &Window, cx: &App) -> Option<String> {
        self.edits
            .flow
            .drafts
            .iter()
            .find(|(_, d)| d.open && d.field.read(cx).focus_handle().is_focused(window))
            .map(|(id, _)| id.clone())
    }

    /// Hides the editor. Changed text stays available as a draft.
    pub(crate) fn close_comment_edit(&mut self, id: &str, cx: &mut Context<Self>) {
        let drafts = &mut self.edits.flow.drafts;
        if let Some(d) = drafts.get_mut(id) {
            if d.saving {
                return;
            }
            d.open = false;
            if d.field.read(cx).text() == d.original {
                drafts.remove(id);
            }
        }
        cx.notify()
    }

    fn open_comment_edit(&mut self, item: &str, v: &V, cx: &mut Context<Self>) {
        let id = text(v, "id");
        if !self.edits.flow.drafts.contains_key(id) {
            let original = plain(text(v, "body"));
            let field = self.text_entry("Comment · Markdown", true, &original, cx);
            self.edits.flow.drafts.insert(
                id.to_owned(),
                Draft {
                    item: item.to_owned(),
                    kind: text(v, "__typename").to_owned(),
                    original,
                    remote: None,
                    field,
                    open: true,
                    saving: false,
                    error: None,
                },
            );
        }
        let draft = self.edits.flow.drafts.get_mut(id).unwrap();
        draft.open = true;
        let field = draft.field.clone();
        self.focus_soon(&field, cx)
    }

    pub(crate) fn save_comment_edit(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let Some(d) = self.edits.flow.drafts.get_mut(id) else {
            return;
        };
        let body = d.field.read(cx).text().to_owned();
        if d.saving || d.remote.is_some() || body.trim().is_empty() || body == d.original {
            return;
        }
        d.saving = true;
        d.error = None;
        d.field.update(cx, |f, _| f.disabled = true);
        let (item, kind, original) = (d.item.clone(), d.kind.clone(), d.original.clone());
        cx.notify();
        let id = id.to_owned();
        let target = id.clone();
        let client = api.clone();
        let task = cx.background_spawn(async move {
            save(
                &|body| client.json("/graphql", Some(body)),
                &target,
                &kind,
                &original,
                &body,
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let done = b.finish_comment_edit(&id, result, cx);
                if let Some(body) = done {
                    if let Some(target) = b
                        .details
                        .get_mut(&item)
                        .and_then(|d| subject(d, &item, &id))
                    {
                        target["body"] = body.into();
                    }
                    b.changed_detail(&item, false, cx);
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn finish_comment_edit(
        &mut self,
        id: &str,
        result: Result<Saved>,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let d = self.edits.flow.drafts.get_mut(id)?;
        d.saving = false;
        d.field.update(cx, |f, _| f.disabled = false);
        match result {
            Ok(Saved::Done(body)) => {
                self.edits.flow.drafts.remove(id);
                return Some(body);
            }
            Ok(Saved::Changed(remote)) => {
                d.open = true;
                d.remote = Some(remote)
            }
            Err(e) => {
                d.open = true;
                d.error = Some(e)
            }
        }
        None
    }

    pub(super) fn edit_button(
        &self,
        item: &V,
        v: &V,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<Div>> {
        let id = text(v, "id");
        let draft = self.edits.flow.drafts.get(id);
        if v["viewerCanUpdate"] != true
            || text(v, "body").trim().is_empty()
            || draft.is_some_and(|d| d.open)
        {
            return None;
        }
        let (item, target) = (text(item, "id").to_owned(), v.clone());
        Some(
            ghost()
                .h(px(26.))
                .text_size(px(12.))
                .child(if draft.is_some() {
                    label("Continue editing", GOLD, 12.)
                } else {
                    div().child("Edit")
                })
                .id(SharedString::from(format!("edit-{id}")))
                .on_click(cx.listener(move |b, _, _, cx| b.open_comment_edit(&item, &target, cx))),
        )
    }

    pub(super) fn comment_editor(&self, _item: &str, v: &V, cx: &mut Context<Self>) -> Option<Div> {
        let id = text(v, "id");
        let d = self.edits.flow.drafts.get(id).filter(|d| d.open)?;
        let body = d.field.read(cx).text();
        let ready = !d.saving && !body.trim().is_empty() && body != d.original;
        let name = |action: &str| SharedString::from(format!("{action}-{id}"));
        let mut view = col()
            .gap(px(CONTROL_GAP))
            .child(div().text_size(px(13.)).child(d.field.clone()))
            .when_some(d.error, |el, e| el.child(error_notice(e)));
        if let Some(remote) = &d.remote {
            let (keep, take) = (id.to_owned(), id.to_owned());
            return Some(
                view.child(error_notice(
                    "This comment was changed on GitHub while you were editing. Your draft is kept.",
                ))
                .child(
                    div()
                        .id(name("remote"))
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(rgb(LINE))
                        .rounded(px(BUTTON_RADIUS))
                        .p(px(10.))
                        .child(label("Current version on GitHub", MUTED, 12.))
                        .child(markdown::body(remote)),
                )
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(CONTROL_GAP))
                        .child(
                            button("Replace with my draft")
                                .id(name("keep-draft"))
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    if let Some(d) = b.edits.flow.drafts.get_mut(&keep)
                                        && let Some(remote) = d.remote.take()
                                    {
                                        d.original = remote;
                                    }
                                    b.save_comment_edit(&keep, cx);
                                    cx.notify()
                                })),
                        )
                        .child(
                            ghost()
                                .child("Discard draft and edit GitHub's version")
                                .id(name("take-remote"))
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    if let Some(d) = b.edits.flow.drafts.get_mut(&take)
                                        && let Some(remote) = d.remote.take()
                                    {
                                        d.field.update(cx, |f, cx| f.set_text(&remote, cx));
                                        d.original = remote;
                                    }
                                    cx.notify()
                                })),
                        ),
                ),
            );
        }
        let (cancel, send) = (id.to_owned(), id.to_owned());
        let saving = d.saving;
        view = view.child(
            row()
                .justify_end()
                .gap(px(CONTROL_GAP))
                .child(
                    ghost()
                        .child("Cancel")
                        .id(name("cancel-edit"))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            if !saving {
                                b.edits.flow.drafts.remove(&cancel);
                                cx.notify()
                            }
                        })),
                )
                .child(
                    submit(
                        if saving { "Saving …" } else { "Save" },
                        self.accent,
                        !ready,
                    )
                    .id(name("save-edit"))
                    .when(ready, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| b.save_comment_edit(&send, cx)))
                    }),
                ),
        );
        Some(view)
    }
}

#[test]
fn reactions_toggle_once_and_roll_back_to_the_original_state() {
    let mut v = json!({"reactionGroups":[{"content":"HEART","viewerHasReacted":false,"reactors":{"totalCount":2}}]});
    let before = v.clone();
    set_reaction(&mut v, "HEART", true);
    // A refresh that already contains the reaction must not be counted again.
    set_reaction(&mut v, "HEART", true);
    assert_eq!(v["reactionGroups"][0]["reactors"]["totalCount"], 3);
    set_reaction(&mut v, "HEART", false);
    assert_eq!(v, before);
    let mut empty = json!({"reactionGroups":null});
    set_reaction(&mut empty, "EYES", true);
    assert_eq!(empty["reactionGroups"][0]["reactors"]["totalCount"], 1);
    let body = reaction_request("C", "EYES", false);
    assert!(text(&body, "query").contains("removeReaction("));
    assert_eq!(body["variables"], json!({"id":"C","content":"EYES"}));
}

#[test]
fn subjects_cover_the_item_comments_and_thread_replies() {
    let mut d = Detail {
        extra: Some(json!({"body":"item"})),
        comments: Some(Ok(vec![
            json!({"id":"a"}),
            json!({"id":"r","threads":[{"comments":{"nodes":[{"id":"x"},{"id":"y","body":"reply"}]}}]}),
        ])),
        ..Default::default()
    };
    assert_eq!(subject(&mut d, "I", "I").unwrap()["body"], "item");
    assert_eq!(subject(&mut d, "I", "y").unwrap()["body"], "reply");
    assert!(subject(&mut d, "I", "r").is_some());
    assert!(subject(&mut d, "I", "z").is_none());
}

#[test]
fn edits_never_overwrite_a_version_changed_elsewhere() {
    let calls = std::cell::RefCell::new(vec![]);
    let run = |remote: &str, can: bool, kind: &str| {
        calls.borrow_mut().clear();
        save(
            &|body: V| {
                let query = text(&body, "query").to_owned();
                calls.borrow_mut().push(body.clone());
                Ok(if query.starts_with("query") {
                    json!({"data":{"node":{"body":remote,"viewerCanUpdate":can}}})
                } else {
                    json!({"data":{"updatePullRequestReview":{"pullRequestReview":{"id":"C","body":body["variables"]["body"]}}}})
                })
            },
            "C",
            kind,
            "one\ntwo",
            "mine",
        )
    };
    let review = "PullRequestReview";
    assert_eq!(
        run("one\r\ntwo", true, review),
        Ok(Saved::Done("mine".into()))
    );
    assert!(text(&calls.borrow()[1], "query").contains("pullRequestReviewId:$id"));
    assert_eq!(
        run("theirs", true, review),
        Ok(Saved::Changed("theirs".into()))
    );
    assert_eq!(calls.borrow().len(), 1);
    assert!(run("one\ntwo", false, review).is_err());
    assert_eq!(calls.borrow().len(), 1);
    // An unconfirmed reply is a failure, so the draft stays.
    assert!(run("one\ntwo", true, "IssueComment").is_err());
    assert!(run("one\ntwo", true, "Discussion").is_err());
}

#[test]
fn queries_expand_all_placeholders() {
    let query = expand(&format!(
        "{PIPELINE}\n{CONVERSATION}\n{}",
        threads::FRAGMENTS
    ));
    assert!(!query.contains("SOCIAL") && !query.contains("META"));
    assert_eq!(query.matches('{').count(), query.matches('}').count());
}
