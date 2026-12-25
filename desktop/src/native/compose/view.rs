use super::*;

impl Board {
    fn picker_avatar(&self, menu: u8, title: &str) -> Option<Div> {
        if !matches!(menu, 1 | 6) {
            return None;
        }
        let login = title.strip_prefix('@')?;
        let user = loaded_options(&self.form.meta.people)
            .iter()
            .find(|u| text(u, "login") == login)
            .or_else(|| (text(&self.data.viewer, "login") == login).then_some(&self.data.viewer))?;
        Some(self.avatar(user))
    }

    /// One labelled select of the new-issue dialog; its list floats over the dialog.
    #[allow(clippy::too_many_arguments)]
    fn picker(
        &self,
        caption: &'static str,
        menu: u8,
        value: Option<String>,
        placeholder: &'static str,
        disabled: bool,
        options: Vec<(String, bool, Option<u32>, Pick)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let disabled = disabled || self.form.busy;
        let open = self.form.menu == menu && !disabled;
        let selector = select_box(("picker", menu as usize), open, disabled)
            .when_some(
                value
                    .as_deref()
                    .and_then(|title| self.picker_avatar(menu, title)),
                |el, a| el.child(a),
            )
            .child(match &value {
                Some(v) => label(v.clone(), FG, 13.).truncate().flex_1().min_w_0(),
                None if placeholder == "Loading …" => div()
                    .flex_1()
                    .min_w_0()
                    .child(motion::loading(bone(70., 9.).max_w_full())),
                None => label(placeholder, DIM, 13.).truncate().min_w_0(),
            })
            .child(motion::dropdown(open))
            .when(!disabled, |el| {
                el.on_click(cx.listener(move |b, _, _, cx| {
                    let key = format!("menu{menu}");
                    if b.form.menu == menu {
                        b.form.menu = 0
                    } else if !b.just_closed(&key) {
                        b.form.menu = menu;
                        if menu == 5 {
                            b.autofocus = Some(Field::IssueBlocker)
                        }
                    }
                    b.options_open = false;
                    cx.notify()
                }))
            });
        let mut field = col()
            .flex_1()
            .min_w_0()
            .gap(px(ICON_GAP))
            .child(label(caption, MUTED, 13.))
            .child(selector);
        if open {
            let mut list = col();
            if options.is_empty() {
                list = list.child(label("Nothing to choose from.", MUTED, 12.).p(px(8.)));
            }
            if !options.is_empty() {
                let options = std::rc::Rc::new(options);
                let items = options.clone();
                list = list.child(self.virtual_options(
                    "issue-options",
                    items.len(),
                    move |i, b| {
                        let (name, selected, color, _) = &items[i];
                        (name.clone(), *selected, b.picker_avatar(menu, name), *color)
                    },
                    std::rc::Rc::new(move |i, b, cx| {
                        (options[i].3)(b);
                        cx.notify();
                    }),
                    cx,
                ));
            }
            let search = (menu == 5).then(|| self.input(Field::IssueBlocker));
            let menu_list = select_list(("picker-list", menu as usize), 300.)
                .when_some(search, |el, input| {
                    el.child(div().p(px(4.)).text_size(px(13.)).child(input))
                })
                .child(list)
                .on_mouse_down_out(cx.listener(move |b, _, _, cx| {
                    if b.form.menu == menu {
                        b.form.menu = 0;
                        b.note_closed(format!("menu{menu}"));
                        cx.notify()
                    }
                }));
            field = field.child(floating(menu_list))
        }
        field
    }
    fn issue_fields(&self, pr: bool, cx: &mut Context<Self>) -> Div {
        let f = &self.form;
        let meta = &f.meta;
        let project = f
            .project
            .and_then(|i| loaded_options(&meta.projects).get(i));
        let people_disabled = !matches!(meta.people, Some(Ok(_)));
        let issues_disabled = !matches!(meta.issues, Some(Ok(_)));
        let mut assignees: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        if f.menu == 1 {
            for user in loaded_options(&meta.people) {
                let login = text(user, "login").to_owned();
                let chosen = login == f.assignee;
                let value = login.clone();
                assignees.push((
                    format!("@{login}"),
                    chosen,
                    None,
                    std::rc::Rc::new(move |b: &mut Board| {
                        b.form.assignee = value.clone();
                        b.form.menu = 0
                    }),
                ))
            }
        }
        let mut projects: Vec<(String, bool, Option<u32>, Pick)> = vec![(
            "No project".into(),
            f.project.is_none(),
            None,
            std::rc::Rc::new(|b: &mut Board| {
                b.form.project = None;
                b.form.status = None;
                b.form.sprint = None;
                b.form.menu = 0
            }),
        )];
        if f.menu == 2 {
            for (i, p) in loaded_options(&meta.projects).iter().enumerate() {
                projects.push((
                    p.title.clone(),
                    f.project == Some(i),
                    None,
                    std::rc::Rc::new(move |b: &mut Board| {
                        if b.form.project != Some(i) {
                            b.form.project = Some(i);
                            b.form.status = if b.form.issue.is_some_and(|n| n > 0) {
                                loaded_options(&b.form.meta.projects)
                                    .get(i)
                                    .and_then(editors::workflow::review_index)
                            } else {
                                Some(0)
                            };
                            b.form.sprint = None;
                        }
                        b.form.menu = 0
                    }),
                ))
            }
        }
        let mut statuses: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        let mut sprints: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        if let Some(p) = project
            && matches!(f.menu, 3 | 4)
        {
            statuses.push((
                "No status".into(),
                f.status.is_none(),
                None,
                std::rc::Rc::new(|b: &mut Board| {
                    b.form.status = None;
                    b.form.menu = 0
                }),
            ));
            for (i, (_, name, color)) in p.statuses.iter().enumerate() {
                statuses.push((
                    name.clone(),
                    f.status == Some(i),
                    Some(editors::status_color(color)),
                    std::rc::Rc::new(move |b: &mut Board| {
                        b.form.status = Some(i);
                        b.form.menu = 0
                    }),
                ))
            }
            sprints.push((
                "No sprint".into(),
                f.sprint.is_none(),
                None,
                std::rc::Rc::new(|b: &mut Board| {
                    b.form.sprint = None;
                    b.form.menu = 0
                }),
            ));
            for (i, (_, title, current)) in p.sprints.iter().enumerate() {
                sprints.push((
                    if *current {
                        format!("{title} (current)")
                    } else {
                        title.clone()
                    },
                    f.sprint == Some(i),
                    None,
                    std::rc::Rc::new(move |b: &mut Board| {
                        b.form.sprint = Some(i);
                        b.form.menu = 0
                    }),
                ))
            }
        }
        let mut blockers: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        if f.menu == 5 {
            let found = if f.blocked_query.trim().is_empty() {
                loaded_options(&meta.issues)
            } else {
                loaded_options(&f.blocked_results)
            };
            let mut seen = HashSet::new();
            for issue in f.blocked.iter().chain(found) {
                if !seen.insert(text(issue, "id")) {
                    continue;
                }
                let issue = issue.clone();
                let chosen = f.blocked.iter().any(|b| b["id"] == issue["id"]);
                let title = editors::issue_label(&issue, &f.repo);
                blockers.push((
                    title,
                    chosen,
                    None,
                    // Several blockers: the list stays open.
                    std::rc::Rc::new(move |b: &mut Board| {
                        let list = &mut b.form.blocked;
                        if let Some(at) = list.iter().position(|x| x["id"] == issue["id"]) {
                            list.remove(at);
                        } else {
                            list.push(issue.clone())
                        }
                    }),
                ))
            }
        }
        let status_value = project
            .zip(f.status)
            .and_then(|(p, i)| p.statuses.get(i))
            .map(|s| s.1.clone());
        let sprint_value = project
            .zip(f.sprint)
            .and_then(|(p, i)| p.sprints.get(i))
            .map(|s| s.1.clone());
        let me = text(&self.data.viewer, "login");
        let mut reviewers: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        if f.menu == 6 {
            for user in loaded_options(&meta.people) {
                let login = text(user, "login").to_owned();
                if login == me {
                    continue;
                }
                let chosen = f.reviewers.contains(&login);
                reviewers.push((
                    format!("@{login}"),
                    chosen,
                    None,
                    // Several reviewers: the list stays open.
                    std::rc::Rc::new(move |b: &mut Board| {
                        let list = &mut b.form.reviewers;
                        if let Some(at) = list.iter().position(|x| *x == login) {
                            list.remove(at);
                        } else {
                            list.push(login.clone())
                        }
                    }),
                ))
            }
        }
        let reviewer_value = match f.reviewers.len() {
            0 => None,
            1 => Some(format!("@{}", f.reviewers[0])),
            n => Some(format!("{n} reviewers")),
        };
        let blocked_value = match f.blocked.len() {
            0 => None,
            1 => Some(editors::issue_label(&f.blocked[0], &f.repo)),
            n => Some(format!("{n} Issues")),
        };
        let planning = meta
            .planning
            .as_ref()
            .and_then(|result| result.as_ref().ok());
        let no_labels = planning.is_none_or(|v| nodes(&v["labels"]["nodes"]).is_empty());
        let mut labels: Vec<(String, bool, Option<u32>, Pick)> = vec![];
        let mut milestones: Vec<(String, bool, Option<u32>, Pick)> = vec![(
            "No milestone".into(),
            f.milestone.is_none(),
            None,
            std::rc::Rc::new(|b| {
                b.form.milestone = None;
                b.form.menu = 0;
            }),
        )];
        let mut milestone = None;
        if let Some(values) = planning {
            if f.menu == 7 {
                for l in nodes(&values["labels"]["nodes"]) {
                    let name = text(l, "name").to_owned();
                    let color = u32::from_str_radix(text(l, "color"), 16).ok();
                    labels.push((
                        name.clone(),
                        f.labels.contains(&name),
                        color,
                        std::rc::Rc::new(move |b| {
                            if let Some(at) = b.form.labels.iter().position(|v| v == &name) {
                                b.form.labels.remove(at);
                            } else {
                                b.form.labels.push(name.clone());
                            }
                        }),
                    ));
                }
                labels.sort_by_cached_key(|(name, ..)| name.to_lowercase());
            }
            for m in nodes(&values["milestones"]["nodes"]) {
                let Some(number) = m["number"].as_u64() else {
                    continue;
                };
                let title = text(m, "title").to_owned();
                let chosen = Some(number) == f.milestone;
                if chosen {
                    milestone = Some(title.clone());
                }
                milestones.push((
                    title,
                    chosen,
                    None,
                    std::rc::Rc::new(move |b| {
                        b.form.milestone = Some(number);
                        b.form.menu = 0;
                    }),
                ));
            }
        }
        let state = |empty| match &meta.planning {
            None => "Loading …",
            Some(Err(_)) => "Unavailable",
            Some(Ok(_)) => empty,
        };
        let label_names = (!f.labels.is_empty()).then(|| f.labels.join(", "));
        col()
            .flex_none()
            .gap(px(10.))
            .child(
                row()
                    .gap(px(GROUP_GAP))
                    .items_start()
                    .child(self.picker(
                        "Labels",
                        7,
                        label_names,
                        state(if no_labels { "No labels" } else { "None" }),
                        no_labels,
                        labels,
                        cx,
                    ))
                    .child(self.picker(
                        "Milestone",
                        8,
                        milestone,
                        state(if milestones.len() == 1 {
                            "No open milestones"
                        } else {
                            "None"
                        }),
                        milestones.len() == 1,
                        milestones,
                        cx,
                    )),
            )
            .child(
                row()
                    .gap(px(GROUP_GAP))
                    .items_start()
                    .child(self.picker(
                        "Project",
                        2,
                        project.map(|p| p.title.clone()),
                        placeholder(&meta.projects, "None"),
                        !matches!(meta.projects, Some(Ok(_))),
                        projects,
                        cx,
                    ))
                    .child(self.picker(
                        "Status",
                        3,
                        status_value,
                        "No status",
                        project.is_none_or(|p| p.statuses.is_empty()),
                        statuses,
                        cx,
                    ))
                    .child(self.picker(
                        "Sprint",
                        4,
                        sprint_value,
                        if project.is_some_and(|p| p.sprint_field.is_none()) {
                            "No sprint field"
                        } else {
                            "No sprint"
                        },
                        project.is_none_or(|p| p.sprints.is_empty()),
                        sprints,
                        cx,
                    )),
            )
            .when(pr, |el| {
                el.child(row().gap(px(GROUP_GAP)).items_start().child(self.picker(
                    "Reviewer",
                    6,
                    reviewer_value,
                    placeholder(&meta.people, "None"),
                    people_disabled,
                    reviewers,
                    cx,
                )))
            })
            .when(!pr, |el| {
                el.child(
                    row()
                        .gap(px(GROUP_GAP))
                        .items_start()
                        .child(self.picker(
                            "Assignee",
                            1,
                            (!f.assignee.is_empty()).then(|| format!("@{}", f.assignee)),
                            placeholder(&meta.people, "None"),
                            people_disabled,
                            assignees,
                            cx,
                        ))
                        .child(self.picker(
                            "Blocked by",
                            5,
                            blocked_value,
                            placeholder(&meta.issues, "Not blocked"),
                            issues_disabled,
                            blockers,
                            cx,
                        )),
                )
            })
    }
    fn compose_target(&self, cx: &mut Context<Self>) -> Div {
        let f = &self.form;
        let pr = f.issue.is_some();
        let choosing = pr && f.head.is_empty();
        let mut target = col().flex_none().gap(px(8.));
        if pr {
            target = target.child(
                row().gap(px(7.)).child(icon("repo", MUTED)).child(
                    label(f.repo.clone(), FG, 13.)
                        .font_weight(FontWeight::SEMIBOLD)
                        .min_w_0()
                        .truncate(),
                ),
            );
        }
        let branch = |name: &str, source: bool| {
            row()
                .min_w_0()
                .flex_1()
                .gap(px(7.))
                .h(px(INPUT_HEIGHT))
                .px(px(10.))
                .rounded(px(CARD_RADIUS))
                .border_1()
                .border_color(rgb(if source {
                    self.accent.base
                } else {
                    CONTROL_LINE
                }))
                .bg(rgb(if source { self.accent.dark } else { BG }))
                .child(icon(
                    "branch",
                    if source { self.accent.light } else { MUTED },
                ))
                .child(
                    label(name.to_owned(), FG, 13.)
                        .font_family("Geist Mono")
                        .min_w_0()
                        .truncate(),
                )
        };
        let mut route = row().gap(px(8.));
        if pr {
            route = route
                .child(branch(&f.base, false))
                .child(icon("arrow-left", self.accent.light));
        }
        if choosing || !pr {
            let value = if pr { &f.head } else { &f.repo };
            let loading = self.choices.names.is_empty() && self.choices.loading;
            let selector = select_box("selector", self.options_open, f.busy)
                .child(icon(if pr { "branch" } else { "repo" }, MUTED))
                .child(if loading && !cx.reduce_motion() {
                    div().child(motion::loading(bone(130., 10.)))
                } else if value.is_empty() {
                    label(
                        if pr {
                            "Choose branch …"
                        } else {
                            "Choose repository …"
                        },
                        DIM,
                        13.,
                    )
                } else {
                    label(value.clone(), FG, 13.).min_w_0().truncate()
                })
                .child(div().flex_1())
                .child(motion::dropdown(self.options_open))
                .on_click(cx.listener(|b, _, _, cx| {
                    if b.options_open {
                        b.options_open = false
                    } else if !b.form.busy && !b.just_closed("repo") {
                        b.options_open = true;
                        b.form.menu = 0
                    }
                    cx.notify()
                }));
            let mut field = col().flex_1().min_w_0().child(selector);
            if self.options_open {
                // A select: its list floats right under the field instead of pushing the fields down.
                let count = self.choices.names.len();
                let mut options = col();
                if count > 0 {
                    let selected = value.clone();
                    options = options.child(self.virtual_options(
                        "repositories",
                        count,
                        move |i, b| {
                            let name = b.choices.names.get(i).cloned().unwrap_or_default();
                            let chosen = name == selected;
                            (name, chosen, None, None)
                        },
                        std::rc::Rc::new(move |i, b, cx| {
                            let Some(name) = b.choices.names.get(i).cloned() else {
                                return;
                            };
                            if pr && b.form.head.is_empty() {
                                b.form.head = name;
                                b.autofocus = Some(Field::Title);
                            } else if !pr && b.form.repo != name {
                                b.form.repo = name;
                                b.load_issue_meta(cx);
                            }
                            b.options_open = false;
                            cx.notify();
                        }),
                        cx,
                    ));
                }
                if let Some(error) = self.choices.error {
                    options = options.child(retry_row("choices-retry", error, cx, |b, cx| {
                        b.next_choices(cx);
                        cx.notify();
                    }));
                } else if self.choices.loading || count == 0 {
                    let message = if self.choices.loading {
                        "Loading …"
                    } else if pr {
                        "No other branches available."
                    } else {
                        "No repositories available."
                    };
                    options = options.child(label(message, MUTED, 13.).p(px(10.)));
                }
                field = field.child(floating(
                    select_list("repo-list", if pr { 300. } else { 460. })
                        .child(options)
                        .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                            if b.options_open {
                                b.options_open = false;
                                b.note_closed("repo".into());
                                cx.notify()
                            }
                        })),
                ))
            }
            route = route.child(field);
        } else {
            route = route.child(branch(&f.head, true));
        }
        target = target.child(route);
        if let Some(n) = f.issue.filter(|n| *n != 0) {
            target = target.child(
                row()
                    .gap(px(6.))
                    .child(icon("issue", MUTED))
                    .child(label(
                        format!("Closes #{n} on merge"),
                        self.accent.light,
                        12.,
                    ))
                    .child(
                        label(f.issue_title.clone(), MUTED, 12.)
                            .min_w_0()
                            .truncate(),
                    ),
            );
        }
        target
    }

    fn compose_editor(&self, cx: &mut Context<Self>) -> Div {
        use gpui::{Animation, AnimationExt, linear_color_stop, linear_gradient};
        let f = &self.form;
        let accent = self.accent;
        let animate = f.generating && !cx.reduce_motion();
        let sparkle = icon("spark", accent.light);
        let sparkle = if animate {
            sparkle
                .with_animation(
                    "generate-spark",
                    Animation::new(std::time::Duration::from_millis(1200))
                        .repeat_synced()
                        .with_max_fps(30.),
                    |el, t| {
                        el.with_transformation(gpui::Transformation::rotate(gpui::radians(
                            t * std::f32::consts::TAU,
                        )))
                    },
                )
                .into_any_element()
        } else {
            sparkle.into_any_element()
        };
        let generate = row()
            .id("generate")
            .relative()
            .gap(px(6.))
            .h(px(BUTTON_HEIGHT))
            .rounded(px(BUTTON_RADIUS))
            .px(px(9.))
            .overflow_hidden()
            .bg(rgb(accent.dark))
            .when(animate, |el| {
                el.child(
                    div().absolute().h_full().w(px(90.)).with_animation(
                        "generate-glint",
                        Animation::new(std::time::Duration::from_millis(1450))
                            .repeat_synced()
                            .with_max_fps(30.),
                        move |el, t| {
                            el.left(px(-90. + t * 270.)).bg(linear_gradient(
                                100.,
                                linear_color_stop(tinted(accent.light, 0), 0.),
                                linear_color_stop(tinted(accent.light, 40), 1.),
                            ))
                        },
                    ),
                )
            })
            .child(sparkle)
            .child(
                label(
                    if f.generating {
                        "Generating…"
                    } else {
                        "Generate description"
                    },
                    accent.light,
                    12.,
                )
                .font_weight(FontWeight::MEDIUM),
            )
            .when(!f.busy, |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(motion::blend(accent.dark, accent.light, 0.12)))
                    .on_click(cx.listener(|b, _, _, cx| b.generate(cx)))
            })
            .when(f.busy && !f.generating, |el| el.opacity(0.5));
        col()
            .flex_none()
            .gap(px(8.))
            .child(div().text_size(px(16.)).child(self.input(Field::Title)))
            .child(
                row()
                    .justify_between()
                    .child(label("Description", FG, 13.).font_weight(FontWeight::SEMIBOLD))
                    .child(generate),
            )
            .child(div().text_size(px(TITLE)).child(self.input(Field::Body)))
    }

    fn compose_footer(&self, title: &'static str, cx: &mut Context<Self>) -> Div {
        let f = &self.form;
        let pr = f.issue.is_some();
        let disabled =
            f.busy || f.repo.is_empty() || (pr && f.base.is_empty()) || f.title.trim().is_empty();
        let (active, changed) = if pr {
            (f.draft, f.draft_changed)
        } else {
            (self.create_more, self.create_more_changed)
        };
        let toggle = row()
            .id(if pr { "draft" } else { "create-more" })
            .gap(px(8.))
            .child(motion::toggle(
                active,
                if cx.reduce_motion() { None } else { changed },
                self.accent,
            ))
            .child(label(if pr { "As draft" } else { "Create more" }, FG, 13.))
            .when(!f.busy, |el| {
                el.cursor_pointer()
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let now = Some(std::time::Instant::now());
                        if pr {
                            b.form.draft = !b.form.draft;
                            b.form.draft_changed = now;
                        } else {
                            b.create_more = !b.create_more;
                            b.create_more_changed = now;
                        }
                        cx.notify()
                    }))
            });
        let submit_label = if f.busy && !f.generating {
            "Creating…"
        } else if pr && f.draft {
            "Create draft pull request"
        } else {
            title
        };
        let action = submit(submit_label, self.accent, disabled)
            .id("submit")
            .when(!disabled, |el| {
                el.on_click(cx.listener(|b, _, _, cx| b.submit(cx)))
            });
        dialog_footer()
            .px(px(20.))
            .py(px(14.))
            .justify_between()
            .child(toggle)
            .child(action)
    }

    pub(crate) fn compose(&self, cx: &mut Context<Self>) -> Div {
        let f = &self.form;
        let pr = f.issue.is_some();
        let choosing = pr && f.head.is_empty();
        let title = if choosing {
            "Choose branch"
        } else if pr {
            "Create pull request"
        } else {
            "Create issue"
        };
        let header = row()
            .flex_none()
            .px(px(20.))
            .h(px(54.))
            .gap(px(9.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(icon(if pr { "pr" } else { "issue" }, self.accent.light))
            .child(heading(title))
            .child(div().flex_1())
            .child(
                dismiss()
                    .id("dismiss")
                    .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
            );
        let mut body = col()
            .flex_none()
            .p(px(20.))
            .gap(px(16.))
            .child(self.compose_target(cx));
        if !choosing {
            body = body.child(self.compose_editor(cx));
            if !f.repo.is_empty() {
                let meta = col()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt(px(12.))
                    .gap(px(8.))
                    .child(label("Details", FG, 13.).font_weight(FontWeight::SEMIBOLD))
                    .child(self.issue_fields(pr, cx));
                body = body.child(if cx.reduce_motion() {
                    meta.into_any_element()
                } else {
                    motion::reveal(meta).into_any_element()
                });
            }
        }
        let panel = dialog_card()
            .p_0()
            .gap_0()
            .w(px(640.))
            .max_h_full()
            .child(header)
            .child(
                col()
                    .min_h_0()
                    .id("compose-fields")
                    .overflow_y_scroll()
                    .child(body),
            )
            .when_some(self.panel_error, |el, e| {
                el.child(
                    div()
                        .flex_none()
                        .px(px(20.))
                        .pb(px(10.))
                        .child(error_notice(e)),
                )
            })
            .when_some(
                f.created_issue.filter(|_| {
                    self.panel_error.is_none() && f.title.is_empty() && f.body.is_empty()
                }),
                |el, n| {
                    el.child(
                        div()
                            .flex_none()
                            .px(px(20.))
                            .pb(px(10.))
                            .child(success_notice(format!("Created issue #{n}"))),
                    )
                },
            )
            .when(!choosing, |el| el.child(self.compose_footer(title, cx)));
        centered_dialog(panel, cx)
    }
}
