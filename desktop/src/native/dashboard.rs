use super::*;

#[derive(Default)]
pub(super) struct Cache(std::cell::RefCell<Option<Snapshot>>);
struct Snapshot {
    source: Arc<Overview>,
    preferences: preferences::Preferences,
    edits: (usize, usize),
    sorted: Arc<Overview>,
}
impl Cache {
    fn sorted(&self, board: &Board) -> Arc<Overview> {
        let edits = (board.edits.seq, board.edits.blockers.len());
        let mut cache = self.0.borrow_mut();
        if let Some(s) = cache.as_ref()
            && Arc::ptr_eq(&s.source, &board.data)
            && s.edits == edits
            && s.preferences == board.preferences
        {
            return s.sorted.clone();
        }
        let sorted = Arc::new(board.dashboard_data());
        *cache = Some(Snapshot {
            source: board.data.clone(),
            preferences: board.preferences.clone(),
            edits,
            sorted: sorted.clone(),
        });
        sorted
    }
}

impl Board {
    // A missing entry uses the row itself. None hides the PR chip when its issue is visible.
    pub(super) fn status_sources(&self) -> HashMap<&str, Option<&Arc<V>>> {
        let items: Vec<_> = self
            .data
            .assigned
            .iter()
            .filter(|i| {
                self.preferences
                    .assigned_visible(i, text(&self.data.viewer, "login"))
            })
            .chain(
                self.data
                    .reviews
                    .iter()
                    .filter(|i| self.preferences.review_visible(i)),
            )
            .filter(|i| !self.preferences.group_bots() || !dependency(i))
            .collect();
        let (children, _) = links(&items);
        let mut sources = HashMap::new();
        for issue in items.into_iter().filter(|item| !pr(item)) {
            let id = text(issue, "id");
            let Some(pulls) = children.get(id) else {
                continue;
            };
            let source = std::iter::once(issue)
                .chain(pulls.iter().copied())
                .find(|item| self.status_of(item)["name"].is_string())
                .unwrap_or(issue);
            sources.insert(id, Some(source));
            for pull in pulls {
                sources
                    .entry(text(pull, "id"))
                    .or_insert(if matches!(self.filter, 2 | 3) {
                        Some(source)
                    } else {
                        None
                    });
            }
        }
        sources
    }
    fn item(
        &self,
        item: &Arc<V>,
        review: bool,
        parent_issue: Option<&V>,
        parent: bool,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = text(item, "id").to_owned();
        let sub = parent_issue.is_some();
        let row_id = match parent_issue {
            Some(issue) => format!(
                "{review}-child:{}-{id}",
                text(issue, "id").replace('-', "%2D")
            ),
            None => format!("{review}-false-{id}"),
        };
        let open = self.open_row.as_ref() == Some(&row_id);
        let unfolded = open || self.folding.contains_key(&row_id);
        let chosen = self.cursor.as_ref() == Some(&row_id);
        self.rows
            .borrow_mut()
            .0
            .push((row_id.clone(), item.clone()));
        let bounds = self.row_bounds.clone();
        let measured = row_id.clone();
        // Preserve the exact layout and keyboard order while omitting expensive
        // controls outside the viewport. Expanded/animating rows keep their real height.
        let scroll = self.scroll[0].clone();
        let virtualize =
            !unfolded && !chosen && self.data.assigned.len() + self.data.reviews.len() > 80;
        let in_range = |bounds: Bounds<gpui::Pixels>, view: Bounds<gpui::Pixels>| {
            bounds.bottom() >= view.top() - px(400.) && bounds.top() <= view.bottom() + px(400.)
        };
        let visible = !virtualize
            || bounds.borrow().get(&row_id).map_or_else(
                || self.rows.borrow().0.len() <= 60,
                |b| in_range(*b, scroll.bounds()),
            );
        let measure = gpui::canvas(
            move |b, window, _| {
                bounds.borrow_mut().insert(measured.clone(), b);
                if virtualize && visible != in_range(b, scroll.bounds()) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        if !visible {
            return div()
                .relative()
                .flex_none()
                .h(px(if sub { CHILD_HEIGHT } else { ROW_HEIGHT }))
                .child(measure);
        }
        let mut line = row()
            .relative()
            .group(gpui::SharedString::from(format!("row-{row_id}")))
            .child(measure)
            .when(chosen && !open, |el| {
                el.bg(rgb(self.accent.dark)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.))
                        .bg(rgb(self.accent.light)),
                )
            })
            // A parent that is unfolded: the line to its sub-items starts under its icon.
            .when(parent && unfolded, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(INSET + 8.))
                        .top(px(29.))
                        .bottom_0()
                        .w(px(1.))
                        .bg(rgb(CONTROL_LINE)),
                )
            })
            .when(open, |el| {
                el.bg(rgb(self.accent.dark)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.))
                        .bg(rgb(self.accent.light)),
                )
            })
            .when(self.panel.is_empty(), |el| {
                el.child(self.hover.spot(open, self.accent))
            })
            .w_full()
            .h(px(if sub { CHILD_HEIGHT } else { ROW_HEIGHT - 1. }))
            .px(px(INSET))
            .gap(px(ICON_GAP));
        if sub {
            line = line.child(
                div()
                    .w(px(12.))
                    .h(px(26.))
                    .relative()
                    .ml(px(8.))
                    .top(px(-13.))
                    .border_l_1()
                    .border_b_1()
                    .border_color(rgb(CONTROL_LINE))
                    .rounded_bl(px(SMALL_RADIUS)),
            )
        }
        line = line.child(div().mr(px(4.)).child(icon(
            if pr(item) { "pr" } else { "issue" },
            if item["isDraft"] == true {
                DIM
            } else if chosen || open {
                self.accent.light
            } else {
                MUTED
            },
        )));
        if review
            || parent_issue.is_some_and(|issue| repo(issue) != repo(item))
            || (!pr(item) && !assigned_to(item, text(&self.data.viewer, "login")))
        {
            line = line.child(
                self.repo_link(repo(item), DIM, META, cx)
                    .max_w(px(if self.compact { 62. } else { 150. }))
                    .truncate(),
            )
        }
        let target = item.clone();
        line = line
            .child(label(format!("#{}", number(item)), DIM, META).flex_none())
            .child(
                label(
                    text(item, "title").to_owned(),
                    if sub { MUTED } else { FG },
                    TITLE,
                )
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .id(gpui::SharedString::from(format!("title-{row_id}")))
                .hover(|s| s.underline())
                .cursor_pointer()
                .on_click(cx.listener(move |b, _, _, cx| {
                    cx.stop_propagation();
                    b.open_item(&target, cx)
                })),
            );
        line = line.child(div().flex_1());
        let badges = self.reviewer_badges(item, &row_id, Some(format!("row-{row_id}")), cx);
        let open_issue = !pr(item) && !review;
        line = line.child(badges).child(
            row()
                .flex_none()
                .w(px(if self.compact { 110. } else { 136. }))
                .gap(px(ICON_GAP))
                .justify_end()
                .when(open_issue, |el| {
                    el.child(self.blocked_icon(item, &row_id, cx))
                })
                .when_some(
                    statuses.get(id.as_str()).copied().unwrap_or(Some(item)),
                    |el, source| el.child(self.status_chip(source, &row_id, cx)),
                ),
        );
        let state = text(
            &item["commits"]["nodes"][0]["commit"]["statusCheckRollup"],
            "state",
        );
        line = line
            .child(
                row()
                    .flex_none()
                    .w(px(if self.compact { 32. } else { 44. }))
                    .justify_end()
                    .gap(px(10.))
                    .when(item_action::conflicting(item), |el| {
                        el.child(self.conflict_badge(item, cx))
                    })
                    .map(|el| {
                        if self.runs.iter().any(|r| workflows::matches_pull(r, item)) {
                            el.child(
                                row()
                                    .id("approval-required")
                                    .cursor_pointer()
                                    .child(workflows::warning())
                                    .side_tip(format!("approval-{row_id}"), self, cx, || {
                                        tooltip_label("Approval required · Open Actions", FG)
                                    })
                                    .on_click(cx.listener(|b, _, _, cx| {
                                        cx.stop_propagation();
                                        b.visit_section(2, cx);
                                    })),
                            )
                        } else {
                            el.when(!state.is_empty(), |el| {
                                el.child(self.pipeline_dot(item, "row-pipeline", cx))
                            })
                        }
                    }),
            )
            .child(
                div()
                    .ml(px(if self.compact { 0. } else { 6. }))
                    .opacity(if open || chosen { 1. } else { 0.6 })
                    .group_hover(format!("row-{row_id}"), |s| s.opacity(1.))
                    .child(motion::chevron(open, DIM)),
            );
        let data = item.clone();
        let hovered = item.clone();
        let fold_key = row_id.clone();
        let result = col()
            .flex_none()
            .when(!sub, |el| el.border_t_1().border_color(rgb(LINE)))
            .child(
                line.id(gpui::SharedString::from(row_id.clone()))
                    .cursor_pointer()
                    .on_hover(cx.listener(move |b, inside: &bool, _, cx| {
                        b.hover_task = None;
                        if *inside && !open && b.panel.is_empty() {
                            b.prefetch_detail(hovered.clone(), cx);
                        }
                    }))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.cursor = Some(row_id.clone());
                        if open {
                            b.open_row = None;
                            b.fold(&row_id, cx);
                        } else {
                            if let Some(previous) = b.open_row.take() {
                                b.fold(&previous, cx)
                            }
                            b.open_row = Some(row_id.clone());
                            b.load_detail(&data, cx);
                        }
                        cx.notify()
                    })),
            );
        result.children(self.foldable(&fold_key, open, || {
            div()
                .relative()
                .child(self.item_detail(item, review, sub, cx))
                .when(parent, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(INSET + 8.))
                            .top_0()
                            .bottom_0()
                            .w(px(1.))
                            .bg(rgb(CONTROL_LINE)),
                    )
                })
        }))
    }
    fn group(
        &self,
        name: &str,
        items: Vec<&Arc<V>>,
        review: bool,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = name.to_string();
        let closed = self.collapsed.contains(name);
        let prs = items.iter().filter(|v| pr(v)).count();
        let issues = items.len() - prs;
        let group = card().child(
            row()
                .id(gpui::SharedString::from(key.clone()))
                .cursor_pointer()
                .bg(rgb(SURFACE))
                .px(px(INSET))
                .gap(px(7.))
                .h(px(ROW_HEIGHT))
                .child(motion::chevron(!closed, DIM))
                .child(
                    self.repo_link(&key, FG, 14., cx)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(div().flex_1())
                .when(issues > 0, |el| {
                    el.child(label(format!("{issues} Issues"), MUTED, 12.))
                })
                .when(prs > 0, |el| {
                    el.child(label(format!("{prs} PRs"), MUTED, 12.))
                })
                .on_click(cx.listener(move |b, _, _, cx| {
                    if !b.collapsed.contains(&key) {
                        b.fold(&format!("group-{key}"), cx)
                    }
                    toggle(&mut b.collapsed, &key);
                    cx.notify()
                })),
        );
        let body = self.foldable(&format!("group-{name}"), !closed, || {
            self.group_body(name, &items, review, statuses, cx)
        });
        group.children(body)
    }
    fn group_body(
        &self,
        name: &str,
        items: &[&Arc<V>],
        review: bool,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut group = col().w_full();
        let grouped = self.preferences.group_bots();
        let (children, nested) = if review {
            Default::default()
        } else {
            links(
                &items
                    .iter()
                    .copied()
                    .filter(|i| !grouped || !dependency(i))
                    .collect::<Vec<_>>(),
            )
        };
        for item in items {
            let id = text(item, "id");
            if (grouped && dependency(item)) || nested.contains(id) {
                continue;
            }
            let pulls = children.get(id);
            group = group.child(self.item(item, review, None, pulls.is_some(), statuses, cx));
            if let Some(pulls) = pulls {
                for child in pulls {
                    group = group.child(self.item(child, false, Some(item), false, statuses, cx))
                }
                group = group.child(div().h(px(1.)))
            }
        }
        let deps: Vec<_> = items.iter().filter(|i| dependency(i)).collect();
        if grouped && !deps.is_empty() {
            let key = format!("deps{name}");
            let shown = self.expanded.contains(&key);
            let failures = deps
                .iter()
                .filter(|v| {
                    v["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] == "FAILURE"
                })
                .count();
            group = group.child(
                row()
                    .id(gpui::SharedString::from(key.clone()))
                    .cursor_pointer()
                    .bg(rgb(HOVER))
                    .h(px(40.))
                    .px(px(INSET))
                    .gap(px(10.))
                    .child(icon("package", MUTED))
                    .child("Dependency Updates")
                    .child(div().flex_1())
                    .when(failures > 0, |el| {
                        el.child(label(format!("{failures} failed"), RED, 12.))
                    })
                    .child(label(format!("{} PRs", deps.len()), MUTED, 12.))
                    .child(motion::chevron(shown, DIM))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if b.expanded.contains(&key) {
                            b.fold(&key, cx)
                        }
                        toggle(&mut b.expanded, &key);
                        cx.notify()
                    })),
            );
            group = group.children(self.foldable(&format!("deps{name}"), shown, || {
                let mut list = col().w_full();
                for item in &deps {
                    list = list.child(self.item(item, review, None, false, statuses, cx))
                }
                list
            }));
        }
        group
    }
    pub(super) fn home(&mut self, cx: &mut Context<Self>) -> Div {
        let data = &self.dashboard.sorted(self);
        let prs = data.assigned.iter().filter(|i| pr(i)).count();
        let counts = [data.assigned.len() - prs, prs, data.reviews.len()];
        if self.filter != 0 && counts[self.filter - 1] == 0 {
            self.filter = 0;
        }
        let mut filters = row().h(px(BUTTON_HEIGHT)).gap(px(ICON_GAP));
        for (position, (idx, count)) in counts
            .into_iter()
            .enumerate()
            .filter(|(_, count)| *count > 0)
            .enumerate()
        {
            if position > 0 {
                filters = filters.child(label("·", DIM, 13.))
            }
            let name = ["Issues", "Pull Requests", "Reviews"][idx];
            filters = filters.child(
                div()
                    .child(motion::count(
                        label(
                            format!("{count} {name}"),
                            if self.filter == idx + 1 { FG } else { MUTED },
                            CONTROL,
                        )
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|s| s.text_color(rgb(FG))),
                        idx,
                        count,
                    ))
                    .id(("filter", idx))
                    .cursor_pointer()
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.filter = if b.filter == idx + 1 { 0 } else { idx + 1 };
                        cx.notify()
                    })),
            );
        }
        // Page actions sit on the todo page itself, right of the filters.
        let reloading = self.busy && self.api.is_some() && self.polling.show_loading();
        let refresh = ghost()
            .id("refresh")
            .when(reloading, |el| {
                el.child(motion::spin(icon("refresh", MUTED)))
            })
            .when(!reloading, |el| el.child(icon("refresh", MUTED)))
            .w(px(BUTTON_HEIGHT))
            .px_0()
            .justify_center()
            .side_tip("refresh", self, cx, || tooltip_label("Refresh", FG))
            .when(self.api.is_some(), |el| {
                el.on_click(cx.listener(|b, _, _, cx| b.action("refresh", cx)))
            });
        let actions = row()
            .gap(px(CONTROL_GAP))
            .child(
                button("New issue")
                    .id("plus")
                    .when(self.api.is_some(), |el| {
                        el.on_click(cx.listener(|b, _, _, cx| b.action("plus", cx)))
                    }),
            )
            .child(refresh);
        let mut body = col().gap(px(GROUP_GAP)).child(
            row()
                .mb(px(4.))
                .child(filters)
                .child(div().flex_1())
                .child(actions),
        );
        if self.busy
            && data.assigned.is_empty()
            && data.reviews.is_empty()
            && self.polling.show_loading()
        {
            return body.child(motion::loading(dashboard_placeholder()));
        }
        let statuses = self.status_sources();
        let grouped = filtered_groups(data, self.filter, self.preferences.group_bots());
        for section in self.preferences.order {
            use preferences::Section::*;
            match section {
                Reviews if matches!(self.filter, 0 | 3) && !data.reviews.is_empty() => {
                    body = body.child(self.group(
                        "Review requested",
                        data.reviews.iter().collect(),
                        true,
                        &statuses,
                        cx,
                    ));
                }
                Assigned | Other if self.filter != 3 => {
                    for ((other, name), rows) in &grouped {
                        if *other != (section == Other) {
                            continue;
                        }
                        let items = rows.clone();
                        if !items.is_empty() {
                            body = body.child(self.group(name, items, false, &statuses, cx));
                        }
                    }
                }
                _ => {}
            }
        }
        body
    }
}

#[test]
fn dashboard_reuses_sorting_until_inputs_change() {
    let mut board = Board::default();
    let sorted = board.dashboard.sorted(&board);
    assert!(Arc::ptr_eq(&sorted, &board.dashboard.sorted(&board)));
    board.edits.seq += 1;
    let edited = board.dashboard.sorted(&board);
    assert!(!Arc::ptr_eq(&sorted, &edited));
    board.data = Arc::new(Overview::default());
    assert!(!Arc::ptr_eq(&edited, &board.dashboard.sorted(&board)));
}

#[test]
#[ignore = "local performance measurement"]
fn measure_dashboard() {
    let board=Board { data:Arc::new(Overview {
        assigned:(0..5000).map(|id|Arc::new(json!({"id":id.to_string(),"number":id,"__typename":"Issue","repository":{"nameWithOwner":format!("org/r{}",id%100)}}))).collect(),
        ..Default::default()
    }),..Default::default()};
    let start = std::time::Instant::now();
    let sorted = board.dashboard.sorted(&board);
    let cold = start.elapsed();
    let start = std::time::Instant::now();
    for _ in 0..1000 {
        assert!(Arc::ptr_eq(&sorted, &board.dashboard.sorted(&board)));
    }
    println!(
        "5000 items: sort {cold:?}, 1000 cache hits {:?}",
        start.elapsed()
    );
}
