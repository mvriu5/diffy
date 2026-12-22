use super::*;
impl Board {
    pub(super) fn conversation_view(&self, item: &V, rows: &[V], cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .relative()
            .gap(px(GROUP_GAP))
            .when(rows.len() > 1, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(14.))
                        .top(px(14.))
                        .bottom(px(14.))
                        .w(px(1.))
                        .bg(rgb(CONTROL_LINE)),
                )
            });
        if let Some(draft) = self
            .details
            .get(text(item, "id"))
            .and_then(|d| d.outgoing.as_ref())
        {
            let subject = draft.subject.clone();
            list = list.child(
                row()
                    .gap(px(10.))
                    .items_start()
                    .child(self.avatar(&self.data.viewer).size(px(28.)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .child(label(text(&self.data.viewer, "login").to_owned(), FG, 13.))
                            .child(self.markdown_box(
                                &draft.subject,
                                &draft.message(),
                                Some(item),
                                usize::MAX,
                                cx,
                            ))
                            .when_some(draft.error, |el, err| {
                                el.child(retry_row("retry-comment", err, cx, move |b, cx| {
                                    b.start_comment(&subject, "", cx)
                                }))
                            })
                            .when(draft.posting, |el| el.child(label("Sending…", MUTED, 12.))),
                    ),
            );
        } else if rows.is_empty() {
            list = list.child(label("No activity yet.", MUTED, 13.))
        }
        let d = &self.details[text(item, "id")];
        let only_open = d.only_open && d.unresolved() > 0;
        let mut commits: Vec<(usize, &V)> = vec![];
        for (i, c) in rows.iter().enumerate() {
            if only_open
                && !nodes(&c["threads"])
                    .iter()
                    .any(|t| t["isResolved"] == false)
            {
                continue;
            }
            if c["commit"].is_object() {
                commits.push((i, c));
                if rows.get(i + 1).is_some_and(|n| n["commit"].is_object()) {
                    continue;
                }
                list = list.child(self.commit_list(&std::mem::take(&mut commits)));
                continue;
            }
            let user = &c["author"];
            let login = text(user, "login");
            let verb = match text(c, "state") {
                "APPROVED" => "approved",
                "CHANGES_REQUESTED" => "requested changes",
                _ => "commented",
            };
            let date = OffsetDateTime::parse(text(c, "createdAt"), &Rfc3339)
                .map(|d| {
                    format!(
                        "{} {}, {}",
                        [
                            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct",
                            "Nov", "Dec"
                        ][d.month() as usize - 1],
                        d.day(),
                        d.year()
                    )
                })
                .unwrap_or_default();
            let url = text(c, "url").to_owned();
            let quote = text(c, "body").to_owned();
            let subject = text(item, "id").to_owned();
            let mut comment = col()
                .gap(px(ICON_GAP))
                .when(
                    matches!(text(c, "state"), "APPROVED" | "CHANGES_REQUESTED"),
                    |el| {
                        el.border_1()
                            .border_color(rgb(if c["state"] == "APPROVED" { GREEN } else { RED }))
                            .rounded(px(CARD_RADIUS))
                            .p(px(10.))
                    },
                )
                .child(
                    row()
                        .gap(px(ICON_GAP))
                        .h(px(30.))
                        .child(label(login.to_owned(), FG, 13.).font_weight(FontWeight::SEMIBOLD))
                        .child(label(verb, MUTED, 13.))
                        .child(
                            label(date, DIM, 12.)
                                .id(("date", i))
                                .cursor_pointer()
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                        .child(div().flex_1())
                        .children(self.edit_button(item, c, cx))
                        .child(
                            ghost()
                                .id(("reply", i))
                                .h(px(26.))
                                .text_size(px(12.))
                                .child("Reply")
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.start_comment(&subject, &quote, cx)
                                })),
                        ),
                );
            if let Some(editor) = self.comment_editor(text(item, "id"), c, cx) {
                comment = comment.child(editor)
            } else if !text(c, "body").is_empty() {
                comment = comment.child(self.markdown_box(
                    text(c, "id"),
                    text(c, "body"),
                    Some(item),
                    i,
                    cx,
                ))
            }
            if !text(c, "body").is_empty() {
                comment = comment.children(self.reactions(text(item, "id"), c, cx));
            }
            let mut selected = vec![];
            for thread in nodes(&c["threads"]) {
                if !only_open || thread["isResolved"] == false {
                    comment = comment.child(self.thread_card(item, thread, cx));
                }
                if thread["isResolved"] == false
                    && thread["isOutdated"] != true
                    && let Some(id) = thread["id"].as_str()
                {
                    selected.push(id.to_owned());
                }
            }
            if !selected.is_empty() && (item["state"].is_null() || item["state"] == "OPEN") {
                let url = text(item, "url").to_owned();
                comment = comment.child(
                    row().justify_end().child(
                        button("Implement with Agent")
                            .id(("implement-review", i))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.implement_review(&url, selected.clone(), cx)
                            })),
                    ),
                );
            }
            list = list.child(
                row()
                    .items_start()
                    .gap(px(10.))
                    .child(self.avatar(user).size(px(28.)).mt(px(1.)))
                    .child(comment.flex_1().min_w_0()),
            );
        }
        let subject = text(item, "id").to_owned();
        col()
            .gap(px(GROUP_GAP))
            .when(d.unresolved() > 0, |el| {
                let key = subject.clone();
                el.child(
                    row()
                        .gap(px(10.))
                        .child(label(
                            format!("Unresolved threads: {}", d.unresolved()),
                            GOLD,
                            13.,
                        ))
                        .child(
                            button(if only_open {
                                "Show full history"
                            } else {
                                "Show unresolved only"
                            })
                            .id("filter-threads")
                            .on_click(cx.listener(
                                move |b, _, _, cx| {
                                    if let Some(d) = b.details.get_mut(&key) {
                                        d.only_open = !only_open;
                                    }
                                    cx.notify()
                                },
                            )),
                        ),
                )
            })
            .child(list)
            .child(
                row().child(
                    button("Write a comment").id("compose-comment").on_click(
                        cx.listener(move |b, _, _, cx| b.start_comment(&subject, "", cx)),
                    ),
                ),
            )
    }

    /// Commits pushed between two comments, as compact lines like on GitHub.
    pub(super) fn commit_list(&self, commits: &[(usize, &V)]) -> Div {
        let mut list = col();
        for (i, c) in commits {
            let commit = &c["commit"];
            let user = &commit["author"]["user"];
            let url = text(c, "url").to_owned();
            list = list.child(
                row()
                    .h(px(28.))
                    .gap(px(ICON_GAP))
                    .child(
                        row()
                            .w(px(28.))
                            .flex_none()
                            .justify_center()
                            .child(div().bg(rgb(BG)).child(icon("commit", DIM))),
                    )
                    .when(user.is_object(), |el| {
                        el.child(self.avatar(user).size(px(18.)))
                    })
                    .child(
                        label(text(commit, "messageHeadline").to_owned(), MUTED, 13.)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        label(text(commit, "abbreviatedOid").to_owned(), DIM, 12.)
                            .font_family("Geist Mono")
                            .id(("commit", *i))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(FG)))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    ),
            )
        }
        list
    }
}
