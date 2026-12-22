use super::*;
impl Board {
    pub(super) fn home_context(&self, item: &V, detail: &Detail) -> Div {
        let author = text(&item["author"], "login");
        let updated = notifications::ago(text(item, "updatedAt"));
        let mut identity = row().min_w_0().gap(px(7.));
        if !author.is_empty() {
            let url = format!("https://github.com/{author}");
            identity = identity.child(
                row()
                    .id("author")
                    .min_w_0()
                    .gap(px(7.))
                    .cursor_pointer()
                    .child(self.avatar(&item["author"]))
                    .child(
                        label(author.to_owned(), FG, 13.)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    )
                    .hover(|style| style.underline())
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        if !updated.is_empty() {
            identity = identity.child(label(format!("Updated {updated}"), MUTED, 12.).truncate());
        }
        let mut context = col().min_w_0().gap(px(5.)).child(identity);
        if pr(item) {
            let extra = detail.extra.as_ref().unwrap_or(item);
            let mut branch = row().min_w_0().gap(px(6.));
            if let (Some(head), Some(base)) =
                (extra["headRefName"].as_str(), extra["baseRefName"].as_str())
            {
                let reference = |name: &str| {
                    label(name.to_owned(), MUTED, 12.)
                        .font_family("Geist Mono")
                        .min_w_0()
                        .truncate()
                };
                branch = branch
                    .child(icon("branch", DIM).size(px(14.)))
                    .child(reference(head))
                    .child(icon("arrow-right", DIM).size(px(12.)))
                    .child(reference(base));
            }
            if let (Some(add), Some(del)) =
                (extra["additions"].as_u64(), extra["deletions"].as_u64())
            {
                branch = branch
                    .child(label(format!("+{add}"), GREEN, 12.).flex_none())
                    .child(label(format!("−{del}"), RED, 12.).flex_none());
            }
            context = context.child(branch);
        }
        context
    }

    pub(super) fn home_description(
        &self,
        id: &str,
        detail: &Detail,
        content: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        // Measure the rendered Markdown so wrapping, images and code blocks count.
        const LIMIT: f32 = 214.;
        let overflow = detail.long_description.clone();
        let long = overflow.get();
        let full = detail.full_description;
        let key = id.to_owned();
        let preview = col()
            .relative()
            .flex_none()
            .when(!full, |el| el.max_h(px(LIMIT)).overflow_hidden())
            .on_children_prepainted(move |children, window, _| {
                let too_tall = children.first().is_some_and(|b| b.size.height > px(LIMIT));
                if overflow.replace(too_tall) != too_tall {
                    window.refresh();
                }
            })
            .child(content.flex_none())
            .when(long && !full, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(42.))
                        .bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(tinted(BG, 0), 0.),
                            gpui::linear_color_stop(rgb(SURFACE), 1.),
                        )),
                )
            });
        col()
            .flex_none()
            .gap(px(4.))
            .child(preview)
            .when(long, |el| {
                el.child(
                    ghost()
                        .id("toggle-description")
                        .self_center()
                        .child(if full {
                            "Show less"
                        } else {
                            "Show full description"
                        })
                        .child(motion::dropdown(full))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            if let Some(detail) = b.details.get_mut(&key) {
                                detail.full_description = !full;
                            }
                            cx.notify()
                        })),
                )
            })
    }

    pub(crate) fn item_detail(
        &self,
        item: &V,
        review: bool,
        sub: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = text(item, "id");
        let Some(d) = self.details.get(id) else {
            return waiting();
        };
        let started = if self.tabs.current().and_then(|p| p.section).unwrap_or(d.tab) == 2 {
            d.files_started
        } else {
            d.requested
        };
        let waiting = || {
            if started.is_some_and(|t| t.elapsed() < sync::LOADING_DELAY) {
                div().h(px(59.))
            } else {
                waiting()
            }
        };
        let description = text(d.extra.as_ref().unwrap_or(item), "body");
        let page = self.tabs.current();
        let active = visible_tab(
            page.map_or(d.tab, |p| p.section.unwrap_or_else(|| initial_tab(item))),
            has_runs(item),
            if d.loading && d.extra.is_none() {
                "…"
            } else {
                description
            },
        );
        let home = page.is_none();
        let mut head = row().flex_wrap().gap(px(3.)).min_h(px(32.));
        if !home && !item["author"].is_null() {
            let url = format!("https://github.com/{}", text(&item["author"], "login"));
            head = head.child(
                self.avatar(&item["author"])
                    .ml(px(5.))
                    .mr(px(4.))
                    .id("author")
                    .cursor_pointer()
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        for (idx, title) in ["Description", "History", "Changes", "Pipeline"]
            .into_iter()
            .enumerate()
        {
            if (idx == 0 && description.trim().is_empty() && !(d.loading && d.extra.is_none()))
                || (idx >= 2 && !pr(item))
                || (idx == 3 && !has_runs(item))
            {
                continue;
            }
            let count = match idx {
                1 => d
                    .comments
                    .as_ref()
                    .and_then(|v| v.as_ref().ok())
                    .map(Vec::len),
                2 => item["changedFiles"].as_u64().map(|n| n as usize),
                _ => None,
            };
            let key = id.to_owned();
            let selected = active == idx;
            let mut tab = page_filter(title, selected, self.accent)
                .id(("detail-tab", idx))
                .flex_none();
            if idx == 1 && count.is_none() {
                tab = tab.child(div().w(px(18.)).flex_none());
            }
            if let Some(n) = count {
                tab = tab.child(count_badge(
                    n,
                    if selected { self.accent.light } else { MUTED },
                    if selected { BG } else { ACTIVE },
                ));
            }
            if idx == 1 && d.unresolved() > 0 {
                tab = tab.child(label(format!("{} unresolved", d.unresolved()), GOLD, 11.));
            }
            if idx == 3 {
                tab = tab.child(self.pipeline_dot(item, None, cx))
            }
            head = head.child(
                tab.on_click(cx.listener(move |b, _, _, cx| b.select_detail(&key, idx, cx))),
            );
        }
        let v = item.clone();
        let mut actions = row().flex_wrap().gap(px(ICON_GAP)).ml_auto();
        let mut context = row().gap(px(10.)).flex_wrap().when(home, |el| {
            el.child(
                self.home_context(item, d)
                    .max_w(gpui::relative(if self.compact { 1. } else { 0.48 })),
            )
        });

        if pr(item) {
            let failed = initial_tab(item) == 3;
            let feedback = changes_requested(item);
            let requested = review_requested(item, review, &self.data);
            if failed && (!home || active != 3) {
                let key = id.to_owned();
                actions = actions.child(
                    ghost()
                        .id("inspect-failure")
                        .child(label("Checks failed", RED, 13.))
                        .on_click(cx.listener(move |b, _, _, cx| b.select_detail(&key, 3, cx))),
                );
            } else if feedback {
                let key = id.to_owned();
                actions = actions.child(
                    button_base()
                        .id("inspect-feedback")
                        .child(label("Changes requested", GOLD, 13.))
                        .on_click(cx.listener(move |b, _, _, cx| b.select_detail(&key, 1, cx))),
                );
            } else if item_action::green(item) {
                actions = actions.child(label("Ready to merge", GREEN, 13.));
            }
            for &task in chat::PrTask::available(feedback, item_action::conflicting(item)) {
                let url = text(item, "url").to_owned();
                actions = actions.child(
                    button(task.label())
                        .id(("run-pr-task", task as usize))
                        .on_click(cx.listener(move |b, _, _, cx| b.run_pr_task(&url, task, cx))),
                );
            }
            if requested {
                let url = text(item, "url").to_owned();
                actions = actions.child(
                    button("Agent Review")
                        .id("agent-review")
                        .on_click(cx.listener(move |b, _, _, cx| b.open_agent_review(&url, cx))),
                );
            }
        } else {
            let url = text(item, "url").to_owned();
            let issue_title = text(item, "title").to_owned();
            if !self.data.has_pull(item) {
                actions = actions.child(
                    submit("Build", self.accent, false)
                        .id("build-issue")
                        .on_click(
                            cx.listener(move |b, _, _, cx| b.build_issue(&url, &issue_title, cx)),
                        ),
                );
            }
            actions = actions.child(button("Create pull request").id("create-pr").on_click(
                cx.listener(move |b, _, _, cx| {
                    b.options_open = false;
                    b.start_pr(&v, cx)
                }),
            ));
        }
        if (item["state"].is_null() || item["state"] == "OPEN") && !self.pending_pulls.hidden(id) {
            if pr(item) {
                actions = self.item_buttons(actions, item, cx);
            }
            actions = actions.child(self.more_menu(item, review, cx));
            if home {
                context = context.child(actions);
            } else {
                head = head.child(actions);
            }
        }
        let show_summary =
            pr(item) && (active == 0 || (active == 1 && description.trim().is_empty()));
        if home {
            head = head.child(div().flex_1());
            if show_summary {
                head = head.child(self.summary_panel(item, false, cx));
            }
            if active != 1 && d.outgoing.is_none() {
                let subject = id.to_owned();
                head = head.child(
                    ghost()
                        .id("quick-comment")
                        .child(icon("discussion", MUTED))
                        .child("Comment")
                        .on_click(
                            cx.listener(move |b, _, _, cx| b.start_comment(&subject, "", cx)),
                        ),
                );
            }
            head = head.pt(px(9.)).border_t_1().border_color(rgb(LINE));
        }
        let retry = |e: &'static str, cx: &mut Context<Self>| {
            if d.loading && active != 2 || d.loading_files && active == 2 {
                return waiting();
            }
            let item = item.clone();
            retry_row("retry-details", e, cx, move |b, cx| {
                let key = text(&item, "id");
                if active == 2 {
                    b.load_changed_files(key, cx);
                } else {
                    if let Some(d) = b.details.get_mut(key) {
                        d.requested = None;
                    }
                    b.refresh_detail(&item, cx);
                }
            })
        };
        let content = match active {
            1 => match &d.comments {
                None => waiting(),
                Some(Err(e)) => retry(e, cx),
                Some(Ok(rows)) => self.conversation_view(item, rows, cx),
            },
            2 => match &d.files {
                None => waiting(),
                Some(Err(e)) => retry(e, cx),
                Some(Ok(files)) => self.changed_files(id, d, files, cx),
            },
            0 | 3 if d.extra.is_none() => match &d.comments {
                Some(Err(e)) => retry(e, cx),
                _ => waiting(),
            },
            3 => self.pipeline(item, d, cx),
            _ => {
                let body = self.markdown_box(id, description, Some(item), 0, cx);
                let body = if home {
                    self.home_description(id, d, body, cx)
                } else {
                    body
                };
                col().gap(px(CONTROL_GAP)).child(body).children(
                    d.extra
                        .as_ref()
                        .and_then(|extra| self.reactions(id, extra, cx)),
                )
            }
        };
        col()
            .flex_none()
            .when(home, |el| {
                el.pl(px(if sub { 62. } else { 40. }))
                    .pr(px(16.))
                    .child(context)
            })
            .pt(px(if home { 12. } else { 4. }))
            .pb(px(16.))
            .gap(px(GROUP_GAP))
            .child(head)
            .child(self.metadata(item, d, cx))
            .when_some(d.step_error, |el, e| el.child(error_notice(e)))
            .when(active == 1 && description.trim().is_empty(), |el| {
                el.children(
                    d.extra
                        .as_ref()
                        .and_then(|extra| self.reactions(id, extra, cx)),
                )
            })
            .when_some(d.refresh_error.filter(|_| active != 2), |el, e| {
                el.child(retry(e, cx))
            })
            .when(!home && !pr(item), |el| {
                el.children(self.related_work(text(item, "url"), cx))
            })
            .when(!home && show_summary, |el| {
                el.child(self.summary_panel(item, false, cx))
            })
            .child(
                div()
                    .id(("detail-content", active))
                    .child(motion::reveal(content)),
            )
            .when(home && !pr(item), |el| {
                el.children(self.related_work(text(item, "url"), cx))
            })
    }
}
