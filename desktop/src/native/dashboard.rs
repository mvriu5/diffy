use super::*;
use std::{cell::Cell, rc::Rc, time::Instant};

#[derive(Clone, Copy)]
struct Fade {
    start: Instant,
    from: f32,
    to: f32,
}

impl Fade {
    fn value(self, now: Instant) -> f32 {
        let t = (now.duration_since(self.start).as_secs_f32() * 1000. / motion::COLOR_MS as f32)
            .min(1.);
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
}

#[derive(IntoElement)]
struct HomeLink {
    text: String,
    owner: Option<String>,
    color: u32,
    accent: u32,
    arrow: bool,
    meta: bool,
}

impl RenderOnce for HomeLink {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_state(cx, |_, _| {
            Cell::new(Fade {
                start: Instant::now(),
                from: 0.,
                to: 0.,
            })
        });
        let fade = state.read(cx).get();
        let t = if cx.reduce_motion() {
            fade.to
        } else {
            fade.value(Instant::now())
        };
        if t != fade.to {
            window.request_animation_frame();
        }
        let header = self.owner.is_some();
        row()
            .id("link-ink")
            .min_w_0()
            .h(px(24.))
            .cursor_pointer()
            .on_hover(move |inside, window, cx| {
                let now = Instant::now();
                let state = state.read(cx);
                let from = state.get().value(now);
                state.set(Fade {
                    start: now,
                    from,
                    to: if *inside { 1. } else { 0. },
                });
                window.refresh();
            })
            .when_some(self.owner, |el, owner| {
                el.child(
                    label(owner, MUTED, TITLE)
                        .text_color(motion::blend(MUTED, self.accent, t * 0.75))
                        .truncate(),
                )
                .child(label("/", DIM, TITLE).mx(px(3.)).flex_none())
            })
            .child(
                label(self.text, self.color, if self.meta { META } else { TITLE })
                    .text_color(motion::blend(self.color, self.accent, t))
                    .when(header, |el| el.font_weight(FontWeight::SEMIBOLD))
                    .when(!header && !self.meta, |el| {
                        el.font_weight(FontWeight::MEDIUM)
                    })
                    .min_w_0()
                    .truncate(),
            )
            // Reserve the arrow's space so hovering never changes truncation or hit targets.
            .when(self.arrow, |el| {
                el.child(
                    row()
                        .flex_none()
                        .w(px(17.))
                        .opacity(t)
                        .pl(px(1. + 4. * t))
                        .child(icon("arrow-right", self.accent).size(px(12.))),
                )
            })
    }
}

#[derive(Clone, Copy)]
struct Slide {
    target: f32,
    offset: f32,
    start: Instant,
}

impl Slide {
    fn advance(&mut self, target: f32, now: Instant) -> f32 {
        let t = (now.duration_since(self.start).as_secs_f32() / 0.24).min(1.);
        let remaining = self.offset * (1. - t).powi(3);
        if self.target == target {
            return remaining;
        }
        // Keep long jumps local so text never sweeps across unrelated cards.
        self.offset = (self.target + remaining - target).clamp(-ROW_HEIGHT, ROW_HEIGHT);
        self.target = target;
        self.start = now;
        self.offset
    }
}

#[derive(IntoElement)]
struct SortedRow {
    key: gpui::SharedString,
    y: f32,
    view: Div,
}

impl RenderOnce for SortedRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if cx.reduce_motion() {
            return self.view;
        }
        let now = Instant::now();
        let state = window.use_keyed_state(self.key, cx, |_, _| {
            Cell::new(Slide {
                target: self.y,
                offset: 0.,
                start: now,
            })
        });
        let state = state.read(cx);
        let mut slide = state.get();
        let dy = slide.advance(self.y, now);
        state.set(slide);
        if dy.abs() < 0.1 {
            return self.view;
        }
        window.request_animation_frame();
        self.view.relative().top(px(dy)).bg(rgb(BG))
    }
}

#[derive(IntoElement)]
struct StatusChange {
    name: String,
    color: u32,
    view: Div,
}

impl RenderOnce for StatusChange {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if cx.reduce_motion() {
            return self.view;
        }
        let key = (self.name, self.color);
        let state = window.use_state(cx, |_, _| std::cell::RefCell::new((key.clone(), None)));
        let mut state = state.read(cx).borrow_mut();
        if state.0 != key {
            *state = (key, Some(Instant::now()));
        }
        let Some(start) = state.1 else {
            return self.view;
        };
        let t = (start.elapsed().as_secs_f32() / 0.18).min(1.);
        if t >= 1. {
            state.1 = None;
            return self.view;
        }
        window.request_animation_frame();
        let fade = (1. - t).powi(3);
        self.view
            .relative()
            .top(px(4. * fade))
            .opacity(1. - 0.55 * fade)
            .rounded(px(SMALL_RADIUS))
            .bg(tinted(self.color, (56. * (1. - t)) as u8))
    }
}

#[derive(Default)]
pub(super) struct Cache(std::cell::RefCell<Option<Rc<Snapshot>>>);

struct Snapshot {
    source: Arc<Overview>,
    preferences: preferences::Preferences,
    edits: (usize, usize),
    sorted: Arc<Overview>,
    counts: [usize; 3],
    filter: usize,
    groups: Vec<(bool, String, Group)>,
    reviews: Group,
    status_links: Vec<LinkedRow>,
}

struct LinkedRow {
    item: Arc<V>,
    pulls: Vec<Arc<V>>,
}

struct Group {
    prs: usize,
    issues: usize,
    rows: Vec<LinkedRow>,
    dependencies: Vec<Arc<V>>,
}

impl Group {
    fn new(mut items: Vec<&Arc<V>>, review: bool, group_bots: bool) -> Self {
        let prs = items.iter().filter(|v| pr(v)).count();
        let issues = items.len() - prs;
        let mut dependencies = Vec::new();
        if group_bots {
            items.retain(|item| {
                if dependency(item) {
                    dependencies.push(Arc::clone(item));
                    false
                } else {
                    true
                }
            });
        }
        let (children, nested) = if review {
            Default::default()
        } else {
            links(&items)
        };
        let rows = items
            .into_iter()
            .filter(|item| !nested.contains(text(item, "id")))
            .map(|item| LinkedRow {
                item: item.clone(),
                pulls: children
                    .get(text(item, "id"))
                    .into_iter()
                    .flatten()
                    .copied()
                    .cloned()
                    .collect(),
            })
            .collect();
        Self {
            prs,
            issues,
            rows,
            dependencies,
        }
    }
}

impl Cache {
    fn prepared(&self, board: &Board) -> Rc<Snapshot> {
        let edits = (board.edits.seq, board.edits.blockers.len());
        let mut cache = self.0.borrow_mut();
        let sorted = if let Some(s) = cache.as_ref()
            && Arc::ptr_eq(&s.source, &board.data)
            && s.edits == edits
            && s.preferences == board.preferences
        {
            if s.filter == board.filter {
                return s.clone();
            }
            s.sorted.clone()
        } else {
            Arc::new(board.dashboard_data())
        };
        let prs = sorted.assigned.iter().filter(|i| pr(i)).count();
        let counts = [sorted.assigned.len() - prs, prs, sorted.reviews.len()];
        let mut filter = board.filter;
        if filter != 0 && counts[filter - 1] == 0 {
            filter = 0;
        }
        let bots = board.preferences.group_bots();
        let groups = if filter == 3 {
            Vec::new()
        } else {
            filtered_groups(&sorted, filter, bots)
                .into_iter()
                .filter(|(_, items)| !items.is_empty())
                .map(|((other, name), items)| {
                    (other, name.to_owned(), Group::new(items, false, bots))
                })
                .collect()
        };
        let snapshot = Rc::new(Snapshot {
            source: board.data.clone(),
            preferences: board.preferences.clone(),
            edits,
            counts,
            filter,
            groups,
            reviews: Group::new(sorted.reviews.iter().collect(), true, bots),
            status_links: board.status_links(),
            sorted,
        });
        *cache = Some(snapshot.clone());
        snapshot
    }
}

// GPUI clips children to rectangular bounds, so paint each exposed corner explicitly.
const INNER_RADIUS: f32 = CARD_RADIUS - 1.;

#[derive(Clone, Copy, PartialEq)]
enum RowPosition {
    Parent,
    Middle,
    Last,
}

impl RowPosition {
    fn leaf(last: bool) -> Self {
        if last { Self::Last } else { Self::Middle }
    }
}

fn accent_bar(color: u32, last: bool) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom(px(if last { INNER_RADIUS } else { 0. }))
        .w(px(2.))
        .bg(rgb(color))
}

impl Board {
    fn home_repo(&self, path: &str, header: bool, cx: &mut Context<Self>) -> Div {
        let Some((owner, name)) = path.split_once('/') else {
            return label(path.to_owned(), FG, TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .truncate();
        };
        let link = HomeLink {
            text: if header { name } else { path }.to_owned(),
            owner: header.then(|| owner.to_owned()),
            color: if header { FG } else { DIM },
            accent: self.accent.light,
            arrow: header && !self.compact,
            meta: !header,
        };
        let path = path.to_owned();
        row()
            .min_w_0()
            .child(row().id("home-repo").min_w_0().child(link).on_tab_click(
                cx,
                move |b, mode, cx| {
                    cx.stop_propagation();
                    b.open_repo(&path, mode, cx)
                },
            ))
    }

    fn status_links(&self) -> Vec<LinkedRow> {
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
        items
            .into_iter()
            .filter(|item| !pr(item))
            .filter_map(|item| {
                let pulls = children.get(text(item, "id"))?;
                Some(LinkedRow {
                    item: item.clone(),
                    pulls: pulls.iter().copied().cloned().collect(),
                })
            })
            .collect()
    }

    // Resolve pending edits live, even when the issue/PR relationships haven't changed.
    fn resolve_statuses<'a>(&self, links: &'a [LinkedRow]) -> HashMap<&'a str, Option<&'a Arc<V>>> {
        let mut sources = HashMap::new();
        for LinkedRow { item: issue, pulls } in links {
            let id = text(issue, "id");
            let source = std::iter::once(issue)
                .chain(pulls.iter())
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
    pub(super) fn row_popup(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (item, position) = self.row_menu.as_ref()?;
        let mut menu =
            context_list("home-actions").on_mouse_down_out(cx.listener(|b, _, _, cx| {
                b.row_menu = None;
                cx.notify();
            }));
        for (action, glyph, caption) in [
            (
                "open-item",
                if pr(item) { "pr" } else { "issue" },
                "Open in tab",
            ),
            ("open-repo", "repo", "Open repository"),
            ("github", "open-external", "Open on GitHub"),
            ("copy-url", "copy", "Copy link"),
            ("copy-title", "copy", "Copy title"),
        ] {
            let item = item.clone();
            menu = menu.child(
                context_option(action, glyph, caption)
                    .on_middle(cx, {
                        let item = item.clone();
                        move |b, cx| match action {
                            "open-item" => b.open_item(&item, TabMode::Background, cx),
                            "open-repo" => b.open_repo(repo(&item), TabMode::Background, cx),
                            _ => {}
                        }
                    })
                    .on_click(cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        b.row_menu = None;
                        match action {
                            "open-item" => b.open_item(&item, TabMode::Foreground, cx),
                            "open-repo" => b.open_repo(repo(&item), TabMode::Foreground, cx),
                            "github" => cx.open_url(text(&item, "url")),
                            _ => cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                text(&item, if action == "copy-url" { "url" } else { "title" })
                                    .to_owned(),
                            )),
                        }
                        cx.notify();
                    })),
            );
        }
        Some(context_popup(*position, menu))
    }
    fn item(
        &self,
        item: &Arc<V>,
        review: bool,
        parent_issue: Option<&V>,
        position: RowPosition,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> (Div, bool) {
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
        let parent = position == RowPosition::Parent;
        let last = position == RowPosition::Last;
        let round_line = last && !unfolded;
        let chosen = self.cursor.as_ref() == Some(&row_id);
        self.rows.borrow_mut().push((row_id.clone(), item.clone()));
        let bounds = self.row_bounds.clone();
        let measured = row_id.clone();
        // Preserve the exact layout and keyboard order while omitting expensive
        // controls outside the viewport. Expanded/animating rows keep their real height.
        let scroll = self.scroll[0].clone();
        let virtualize =
            !unfolded && !chosen && self.data.assigned.len() + self.data.reviews.len() > 20;
        let in_range = |bounds: Bounds<gpui::Pixels>, view: Bounds<gpui::Pixels>| {
            bounds.bottom() >= view.top() - px(120.) && bounds.top() <= view.bottom() + px(120.)
        };
        // The list may have scrolled since the rows were measured.
        let offset = self.row_offset.clone();
        let moved = gpui::point(px(0.), scroll.offset().y - offset.get());
        let visible = !virtualize
            || bounds.borrow().get(&row_id).map_or_else(
                || self.rows.borrow().len() <= 60,
                |b| in_range(*b + moved, scroll.bounds()),
            );
        let measure = gpui::canvas(
            move |b, window, _| {
                bounds.borrow_mut().insert(measured.clone(), b);
                offset.set(scroll.offset().y);
                if virtualize && visible != in_range(b, scroll.bounds()) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        if !visible {
            return (
                div()
                    .relative()
                    .flex_none()
                    .h(px(if sub { CHILD_HEIGHT } else { ROW_HEIGHT }))
                    .child(measure),
                false,
            );
        }
        let mut line = row()
            .relative()
            .group(gpui::SharedString::from(format!("row-{row_id}")))
            .child(measure)
            .when(round_line, |el| el.rounded_b(px(INNER_RADIUS)))
            .when(chosen || open, |el| {
                el.bg(rgb(self.accent.dark))
                    .child(accent_bar(self.accent.light, round_line))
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
            .when(self.panel.is_empty() && !chosen && !open, |el| {
                el.hover(|s| s.bg(rgb(HOVER)))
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
        line = line.child(
            div().mr(px(4.)).child(
                icon(
                    if pr(item) { "pr" } else { "issue" },
                    if item["isDraft"] == true {
                        DIM
                    } else if chosen || open {
                        self.accent.light
                    } else {
                        MUTED
                    },
                )
                .group_hover(format!("row-{row_id}"), |s| s.text_color(rgb(FG))),
            ),
        );
        if review
            || parent_issue.is_some_and(|issue| repo(issue) != repo(item))
            || (!pr(item) && !assigned_to(item, text(&self.data.viewer, "login")))
        {
            line = line.child(
                self.home_repo(repo(item), false, cx)
                    .max_w(px(if self.compact { 62. } else { 150. })),
            )
        }
        let target = item.clone();
        line = line
            .child(label(format!("#{}", number(item)), DIM, BADGE).flex_none())
            .child(
                row()
                    .min_w_0()
                    .id(gpui::SharedString::from(format!("title-{row_id}")))
                    .on_drag(
                        chat::flow::Source::Link(text(item, "url").to_owned()),
                        chat::flow::drag,
                    )
                    .child(HomeLink {
                        text: text(item, "title").to_owned(),
                        owner: None,
                        color: if sub { MUTED } else { FG },
                        accent: self.accent.light,
                        arrow: !self.compact,
                        meta: false,
                    })
                    .on_tab_click(cx, move |b, mode, cx| {
                        cx.stop_propagation();
                        b.open_item(&target, mode, cx)
                    }),
            );
        line = line.child(div().flex_1());
        let badges = self.reviewer_badges(item, &row_id, Some(format!("row-{row_id}")), cx);
        let open_issue = !pr(item) && !review;
        line = line.child(badges).child(
            row()
                .flex_none()
                .w(px(if self.compact { 80. } else { 96. }))
                .when_some(
                    statuses.get(id.as_str()).copied().unwrap_or(Some(item)),
                    |el, source| {
                        let status = self.status_of(source);
                        el.child(StatusChange {
                            name: text(status, "name").to_owned(),
                            color: if status["name"].is_string() {
                                editors::status_color(text(status, "color"))
                            } else {
                                DIM
                            },
                            view: self.status_chip(source, &row_id, cx),
                        })
                    },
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
                    .w(px(22.))
                    .justify_center()
                    .when(open_issue, |el| {
                        el.child(self.blocked_icon(item, &row_id, cx))
                    })
                    .when(item_action::conflicting(item), |el| {
                        el.child(self.conflict_badge(item, &row_id, cx))
                    }),
            )
            .child(row().flex_none().w(px(20.)).justify_center().map(|el| {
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
                        el.child(self.pipeline_dot(item, Some(&row_id), cx))
                    })
                }
            }))
            .child(
                div()
                    .ml(px(if self.compact { 0. } else { 6. }))
                    .opacity(if open || chosen { 1. } else { 0. })
                    .group_hover(format!("row-{row_id}"), |s| s.opacity(1.))
                    .child(motion::chevron(open, DIM)),
            );
        let data = item.clone();
        let hovered = item.clone();
        let target = item.clone();
        let fold_key = row_id.clone();
        let result = col()
            .flex_none()
            .when(!sub, |el| el.border_t_1().border_color(rgb(LINE)))
            .child(
                line.when_some(
                    self.pulse
                        .highlights
                        .get(&id)
                        .filter(|at| at.elapsed().as_millis() < 1600 && !cx.reduce_motion()),
                    |line, at| {
                        let alpha = (1. - at.elapsed().as_secs_f32() / 1.6).max(0.);
                        line.relative().child(
                            div()
                                .absolute()
                                .inset_0()
                                .when(round_line, |el| el.rounded_b(px(INNER_RADIUS)))
                                .bg(tinted(self.accent.light, (46. * alpha) as u8)),
                        )
                    },
                )
                .id(gpui::SharedString::from(row_id.clone()))
                .cursor_pointer()
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                        if b.panel.is_empty() && b.text_sel.is_none() {
                            b.row_menu = Some((target.clone(), e.position));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }),
                )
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
        (
            result.children(self.foldable(&fold_key, open, || {
                div()
                    .relative()
                    .bg(rgb(SURFACE))
                    .when(last, |el| el.rounded_b(px(INNER_RADIUS)))
                    .child(accent_bar(self.accent.base, last))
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
            })),
            true,
        )
    }
    fn group(
        &self,
        name: &str,
        prepared: &Group,
        review: bool,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = name.to_string();
        let closed = self.collapsed.contains(name);
        let prs = prepared.prs;
        let issues = prepared.issues;
        let group = card().child(
            row()
                .rounded_t(px(INNER_RADIUS))
                .when(closed, |el| el.rounded_b(px(INNER_RADIUS)))
                .id(gpui::SharedString::from(key.clone()))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(HOVER)))
                .px(px(INSET))
                .gap(px(7.))
                .h(px(ROW_HEIGHT))
                .child(motion::chevron(!closed, DIM))
                .child(
                    icon(if review { "pr" } else { "repo" }, MUTED)
                        .size(px(15.))
                        .flex_none(),
                )
                .child(self.home_repo(&key, true, cx))
                .child(div().flex_1())
                .when(issues > 0, |el| {
                    let noun = if issues == 1 { "issue" } else { "issues" };
                    el.child(label(format!("{issues} {noun}"), DIM, META).flex_none())
                })
                .when(prs > 0, |el| {
                    let noun = if prs == 1 { "PR" } else { "PRs" };
                    el.child(label(format!("{prs} {noun}"), DIM, META).flex_none())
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
            self.group_body(name, prepared, review, statuses, cx)
        });
        group.children(body)
    }
    fn group_body(
        &self,
        name: &str,
        prepared: &Group,
        review: bool,
        statuses: &HashMap<&str, Option<&Arc<V>>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut group = col().w_full();
        let mut y = 0.;
        for (index, LinkedRow { item, pulls }) in prepared.rows.iter().enumerate() {
            let last = index + 1 == prepared.rows.len() && prepared.dependencies.is_empty();
            let id = text(item, "id");
            let pulls = (!pulls.is_empty()).then_some(pulls);
            let position = if pulls.is_some() {
                RowPosition::Parent
            } else {
                RowPosition::leaf(last)
            };
            let (line, mut visible) = self.item(item, review, None, position, statuses, cx);
            let mut view = line;
            if let Some(pulls) = pulls {
                view = col().flex_none().child(view);
                for (i, child) in pulls.iter().enumerate() {
                    let position = RowPosition::leaf(last && i + 1 == pulls.len());
                    let (line, shown) = self.item(child, false, Some(item), position, statuses, cx);
                    visible |= shown;
                    view = view.child(line);
                }
                view = view.child(div().h(px(1.)))
            }
            // Track order within this group only. Expanding details or scrolling
            // must not trigger movement. Keep linked PRs attached to their issue.
            group = if visible {
                group.child(SortedRow {
                    key: format!("sort-{review}-{id}").into(),
                    y,
                    view,
                })
            } else {
                group.child(view)
            };
            y += ROW_HEIGHT + pulls.map_or(0., |p| CHILD_HEIGHT * p.len() as f32 + 1.);
        }
        let deps = &prepared.dependencies;
        if !deps.is_empty() {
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
                    .when(!shown, |el| el.rounded_b(px(INNER_RADIUS)))
                    .id(gpui::SharedString::from(key.clone()))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .border_t_1()
                    .border_color(rgb(LINE))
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
                for (i, item) in deps.iter().enumerate() {
                    let position = RowPosition::leaf(i + 1 == deps.len());
                    list = list.child(self.item(item, review, None, position, statuses, cx).0)
                }
                list
            }));
        }
        group
    }
    pub(super) fn home(&mut self, cx: &mut Context<Self>) -> Div {
        let snapshot = self.dashboard.prepared(self);
        let data = &snapshot.sorted;
        let counts = snapshot.counts;
        self.filter = snapshot.filter;
        let mut filters = row().flex_wrap().gap(px(3.));
        for (idx, count) in counts.into_iter().enumerate() {
            let name = ["Issues", "Pull requests", "Reviews"][idx];
            let active = self.filter == idx + 1;
            filters = filters.child(
                page_filter(name, active, self.accent)
                    .id(("filter", idx))
                    .when(count == 0, |el| {
                        el.opacity(0.55).cursor_default().tab_stop(false)
                    })
                    .child(motion::count(
                        count,
                        if active { self.accent.light } else { FG },
                        if active { BG } else { ACTIVE },
                    ))
                    .when(count > 0, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            b.filter = if active { 0 } else { idx + 1 };
                            cx.notify()
                        }))
                    }),
            );
        }
        // Page actions sit on the todo page itself, right of the filters.
        let reloading = self.busy && self.api.is_some() && self.polling.show_loading();
        let refresh = ghost()
            .id("refresh")
            .tactile("refresh", self, cx)
            .child(Refresh::new(reloading))
            .w(px(BUTTON_HEIGHT))
            .px_0()
            .justify_center()
            .side_tip("refresh", self, cx, || shortcut_tip("Refresh", "R"))
            .when(self.api.is_some(), |el| {
                el.on_click(cx.listener(|b, _, _, cx| b.action("refresh", cx)))
            });
        let actions = row()
            .gap(px(CONTROL_GAP))
            .child(
                submit("+ New issue", self.accent, false)
                    .id("plus")
                    .tactile("plus", self, cx)
                    .side_tip("plus", self, cx, || shortcut_tip("New issue", "N"))
                    .when(self.api.is_some(), |el| {
                        el.on_click(cx.listener(|b, _, _, cx| b.action("plus", cx)))
                    }),
            )
            .child(refresh);
        let mut body = col().gap(px(DASHBOARD_GAP)).child(
            row()
                .flex_wrap()
                .gap(px(6.))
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
        body = body.children(self.access_notice(cx));
        body = body.children(self.digest(cx));
        let statuses = self.resolve_statuses(&snapshot.status_links);
        let mut index = 0;
        for section in self.preferences.order {
            use preferences::Section::*;
            match section {
                Reviews if matches!(self.filter, 0 | 3) && !data.reviews.is_empty() => {
                    body = body.child(motion::section(
                        self.group("Review requested", &snapshot.reviews, true, &statuses, cx),
                        index,
                    ));
                    index += 1;
                }
                Assigned | Other if self.filter != 3 => {
                    for (other, name, items) in &snapshot.groups {
                        if *other != (section == Other) {
                            continue;
                        }
                        body = body.child(motion::section(
                            self.group(name, items, false, &statuses, cx),
                            index,
                        ));
                        index += 1;
                    }
                }
                _ => {}
            }
        }
        if index == 0 && !self.busy && self.polling.error.is_none() && self.error.is_none() {
            body = body.child(
                col()
                    .items_center()
                    .mt(px(60.))
                    .gap(px(8.))
                    .child(motion::completed(self.accent))
                    .child(heading("You're all caught up"))
                    .child(label(
                        "No issues, pull requests or reviews to show.",
                        MUTED,
                        CONTROL,
                    )),
            );
        }
        body
    }
}

#[test]
fn reorder_starts_in_place_and_reverses_without_jumping() {
    let start = Instant::now();
    let mut slide = Slide {
        target: ROW_HEIGHT,
        offset: 0.,
        start,
    };
    assert_eq!(slide.advance(ROW_HEIGHT, start), 0.);
    assert_eq!(slide.advance(0., start), ROW_HEIGHT);
    let mid = start + std::time::Duration::from_millis(120);
    let position = slide.advance(0., mid);
    assert_eq!(position, ROW_HEIGHT / 8.);
    assert_eq!(slide.advance(ROW_HEIGHT, mid) + ROW_HEIGHT, position);
    assert_eq!(
        slide.advance(ROW_HEIGHT, mid + std::time::Duration::from_millis(240)),
        0.
    );
    assert_eq!(
        slide.advance(
            ROW_HEIGHT * 20.,
            mid + std::time::Duration::from_millis(250)
        ),
        -ROW_HEIGHT
    );
}

#[test]
fn link_hover_reverses_at_current_color() {
    let start = Instant::now();
    let duration = std::time::Duration::from_millis(motion::COLOR_MS);
    let enter = Fade {
        start,
        from: 0.,
        to: 1.,
    };
    let turn = start + duration / 3;
    let from = enter.value(turn);
    assert!(from > 0. && from < 1.);
    let leave = Fade {
        start: turn,
        from,
        to: 0.,
    };
    assert_eq!(leave.value(turn), from);
    assert_eq!(leave.value(turn + duration), 0.);
    assert_eq!(enter.value(start + duration), 1.);
}

#[test]
fn linked_rows_share_one_editable_status_across_filters() {
    let issue = Arc::new(json!({"id":"I","number":1}));
    let pull = Arc::new(json!({"__typename":"PullRequest","id":"P",
        "closingIssuesReferences":{"nodes":[{"id":"I"}]},
        "projectItems":{"nodes":[{"status":{"name":"Ready"}}]}}));
    let mut board = Board {
        data: Arc::new(Overview {
            assigned: vec![issue.clone(), pull.clone()],
            ..Default::default()
        }),
        ..Default::default()
    };
    let snapshot = board.dashboard.prepared(&board);
    assert_eq!(
        board.resolve_statuses(&snapshot.status_links)["I"],
        Some(&pull)
    );
    assert_eq!(board.resolve_statuses(&snapshot.status_links)["P"], None);
    board
        .edits
        .status
        .insert("I".into(), (1, json!({"name":"Done"})));
    assert_eq!(
        board.resolve_statuses(&snapshot.status_links)["I"],
        Some(&issue)
    );
    assert!(Rc::ptr_eq(&snapshot, &board.dashboard.prepared(&board)));
    assert_eq!(snapshot.groups[0].2.rows[0].pulls, vec![pull.clone()]);
    board.filter = 2;
    let filtered = board.dashboard.prepared(&board);
    assert!(Arc::ptr_eq(&snapshot.sorted, &filtered.sorted));
    assert_eq!(filtered.groups[0].2.rows[0].item, pull);
    let snapshot = filtered;
    assert_eq!(
        board.resolve_statuses(&snapshot.status_links)["P"],
        Some(&issue)
    );
}

#[test]
fn grouping_preserves_bot_counts_and_review_order() {
    let bot =
        Arc::new(json!({"__typename":"PullRequest","id":"B","author":{"login":"dependabot"}}));
    let pull = Arc::new(json!({"__typename":"PullRequest","id":"P"}));
    let group = Group::new(vec![&bot, &pull], true, true);
    assert_eq!(group.prs, 2);
    assert_eq!(group.dependencies, vec![bot.clone()]);
    assert_eq!(group.rows[0].item, pull);
    let flat = Group::new(vec![&bot, &pull], true, false);
    assert!(flat.dependencies.is_empty());
    assert_eq!(flat.rows[0].item, bot);
    assert_eq!(flat.rows[1].item, pull);
}

#[test]
fn dashboard_reuses_sorting_until_inputs_change() {
    let mut board = Board::default();
    let sorted = board.dashboard.prepared(&board);
    assert!(Rc::ptr_eq(&sorted, &board.dashboard.prepared(&board)));
    board.edits.seq += 1;
    let edited = board.dashboard.prepared(&board);
    assert!(!Rc::ptr_eq(&sorted, &edited));
    board.data = Arc::new(Overview::default());
    assert!(!Rc::ptr_eq(&edited, &board.dashboard.prepared(&board)));
}

#[test]
#[ignore = "local performance measurement"]
fn measure_dashboard() {
    let board=Board { data:Arc::new(Overview {
        assigned:(0..5000).map(|id|Arc::new(json!({"id":id.to_string(),"number":id,"__typename":"Issue","repository":{"nameWithOwner":format!("org/r{}",id%100)}}))).collect(),
        ..Default::default()
    }),..Default::default()};
    let start = std::time::Instant::now();
    let sorted = board.dashboard.prepared(&board);
    let cold = start.elapsed();
    let start = std::time::Instant::now();
    for _ in 0..1000 {
        assert!(Rc::ptr_eq(&sorted, &board.dashboard.prepared(&board)));
    }
    println!(
        "5000 items: initial preparation {cold:?}, 1000 cache hits {:?}",
        start.elapsed()
    );
}
