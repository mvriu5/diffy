use super::*;

pub(super) const FRAGMENTS: &str = r#"
fragment Message on PullRequestReviewComment {
 __typename id url body createdAt diffHunk pullRequestReview{id} author{login avatarUrl(size:40)} SOCIAL
}
fragment Thread on PullRequestReviewThread {
 id path line startLine originalLine originalStartLine isResolved isOutdated viewerCanReply viewerCanResolve viewerCanUnresolve
 comments(first:20){pageInfo{hasNextPage endCursor} nodes{...Message}}
}"#;

fn pages(api: &api::Backend, id: &V, mut page: V, field: &str, query: &str) -> Result<Vec<V>> {
    let mut all = vec![];
    let mut cursor = V::Null;
    let err = "Could not load review conversations.";
    loop {
        all.append(page["nodes"].as_array_mut().ok_or(err)?);
        if !page["pageInfo"]["hasNextPage"].as_bool().ok_or(err)? {
            return Ok(all);
        }
        let next = page["pageInfo"]["endCursor"].take();
        if !next.is_string() || next == cursor {
            return Err(err);
        }
        cursor = next;
        page = api.json(
            "/graphql",
            Some(json!({"query":query,"variables":{"id":id,"cursor":cursor}})),
        )?["data"]["node"][field]
            .take();
    }
}

pub(super) fn load(api: &api::Backend, item: &V, first: V) -> Result<Vec<V>> {
    let query = r#"query($id:ID!,$cursor:String!){node(id:$id){... on PullRequest{
        reviewThreads(first:50,after:$cursor){pageInfo{hasNextPage endCursor} nodes{...Thread}}
    }}}"#;
    let mut threads = pages(
        api,
        &item["id"],
        first,
        "reviewThreads",
        &social::expand(&format!("{query}\n{FRAGMENTS}")),
    )?;
    let more = r#"query($id:ID!,$cursor:String!){node(id:$id){... on PullRequestReviewThread{
        comments(first:100,after:$cursor){pageInfo{hasNextPage endCursor} nodes{__typename id url body createdAt author{login avatarUrl(size:40)} SOCIAL}}
    }}}"#;
    let more = &social::expand(more);
    for t in &mut threads {
        let first = t["comments"].take();
        let comments = pages(api, &t["id"], first, "comments", more)?;
        t["comments"]["nodes"] = V::Array(comments);
    }
    Ok(threads)
}

pub(super) fn attach(rows: &mut Vec<V>, threads: Vec<V>) {
    for t in threads {
        let Some(root) = nodes(&t["comments"]["nodes"]).first() else {
            continue;
        };
        let id = root["pullRequestReview"]["id"]
            .as_str()
            .unwrap_or(text(&t, "id"));
        let i = rows.iter().position(|r| r["id"] == id).unwrap_or_else(|| {
            // A thread can outlive its review's place in the timeline window.
            rows.push(json!({
                "id":id, "createdAt":root["createdAt"], "url":root["url"],
                "author":root["author"], "state":"COMMENTED"
            }));
            rows.len() - 1
        });
        let slot = &mut rows[i]["threads"];
        if !slot.is_array() {
            *slot = V::Array(vec![]);
        }
        slot.as_array_mut().unwrap().push(t);
    }
    rows.retain(|r| {
        r["state"] != "COMMENTED" || !text(r, "body").trim().is_empty() || r["threads"].is_array()
    });
}

pub(super) fn find<'a>(rows: &'a mut [V], id: &str) -> Option<&'a mut V> {
    rows.iter_mut()
        .filter_map(|r| r.get_mut("threads")?.as_array_mut())
        .flatten()
        .find(|t| t["id"] == id)
}

impl Detail {
    pub(crate) fn unresolved(&self) -> usize {
        self.comments
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .into_iter()
            .flatten()
            .flat_map(|r| nodes(&r["threads"]))
            .filter(|t| t["isResolved"] == false)
            .count()
    }
}

fn location(t: &V) -> String {
    let (a, b) = if t["line"].is_number() {
        ("startLine", "line")
    } else {
        ("originalStartLine", "originalLine")
    };
    match (t[a].as_u64(), t[b].as_u64()) {
        (Some(a), Some(b)) if a != b => format!("Lines {a}–{b}"),
        (_, Some(n)) => format!("Line {n}"),
        _ => "File".into(),
    }
}

impl Board {
    fn resolve_thread(&mut self, key: &str, id: &str, resolve: bool, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let Some(d) = self.details.get_mut(key) else {
            return;
        };
        if !d.resolving.insert(id.to_owned()) {
            return;
        }
        d.thread_errors.remove(id);
        cx.notify();
        let op = if resolve {
            "resolveReviewThread"
        } else {
            "unresolveReviewThread"
        };
        let query = format!(
            "mutation($id:ID!){{{op}(input:{{threadId:$id}}){{thread{{id isResolved viewerCanResolve viewerCanUnresolve}}}}}}"
        );
        let body = json!({"query":query,"variables":{"id":id}});
        let client = api.clone();
        let task = cx.background_spawn(async move {
            let mut response = client.json("/graphql", Some(body))?;
            let thread = response["data"][op]["thread"].take();
            if thread["isResolved"] != resolve {
                return Err("GitHub did not confirm the change. Check your permissions.");
            }
            Ok(thread)
        });
        let (key, id) = (key.to_owned(), id.to_owned());
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let Some(d) = b.details.get_mut(&key) else {
                    return;
                };
                d.resolving.remove(&id);
                match result {
                    Ok(update) => {
                        if let Some(Ok(rows)) = &mut d.comments
                            && let Some(t) = find(rows, &id)
                        {
                            for k in ["isResolved", "viewerCanResolve", "viewerCanUnresolve"] {
                                t[k] = update[k].clone();
                            }
                        }
                        if d.unresolved() == 0 {
                            d.only_open = false;
                        }
                        d.generation += 1;
                        d.loading = false;
                        d.requested = None;
                        b.refresh(cx);
                    }
                    Err(e) => {
                        d.thread_errors.insert(id, e);
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn thread_card(&self, item: &V, t: &V, cx: &mut Context<Self>) -> Div {
        let key = text(item, "id").to_owned();
        let d = &self.details[&key];
        let id = text(t, "id").to_owned();
        let resolved = t["isResolved"] == true;
        let busy = d.resolving.contains(&id);
        let messages = nodes(&t["comments"]["nodes"]);
        let root = &messages[0];
        let url = text(root, "url").to_owned();
        let mut view = card().p(px(12.)).gap(px(8.)).min_w_0().child(
            row()
                .gap(px(8.))
                .child(
                    label(text(t, "path").to_owned(), FG, 12.)
                        .font_family("Geist Mono")
                        .truncate()
                        .min_w_0()
                        .id(gpui::SharedString::from(format!("path-{id}")))
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
                .child(label(location(t), MUTED, 12.).flex_none())
                .child(div().flex_1())
                .when(t["isOutdated"] == true, |el| {
                    el.child(label("Outdated", MUTED, 11.))
                })
                .child(if resolved {
                    label("Resolved", GREEN, 12.)
                } else {
                    label("Unresolved", GOLD, 12.)
                }),
        );
        if location(t) != "File"
            && let Some(line) = text(root, "diffHunk").lines().last()
        {
            let color = match line.as_bytes().first() {
                Some(b'+') => GREEN,
                Some(b'-') => RED,
                _ => FG,
            };
            view = view.child(
                div()
                    .id(gpui::SharedString::from(format!("code-{id}")))
                    .overflow_x_scroll()
                    .bg(rgb(BG))
                    .px(px(8.))
                    .py(px(4.))
                    .child(label(line.to_owned(), color, 12.).font_family("Geist Mono")),
            );
        }
        for m in messages {
            view = view
                .child(
                    row()
                        .h(px(BUTTON_HEIGHT))
                        .gap(px(6.))
                        .child(self.avatar(&m["author"]).size(px(20.)))
                        .child(
                            label(text(&m["author"], "login").to_owned(), FG, 13.)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(label(notifications::ago(text(m, "createdAt")), DIM, 12.))
                        .child(div().flex_1())
                        .children(self.edit_button(item, m, cx)),
                )
                .child(match self.comment_editor(&key, m, cx) {
                    Some(editor) => editor,
                    None => div().child(markdown::selectable(
                        self,
                        text(m, "id"),
                        text(m, "body"),
                        Some(item),
                        cx,
                    )),
                })
                .children(self.reactions(&key, m, cx));
        }
        if let Some(err) = d.thread_errors.get(&id) {
            view = view.child(error_notice(*err));
        }
        let mut actions = row().gap(px(8.));
        if t["viewerCanReply"] == true {
            let (id, key) = (id.clone(), key.clone());
            let quote = text(messages.last().unwrap(), "body").to_owned();
            actions = actions.child(
                button("Reply")
                    .id(gpui::SharedString::from(format!("reply-{id}")))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.compose_comment(&key, &quote, Some(id.clone()), cx)
                    })),
            );
        }
        if t[if resolved {
            "viewerCanUnresolve"
        } else {
            "viewerCanResolve"
        }] == true
        {
            actions = actions.child(div().flex_1()).child(
                button(if busy {
                    "Saving..."
                } else if resolved {
                    "Unresolve"
                } else {
                    "Resolve"
                })
                .id(gpui::SharedString::from(format!("resolve-{id}")))
                .when(!busy, |el| {
                    el.on_click(
                        cx.listener(move |b, _, _, cx| b.resolve_thread(&key, &id, !resolved, cx)),
                    )
                }),
            );
        }
        view.child(actions)
    }
}

#[test]
fn approved_review_keeps_separate_threads_and_nested_replies() {
    let mut rows = vec![
        json!({"id":"review","state":"APPROVED"}),
        json!({"id":"reply-review","state":"COMMENTED"}),
    ];
    let thread = |id: &str, review: &str, resolved: bool| {
        json!({
            "id":id,"path":"lib.rs","isResolved":resolved,
            "comments":{"nodes":[{"id":"root","pullRequestReview":{"id":review},"createdAt":"2026-01-01T12:00:00Z"}]}
        })
    };
    attach(
        &mut rows,
        vec![
            thread("a", "review", false),
            thread("b", "review", true),
            thread("c", "older", false),
        ],
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(nodes(&rows[0]["threads"]).len(), 2);
    assert_eq!(rows[1]["createdAt"], "2026-01-01T12:00:00Z");
    let draft = Comment {
        thread: Some("a".into()),
        quote: "original".into(),
        body: "reply".into(),
        ..Default::default()
    };
    assert_eq!(draft.message(), "reply");
    let mut d = Detail {
        comments: Some(Ok(rows)),
        outgoing: Some(draft),
        ..Default::default()
    };
    assert_eq!(d.unresolved(), 2);
    d.finish_comment(Ok(json!({"id":"reply"})));
    let rows = d.comments.unwrap().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["threads"][0]["comments"]["nodes"][1]["id"], "reply");
    assert_eq!(
        location(&json!({"originalStartLine":30,"originalLine":46})),
        "Lines 30–46"
    );
}
