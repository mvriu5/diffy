use super::*;
use gpui::{Animation, AnimationExt};

fn status_dot(color: u32, sample: usize, animate: bool) -> Div {
    let mut slot = row().size(px(14.)).relative().justify_center().flex_none();
    if animate {
        slot = slot.child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(rgb(color))
                .with_animation(
                    ("docker-sample", sample),
                    Animation::new(Duration::from_millis(950)),
                    |el, t| el.opacity(0.30 * (1. - t).powi(2)),
                ),
        );
    }
    slot.child(dot(color))
}

fn power_icon(verb: &str) -> gpui::Svg {
    match verb {
        "start"=>icon("resume-agent",GREEN),
        "restart"=>icon("refresh",FG),
        _=>svg().size(px(16.)).text_color(rgb(RED)).data(br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="3" y="3" width="10" height="10" rx="2"/></svg>"#),
    }
}

fn project_title(project: &str) -> String {
    if project.is_empty() {
        return "Standalone".into();
    }
    if project.eq_ignore_ascii_case("codezero") {
        return "Code Zero".into();
    }
    project
        .split(['-', '_'])
        .filter_map(|word| {
            let mut chars = word.chars();
            Some(format!(
                "{}{}",
                chars.next()?.to_uppercase(),
                chars.as_str()
            ))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn path_key(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_end_matches('/');
    if let Some(tail) = path
        .strip_prefix("/mnt/")
        .filter(|s| s.as_bytes().get(1) == Some(&b'/') && s.as_bytes()[0].is_ascii_alphabetic())
    {
        return format!("{}:{}", &tail[..1], &tail[1..]).to_lowercase();
    }
    if path.as_bytes().get(1) == Some(&b':') {
        path.to_lowercase()
    } else {
        path.to_owned()
    }
}

fn matches_folder(folder: &str, root: &str) -> bool {
    !root.is_empty()
        && folder
            .strip_prefix(root)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

fn information(key: &'static str, value: &str) -> Div {
    row()
        .items_start()
        .gap(px(12.))
        .child(label(key, MUTED, 12.).w(px(100.)).flex_none())
        .child(
            label(value.to_owned(), FG, 12.)
                .flex_1()
                .min_w_0()
                .whitespace_normal(),
        )
}

fn output(text: &str) -> Div {
    col().gap(px(6.)).child(label("Output", MUTED, 12.)).child(
        div()
            .id("docker-output")
            .max_h(px(320.))
            .overflow_scroll()
            .p(px(12.))
            .rounded(px(7.))
            .bg(rgb(BG))
            .child(
                label(
                    if text.trim().is_empty() {
                        "No output yet".to_owned()
                    } else {
                        text.to_owned()
                    },
                    FG,
                    12.,
                )
                .font_family("Geist Mono")
                .line_height(px(19.)),
            ),
    )
}

fn summary(label_text: &str, value: impl ToString, color: u32) -> Div {
    col()
        .flex_1()
        .min_w_0()
        .gap(px(6.))
        .child(label(label_text.to_owned(), MUTED, 12.).truncate())
        .child(
            label(value.to_string(), color, 20.)
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
}

impl Board {
    pub(crate) fn docker_confirm(&self, cx: &mut Context<Self>) -> Div {
        let Some(Operation {
            action,
            target,
            engine,
            ..
        }) = &self.docker.pending
        else {
            return div();
        };
        let mut confirm = button_base().child(action.title()).id("confirm-docker");
        confirm = if action.destructive() {
            confirm
                .bg(rgb(0x962d30))
                .text_color(gpui::rgb(0xffffff))
                .hover(|el| el.bg(rgb(0xb13734)))
        } else {
            primary(self.accent, confirm)
        };
        let panel = dialog_card()
            .w(px(460.))
            .child(heading(action.title()))
            .child(label(target.clone(), FG, 14.).whitespace_normal())
            .child(label(action.warning(), MUTED, 13.).whitespace_normal())
            .child(label(format!("Engine · {}", engine.name()), MUTED, 12.))
            .child(
                row()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        ghost()
                            .id("cancel-docker")
                            .child("Cancel")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(confirm.on_click(cx.listener(|b, _, _, cx| b.execute_docker(cx)))),
            );
        centered_dialog(panel, cx)
    }

    fn docker_action(
        &self,
        action: Action,
        target: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let target = target.to_owned();
        button(action.title())
            .id(action.title())
            .when(action.destructive(), |el| el.text_color(rgb(RED)))
            .when(self.docker.busy.is_some(), |el| {
                el.opacity(0.45).cursor_default()
            })
            .when(self.docker.busy.is_none(), |el| {
                el.on_click(cx.listener(move |b, _, _, cx| {
                    b.ask_docker(action.clone(), target.clone(), cx);
                }))
            })
    }

    fn docker_project(&self, item: &V, cx: &mut Context<Self>) -> Div {
        let folder = text(item, "Folder");
        let project = text(item, "Project");
        let mut view = col().gap(px(6.));
        if !project.is_empty() {
            view = view.child(information("Compose", project));
        }
        if !folder.is_empty() {
            view = view.child(information("Folder", folder));
            let folder = path_key(folder);
            let repo = self
                .chat
                .local_projects()
                .filter_map(|(name, path)| {
                    let key = path_key(&path.to_string_lossy());
                    matches_folder(&folder, &key).then_some((key.len(), name))
                })
                .max_by_key(|(len, _)| *len);
            if let Some((_, name)) = repo {
                view = view.child(
                    row()
                        .gap(px(12.))
                        .child(label("Repository", MUTED, 12.).w(px(100.)))
                        .child(self.repo_link(name, self.accent.light, 13., cx)),
                );
            }
        }
        view
    }

    fn docker_row(
        &self,
        key: String,
        title: &str,
        subtitle: &str,
        metric: String,
        color: u32,
        cx: &mut Context<Self>,
    ) -> Div {
        let progress = self
            .docker
            .busy
            .as_ref()
            .and_then(|op| op.container_status(&key));
        let open = self.docker.expanded == key;
        let line_id = gpui::SharedString::from(format!("docker-line-{key}"));
        let mut header = row()
            .id(gpui::SharedString::from(format!("docker-row-{key}")))
            .h(px(60.))
            .px(px(14.))
            .gap(px(10.))
            .cursor_pointer()
            .when(self.docker.tab != Tab::Containers, |el| {
                el.child(motion::chevron(open, MUTED))
            })
            .child(status_dot(
                color,
                self.docker.sample,
                self.docker.tab == Tab::Containers && color == GREEN && !cx.reduce_motion(),
            ))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        label(title.to_owned(), FG, 14.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(label(subtitle.to_owned(), MUTED, 12.).truncate()),
            )
            .child(
                label(
                    progress.map(str::to_owned).unwrap_or(metric),
                    if progress.is_some() {
                        self.accent.light
                    } else {
                        MUTED
                    },
                    12.,
                )
                .max_w(gpui::relative(0.45))
                .truncate(),
            );
        if self.docker.busy.is_none() {
            header = header.on_click(cx.listener(move |b, _, _, cx| {
                b.docker.expanded = if open { String::new() } else { key.clone() };
                b.docker.detail = None;
                b.docker.directory.clear();
                b.docker.output = None;
                b.refresh_logs(cx);
                cx.notify()
            }));
        }
        let mut line = row()
            .relative()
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
            .on_mouse_move(cx.listener(|_, _, _, cx| cx.notify()))
            .pr(px(10.))
            .gap(px(6.))
            .child(header.flex_1().min_w_0());
        if self.docker.tab == Tab::Containers
            && let Some(data) = &self.docker.current().snapshot
            && let Some(item) = data.items.iter().find(|item| text(item, "Names") == title)
        {
            if running(item) {
                let target = title.to_owned();
                let action = Action::Containers("restart", vec![text(item, "ID").to_string()]);
                line = line.child(
                    ghost()
                        .size(px(BUTTON_HEIGHT))
                        .px_0()
                        .id("restart-container")
                        .child(power_icon("restart"))
                        .side_tip(format!("restart-{}", text(item, "ID")), self, cx, || {
                            tooltip_label("Restart", FG)
                        })
                        .when(self.docker.busy.is_some(), |el| {
                            el.opacity(0.5).cursor_default()
                        })
                        .when(self.docker.busy.is_none(), |el| {
                            el.on_click(cx.listener(move |b, _, _, cx| {
                                b.ask_docker(action.clone(), target.clone(), cx)
                            }))
                        }),
                );
            }
            line = line.pl(px(5.)).child(self.power_buttons(
                &[item],
                title,
                &format!("item-{}", text(item, "ID")),
                cx,
            ));
        }
        col()
            .flex_none()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(line.id(line_id).on_hover(|_, w, _| w.refresh()))
    }

    fn power_buttons(&self, items: &[&V], title: &str, key: &str, cx: &mut Context<Self>) -> Div {
        let single = key.starts_with("item-");
        let mut buttons = row().gap(px(5.)).flex_none();
        for (verb, label) in [
            ("start", if single { "Start" } else { "Start all" }),
            ("stop", if single { "Stop" } else { "Stop all" }),
        ] {
            let ids: Vec<_> = items
                .iter()
                .filter(|item| {
                    if verb == "start" {
                        matches!(text(item, "State"), "exited" | "created")
                    } else {
                        running(item)
                    }
                })
                .map(|item| text(item, "ID").to_string())
                .collect();
            if ids.is_empty() {
                continue;
            }
            let target = if single {
                title.to_owned()
            } else {
                format!("{title} · {} containers", ids.len())
            };
            let progress = self
                .docker
                .busy
                .as_ref()
                .and_then(|op| op.group_status(key, verb));
            let group = (!single).then(|| key.to_owned());
            let action = Action::Containers(verb, ids);
            let control = if single {
                ghost()
                    .size(px(BUTTON_HEIGHT))
                    .px_0()
                    .child(power_icon(verb))
            } else {
                button_base()
                    .w(px(108.))
                    .when_some(progress, |el, status| {
                        el.child(Refresh::loading(14.)).child(status)
                    })
                    .when(progress.is_none(), |el| {
                        el.child(power_icon(verb))
                            .child(label)
                            .hover(|s| s.bg(rgb(HOVER)))
                    })
            };
            buttons = buttons.child(
                control
                    .id(gpui::SharedString::from(format!("{key}-{verb}")))
                    .when(single, |el| {
                        el.side_tip(format!("power-{key}-{verb}"), self, cx, || {
                            tooltip_label(label, FG)
                        })
                    })
                    .text_color(rgb(if verb == "start" { GREEN } else { RED }))
                    .when(self.docker.busy.is_some(), |el| {
                        el.tab_stop(false)
                            .cursor_default()
                            .when(progress.is_none(), |el| el.opacity(0.5))
                    })
                    .when(self.docker.busy.is_none(), |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            b.ask_docker(action.clone(), target.clone(), cx);
                            if single {
                                b.execute_docker(cx);
                            } else if let Some(op) = b.docker.pending.as_mut() {
                                op.group = group.clone();
                            }
                        }))
                    }),
            );
        }
        buttons
    }

    fn docker_items(&self, data: &Snapshot, cx: &mut Context<Self>) -> Div {
        let d = &self.docker;
        let mut list = card();
        let needle = d.filter.trim().to_lowercase();
        let mut count = 0;
        let detail = || col().p(px(14.)).gap(px(9.)).bg(rgb(SURFACE));
        let controls = || row().gap(px(6.)).flex_wrap();
        if d.tab == Tab::Containers {
            let all = data.items.iter().collect::<Vec<_>>();
            if !all.is_empty() {
                list = list.child(
                    row()
                        .p(px(12.))
                        .gap(px(8.))
                        .child(heading("All containers").flex_1())
                        .child(self.power_buttons(&all, "All containers", "global", cx)),
                );
            }
            let mut buckets = groups(&data.items);
            let standalone: Vec<_> = data
                .items
                .iter()
                .filter(|v| text(v, "Project").is_empty())
                .collect();
            if !standalone.is_empty() {
                buckets.insert("", standalone);
            }
            for (project, items) in buckets {
                let title = project_title(project);
                let full = title.to_lowercase().contains(&needle);
                if !full && !items.iter().any(|v| includes(v, &needle)) {
                    continue;
                }
                let folded = d.folded.contains(project);
                let project_key = project.to_owned();
                let active = items.iter().filter(|v| running(v)).count();
                count += 1;
                let group = row()
                    .bg(rgb(SURFACE))
                    .border_y_1()
                    .border_color(rgb(LINE))
                    .px(px(12.))
                    .gap(px(8.))
                    .h(px(48.))
                    .child(
                        row()
                            .id(gpui::SharedString::from(format!("fold-{project}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap(px(8.))
                            .cursor_pointer()
                            .child(motion::chevron(!folded, MUTED))
                            .child(
                                label(title.clone(), FG, 14.)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(label(
                                format!("{active}/{} running", items.len()),
                                MUTED,
                                12.,
                            ))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                toggle(&mut b.docker.folded, &project_key);
                                cx.notify();
                            })),
                    )
                    .child(self.power_buttons(&items, &title, &format!("group-{project}"), cx));
                list = list.child(group);
                if folded {
                    continue;
                }
                for item in items {
                    if !full && !includes(item, &needle) {
                        continue;
                    }
                    let id = text(item, "ID");
                    let name = text(item, "Names");
                    let active = running(item);
                    let stat = data.stats.get(name);
                    let metric = stat.map_or_else(
                        || text(item, "Status").to_string(),
                        |s| {
                            format!(
                                "CPU {}   ·   RAM {}",
                                text(s, "CPUPerc"),
                                text(s, "MemUsage")
                                    .split('/')
                                    .next()
                                    .unwrap_or_default()
                                    .trim()
                            )
                        },
                    );
                    let mut subtitle = text(item, "Image").to_owned();
                    if stat.is_some() {
                        subtitle.push_str("   ·   ");
                        subtitle.push_str(text(item, "Status"));
                    }
                    let entry = self.docker_row(
                        id.into(),
                        name,
                        &subtitle,
                        metric,
                        if active { GREEN } else { DIM },
                        cx,
                    );
                    list = list.child(entry);
                }
            }
        } else {
            for item in &data.items {
                if !includes(item, &needle) {
                    continue;
                }
                count += 1;
                let id = text(item, "ID");
                let entry = match d.tab {
                    Tab::Images => {
                        let name = image_ref(item);
                        let key = format!("{name}@{id}");
                        let mut entry = self.docker_row(
                            key.clone(),
                            &name,
                            text(item, "CreatedSince"),
                            text(item, "Size").into(),
                            self.accent.light,
                            cx,
                        );
                        if d.expanded == key {
                            let mut buttons = controls().child(self.docker_action(
                                Action::Inspect(Tab::Images, id.into()),
                                &name,
                                cx,
                            ));
                            if name != id {
                                buttons = buttons.child(self.docker_action(
                                    Action::Pull(name.clone()),
                                    &name,
                                    cx,
                                ));
                            }
                            buttons = buttons.child(self.docker_action(
                                Action::RemoveImage(name.clone()),
                                &name,
                                cx,
                            ));
                            let mut body = detail()
                                .child(information("Image ID", id))
                                .child(information("Created", text(item, "CreatedAt")))
                                .child(information("Digest", text(item, "Digest")))
                                .child(buttons);
                            if let Some(s) = &d.output {
                                body = body.child(output(s));
                            }
                            entry = entry.child(body);
                        }
                        entry
                    }
                    Tab::Volumes => {
                        let name = text(item, "Name");
                        let mounts = data.mounts.get(name);
                        let mut entry = self.docker_row(
                            name.into(),
                            name,
                            &format!(
                                "{}   ·   {} references",
                                text(item, "Driver"),
                                item["Links"]
                                    .as_str()
                                    .map(String::from)
                                    .unwrap_or_else(|| item["Links"].to_string())
                            ),
                            text(item, "Size").into(),
                            if mounts.is_some() { GREEN } else { DIM },
                            cx,
                        );
                        if d.expanded == name {
                            let mut body = detail()
                                .child(information("Mount point", text(item, "Mountpoint")));
                            if let Some(mounts) = mounts {
                                for mount in mounts {
                                    body = body.child(information("Container", mount));
                                }
                            }
                            let mut buttons = controls()
                                .child(self.docker_action(
                                    Action::Inspect(Tab::Volumes, name.into()),
                                    name,
                                    cx,
                                ))
                                .child(self.docker_action(Action::Browse(name.into()), name, cx));
                            let volume = name.to_owned();
                            buttons = buttons.child(
                                button("Export TAR…").id("export-tar").on_click(cx.listener(
                                    move |b, _, _, cx| b.export_hatch(volume.clone(), cx),
                                )),
                            );
                            if mounts.is_none() && (item["Links"] == "0" || item["Links"] == 0) {
                                buttons = buttons.child(self.docker_action(
                                    Action::RemoveVolume(name.into()),
                                    name,
                                    cx,
                                ));
                            } else {
                                buttons = buttons.child(
                                    label(
                                        "In use · remove attached containers before deleting",
                                        MUTED,
                                        12.,
                                    )
                                    .whitespace_normal(),
                                );
                            }
                            body = body.child(buttons);
                            if let Some(s) = &d.output {
                                body = body.child(output(s));
                            }
                            entry = entry.child(body);
                        }
                        entry
                    }
                    Tab::Containers | Tab::Tools => unreachable!(),
                };
                list = list.child(entry);
            }
        }
        if count == 0 {
            list = list.child(
                col()
                    .items_center()
                    .py(px(24.))
                    .gap(px(6.))
                    .child(motion::emblem(
                        if needle.is_empty() {
                            "package"
                        } else {
                            "search"
                        },
                        self.accent,
                    ))
                    .child(label(
                        if needle.is_empty() {
                            "No resources in this view."
                        } else {
                            "No matching resources."
                        },
                        MUTED,
                        14.,
                    )),
            );
        }
        list
    }

    fn hatch_tools(&self, data: &Snapshot, cx: &mut Context<Self>) -> Div {
        let d = &self.docker;
        let controls = || row().flex_wrap().gap(px(7.));
        let section = |title: &'static str| card().p(px(16.)).gap(px(10.)).child(heading(title));
        let action = |work: Work, target: &str, cx: &mut Context<Self>| {
            self.docker_action(Action::Work(work), target, cx)
        };
        let mut compose = controls();
        for (op, title) in [("up", "Up…"), ("rebuild", "Rebuild…"), ("down", "Down…")] {
            compose = compose.child(
                button(title)
                    .id(op)
                    .when(op == "down", |el| el.text_color(rgb(RED)))
                    .on_click(cx.listener(move |b, _, _, cx| b.choose_hatch_file(op, cx))),
            );
        }
        let mut services =
            section("Services").child(label(data.services.clone(), MUTED, 13.).whitespace_normal());
        #[cfg(windows)]
        if !engine::direct_core() {
            let mut bar = controls();
            for op in ["start", "stop", "restart"] {
                bar = bar.child(action(Work::Service(op), "Hatch for Windows", cx));
            }
            services = services.child(bar);
        }
        let mut builder = controls();
        for op in ["start", "stop", "restart"] {
            builder = builder.child(action(Work::Builder(op), "Hatch BuildKit", cx));
        }
        services = services.child(builder);
        let name = d.resource.trim();
        let mut networks =
            section("Networks and volume import")
                .child(self.input(Field::HatchName))
                .child(
                    controls()
                        .child(action(Work::Create(name.into()), name, cx))
                        .child(button("Import TAR…").id("import-tar").on_click(
                            cx.listener(|b, _, _, cx| b.choose_hatch_file("import", cx)),
                        )),
                );
        for net in &data.items {
            let n = text(net, "Name");
            let mut line = controls()
                .id(gpui::SharedString::from(format!("network-{n}")))
                .child(label(n.to_owned(), FG, 13.).flex_1().truncate())
                .child(action(Work::NetworkInfo(n.into()), n, cx));
            if tools::custom(n) && !text(net, "Labels").contains("default-network=true") {
                line = line.child(action(Work::Remove(n.into()), n, cx));
            }
            networks = networks.child(line);
        }
        let help = label(
            "Select a Compose file for each action. Start BuildKit before rebuilding.",
            MUTED,
            13.,
        )
        .whitespace_normal();
        let storage = controls()
            .child(action(Work::Usage, "Hatch", cx))
            .child(action(Work::CleanImages, "Hatch images", cx))
            .child(action(Work::CleanCache, "Hatch BuildKit", cx));
        let mut page = col()
            .gap(px(14.))
            .child(section("Compose").child(help).child(compose))
            .child(services)
            .child(networks)
            .child(section("Storage").child(storage));
        if let Some(s) = &d.output {
            page = page.child(output(s));
        }
        if !d.builds.is_empty() {
            page = page.child(
                section("Builds this session").child(
                    div()
                        .id("build-history")
                        .max_h(px(300.))
                        .overflow_scroll()
                        .child(
                            label(d.builds.join("\n\n"), FG, 12.)
                                .font_family("Geist Mono")
                                .whitespace_normal(),
                        ),
                ),
            );
        }
        page
    }

    pub(crate) fn docker_page(&self, cx: &mut Context<Self>) -> Div {
        let d = &self.docker;
        if !d.hatch_present || engine::binary().is_none() {
            return div()
                .w_full()
                .min_h(px(240.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    submit("Get Hatch on GitHub ↗", self.accent, false)
                        .id("get-hatch")
                        .h(px(38.))
                        .px(px(20.))
                        .on_click(|_, _, cx| cx.open_url("https://github.com/mvriu5/hatch")),
                );
        }
        let mut page = col().gap(px(16.));
        let loading = d.current().loading && d.current().snapshot.is_none();
        let header = row()
            .flex_wrap()
            .gap(px(10.))
            .child(heading("Hatch"))
            .child(div().flex_1())
            .child(
                ghost()
                    .id("docker-refresh")
                    .w(px(BUTTON_HEIGHT))
                    .px_0()
                    .justify_center()
                    .child(Refresh::new(loading))
                    .side_tip("docker-refresh", self, cx, || tooltip_label("Refresh", FG))
                    .on_click(cx.listener(|b, _, _, cx| b.refresh_docker(cx))),
            );
        page = page.child(header);
        let mut tabs = row().flex_wrap().gap(px(5.));
        for (tab, name) in [
            (Tab::Containers, "Containers"),
            (Tab::Images, "Images"),
            (Tab::Volumes, "Volumes"),
            (Tab::Tools, "Tools"),
        ] {
            tabs = tabs.child(
                page_filter(name, tab == d.tab, self.accent)
                    .id(name)
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if b.docker.tab != tab {
                            b.change_docker(tab, cx);
                        }
                    })),
            );
        }
        page = page.child(tabs);
        if let Some(e) = &d.current().error {
            let retry = pending_button("Retry", d.current().loading)
                .id("docker-retry")
                .when(!d.current().loading, |el| {
                    el.on_click(cx.listener(|b, _, _, cx| b.refresh_docker(cx)))
                });
            return page.child(
                card()
                    .p(px(18.))
                    .gap(px(12.))
                    .child(
                        row()
                            .gap(px(10.))
                            .child(sidebar_icon("docker", MUTED))
                            .child(heading("Hatch unavailable"))
                            .child(div().flex_1())
                            .child(retry),
                    )
                    .child(error_notice(e.clone()))
                    .child(
                        label(
                            format!(
                                "Check your Hatch installation and restart {}.",
                                d.engine.name()
                            ),
                            MUTED,
                            13.,
                        )
                        .whitespace_normal(),
                    ),
            );
        }
        if let Some(op) = &d.busy
            && op.power().is_none()
        {
            page = page.child(motion::activity(op.action.title()));
        }
        if let Some(s) = &d.notice {
            page = page.child(match s {
                Ok(msg) => success_notice(msg.clone()),
                Err(msg) => error_notice(msg.clone()),
            });
        }
        let Some(data) = &d.current().snapshot else {
            return page.when(d.current().loading, |el| {
                el.child(motion::loading(docker_skeleton(d.tab)))
            });
        };
        if let Some(e) = &data.warning {
            page = page.child(label(e.clone(), GOLD, 12.).whitespace_normal());
        }
        if d.tab == Tab::Tools {
            return page.child(self.hatch_tools(data, cx));
        }
        if d.tab == Tab::Containers {
            let active = data.items.iter().filter(|v| running(v)).count();
            let summary_card = card()
                .p(px(14.))
                .gap(px(12.))
                .child(
                    row()
                        .gap(px(12.))
                        .child(summary("Containers", data.items.len(), FG))
                        .child(summary("Running", active, GREEN))
                        .child(summary("Inactive", data.items.len() - active, MUTED))
                        .child(
                            label(data.engine.name().to_owned(), MUTED, 12.)
                                .max_w(gpui::relative(0.3))
                                .truncate(),
                        ),
                )
                .when(!data.items.is_empty(), |el| {
                    el.child(motion::running_bar(active, data.items.len()))
                })
                .children(
                    d.history
                        .charts(None, self.accent.light, cx.reduce_motion()),
                );
            page = page.child(summary_card);
        }
        page = page.child(self.input(Field::DockerFilter));
        if d.tab == Tab::Images {
            page = page.child(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.input(Field::DockerImage)),
                    )
                    .child(
                        submit("Pull", self.accent, false)
                            .id("docker-pull")
                            .on_click(cx.listener(|b, _, _, cx| {
                                let name = b.docker.image.trim().to_owned();
                                if valid_image(&name) {
                                    b.ask_docker(Action::Pull(name.clone()), name, cx)
                                } else {
                                    b.docker.notice = Some(Err(
                                        "Enter an image name and optional tag first.".into(),
                                    ));
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        button("Build…")
                            .id("docker-build")
                            .on_click(cx.listener(|b, _, _, cx| b.choose_build(cx))),
                    ),
            );
        }
        page.child(self.docker_items(data, cx))
    }
}

#[test]
fn repository_matching_respects_directory_boundaries() {
    let path = path_key(r"C:\Projects\App");
    assert!(matches_folder(
        &path_key("/mnt/c/projects/app/compose"),
        &path
    ));
    assert!(!matches_folder(&path_key("/mnt/c/projects/app-2"), &path));
    assert!(includes(
        &json!({"Repository":"demo","Tag":"v1"}),
        "demo:v1"
    ));
}

fn includes(item: &V, needle: &str) -> bool {
    needle.is_empty()
        || (item["Repository"].is_string() && image_ref(item).to_lowercase().contains(needle))
        || [
            "Names",
            "Name",
            "Image",
            "Project",
            "Service",
            "Repository",
            "Tag",
            "ID",
            "State",
            "Ports",
            "Folder",
        ]
        .iter()
        .any(|key| text(item, key).to_lowercase().contains(needle))
}

struct ResizeContainer;

impl gpui::Render for ResizeContainer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn panel_width(width: f32, requested: Option<f32>) -> f32 {
    let max = if width < 850. {
        width.max(0.)
    } else {
        width - 480.
    };
    requested
        .unwrap_or((width * 0.4).clamp(420., 620.))
        .clamp(320_f32.min(max), max)
}

#[test]
fn container_panel_fits_and_leaves_space_for_the_list() {
    assert_eq!(panel_width(280., None), 280.);
    assert_eq!(panel_width(900., Some(700.)), 420.);
    assert_eq!(panel_width(1400., Some(580.)), 580.);
    assert_eq!(panel_width(1400., Some(50.)), 320.);
}

fn docker_skeleton(tab: Tab) -> Div {
    let mut page = col().gap(px(16.));
    if tab == Tab::Containers {
        page = page.child(card().p(px(16.)).child(row().children((0..3).map(|_| {
            col()
                .flex_1()
                .gap(px(10.))
                .child(bone(64., 12.))
                .child(bone(38., 22.))
        }))));
    }
    let mut list = card();
    for i in 0..8 {
        if tab == Tab::Containers && matches!(i, 0 | 4) {
            list = list.child(
                row()
                    .h(px(48.))
                    .px(px(14.))
                    .bg(rgb(SURFACE))
                    .child(bone(140., 14.)),
            );
        }
        list = list.child(
            row()
                .h(px(60.))
                .px(px(14.))
                .gap(px(12.))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(bone(9., 9.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(7.))
                        .child(bone([134., 98., 160.][i % 3], 13.).max_w_full())
                        .child(bone(218., 11.).max_w_full()),
                )
                .child(bone(90., 12.))
                .child(bone(54., 26.)),
        );
    }
    page.child(bone(0., BUTTON_HEIGHT).w_full()).child(list)
}

impl Board {
    fn hatch_detail(&self, detail: &ContainerDetail, cx: &mut Context<Self>) -> Div {
        let Some(dir) = &detail.directory else {
            return output(&detail.content);
        };
        let base = dir.trim_end_matches('/');
        let mut entries = col().gap(px(4.));
        let folder = |index: usize, title: &str, path: String, cx: &mut Context<Self>| {
            let id = detail.id.clone();
            button(title.to_owned())
                .id(("hatch-folder", index))
                .on_click(cx.listener(move |b, _, _, cx| {
                    b.ask_docker(
                        Action::Work(Work::Files(id.clone(), path.clone())),
                        format!("{} · {path}", &id[..12]),
                        cx,
                    )
                }))
        };
        if !base.is_empty() {
            let parent = base
                .rsplit_once('/')
                .map(|(p, _)| p)
                .filter(|p| !p.is_empty())
                .unwrap_or("/");
            entries = entries.child(folder(0, "../", parent.into(), cx));
        }
        for (i, line) in detail.content.lines().enumerate() {
            if let Some(name) = line.strip_suffix('/')
                && !name.contains('/')
                && !matches!(name, "" | "." | "..")
            {
                entries = entries.child(folder(i + 1, line, format!("{base}/{name}"), cx));
            } else {
                entries = entries.child(label(line.to_owned(), FG, 12.).truncate());
            }
        }
        col()
            .gap(px(6.))
            .child(label(dir.clone(), MUTED, 12.).whitespace_normal())
            .child(
                div()
                    .id(gpui::SharedString::from(format!("files-{dir}")))
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .child(entries),
            )
    }

    pub(crate) fn docker_inspector(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let d = &self.docker;
        if !d.hatch_present
            || engine::binary().is_none()
            || d.tab != Tab::Containers
            || d.expanded.is_empty()
        {
            return None;
        }
        let id = &d.expanded;
        let item = d
            .current()
            .snapshot
            .as_ref()?
            .items
            .iter()
            .find(|item| text(item, "ID") == id)?;
        let name = text(item, "Names");
        let active = running(item);
        let mut buttons = row().gap(px(6.)).flex_wrap().child(self.docker_action(
            Action::Containers(if active { "restart" } else { "rm" }, vec![id.clone()]),
            name,
            cx,
        ));
        buttons = buttons.child(self.docker_action(
            Action::Inspect(Tab::Containers, id.clone()),
            name,
            cx,
        ));
        if active {
            buttons = buttons.child(self.docker_action(Action::Terminal(id.clone()), name, cx));
        }
        let header = row()
            .px(px(16.))
            .h(px(52.))
            .flex_none()
            .gap(px(10.))
            .child(status_dot(
                if active { GREEN } else { DIM },
                d.sample,
                active && !cx.reduce_motion(),
            ))
            .child(
                row()
                    .id("toggle-docker-details")
                    .h_full()
                    .gap(px(8.))
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .child(heading(name.to_owned()).flex_1().min_w_0().truncate())
                    .child(motion::chevron(!d.details_collapsed, MUTED))
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.docker.details_collapsed = !b.docker.details_collapsed;
                        cx.notify();
                    })),
            )
            .child(
                ghost()
                    .id("close-container")
                    .child(icon("close", MUTED))
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.docker.expanded.clear();
                        b.docker.detail = None;
                        b.docker.output = None;
                        cx.notify();
                    })),
            );
        let details = col()
            .id(gpui::SharedString::from(format!("container-details-{id}")))
            .max_h(gpui::relative(0.52))
            .overflow_y_scroll()
            .px(px(16.))
            .pb(px(16.))
            .gap(px(9.))
            .children(
                d.history
                    .charts(Some(id), self.accent.light, cx.reduce_motion()),
            )
            .child(information("Container ID", id))
            .child(information("Image", text(item, "Image")))
            .child(information(
                "Status",
                d.busy
                    .as_ref()
                    .and_then(|op| op.container_status(id))
                    .unwrap_or_else(|| text(item, "Status")),
            ))
            .child(information(
                "Ports",
                match text(item, "Ports") {
                    "" => "None",
                    ports => ports,
                },
            ))
            .child(self.docker_project(item, cx))
            .child(buttons)
            .when(active, |el| {
                let path = match d.directory.trim() {
                    "" => "/",
                    s => s,
                };
                el.child(self.input(Field::HatchPath))
                    .child(row().child(self.docker_action(
                        Action::Work(Work::Files(id.clone(), path.into())),
                        &format!("{name} · {path}"),
                        cx,
                    )))
            })
            .when_some(
                d.detail.as_ref().filter(|detail| &detail.id == id),
                |el, detail| {
                    el.child(
                        row()
                            .gap(px(6.))
                            .flex_wrap()
                            .when(detail.directory.is_none(), |el| {
                                el.child(self.docker_action(
                                    Action::Work(Work::Reveal(id.clone())),
                                    name,
                                    cx,
                                ))
                            })
                            .child(button("Close details").id("hide-inspect").on_click(
                                cx.listener(|b, _, _, cx| {
                                    b.docker.detail = None;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(self.hatch_detail(detail, cx))
                },
            );
        let logs = div()
            .id(gpui::SharedString::from(format!("container-logs-{id}")))
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .p(px(16.))
            .bg(rgb(BG))
            .child(match d.output.as_deref() {
                None => motion::loading(
                    col()
                        .gap(px(10.))
                        .children([220., 310., 180., 270.].map(|w| bone(w, 10.).max_w_full())),
                )
                .into_any_element(),
                Some(s) if s.trim().is_empty() => {
                    label("No output yet", MUTED, 12.).into_any_element()
                }
                Some(s) => label(s.to_owned(), FG, 12.)
                    .font_family("Geist Mono")
                    .line_height(px(19.))
                    .whitespace_normal()
                    .into_any_element(),
            });
        let handle = div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(8.))
            .id("resize-container")
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .hover(|el| el.border_l_2().border_color(rgb(self.accent.base)))
            .on_drag(ResizeContainer, |_, _, _, cx| cx.new(|_| ResizeContainer));
        Some(
            col()
                .relative()
                .flex_none()
                .w(px(panel_width(width, d.sidebar_width)))
                .max_w_full()
                .h_full()
                .overflow_hidden()
                .occlude()
                .border_l_1()
                .border_color(rgb(LINE))
                .bg(rgb(SURFACE))
                .when(width < 850., |el| {
                    el.absolute().top_0().right_0().shadow_lg()
                })
                .on_drag_move(cx.listener(
                    move |b, event: &gpui::DragMoveEvent<ResizeContainer>, _, cx| {
                        let requested =
                            f32::from(event.bounds.right() - event.event.position.x) + 4.;
                        b.docker.sidebar_width = Some(panel_width(width, Some(requested)));
                        cx.notify();
                    },
                ))
                .child(header)
                .when(!d.details_collapsed, |el| el.child(details))
                .child(
                    row()
                        .flex_none()
                        .border_y_1()
                        .border_color(rgb(LINE))
                        .p(px(14.))
                        .gap(px(10.))
                        .flex_wrap()
                        .child(heading("Live logs").id("drag-logs").when_some(
                            d.output.as_ref(),
                            |el, logs| {
                                el.on_drag(
                                    chat::flow::Source::Logs(
                                        "Hatch logs".into(),
                                        Arc::new(logs.to_string()),
                                    ),
                                    chat::flow::drag,
                                )
                            },
                        ))
                        .child(label("Latest 120 lines · newest first", MUTED, 12.)),
                )
                .child(logs)
                .child(handle),
        )
    }
}
