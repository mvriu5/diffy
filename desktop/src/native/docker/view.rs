use super::*;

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
        let Some((action, target, engine)) = &self.docker.pending else {
            return div();
        };
        let mut confirm = button(action.title()).id("confirm-docker");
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
            .child(dot(color))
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
                label(metric, MUTED, 12.)
                    .max_w(gpui::relative(0.45))
                    .truncate(),
            );
        if self.docker.busy.is_none() {
            header = header.on_click(cx.listener(move |b, _, _, cx| {
                b.docker.expanded = if open { String::new() } else { key.clone() };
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
            .on_mouse_move(|_, w, _| w.refresh())
            .pr(px(10.))
            .gap(px(6.))
            .child(header.flex_1().min_w_0());
        if self.docker.tab == Tab::Containers
            && let Some(data) = &self.docker.current().snapshot
            && let Some(item) = data.items.iter().find(|item| text(item, "Names") == title)
        {
            line = line.pl(px(15.)).child(self.power_buttons(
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
            let action = Action::Containers(verb, ids);
            buttons = buttons.child(
                button(label)
                    .id(gpui::SharedString::from(format!("{key}-{verb}")))
                    .text_color(rgb(if verb == "start" { GREEN } else { RED }))
                    .when(self.docker.busy.is_some(), |el| {
                        el.opacity(0.5).cursor_default()
                    })
                    .when(self.docker.busy.is_none(), |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            if single {
                                b.ask_docker(action.clone(), target.clone(), cx);
                                b.execute_docker(cx);
                            } else {
                                b.ask_docker(action.clone(), target.clone(), cx);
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
                    Tab::Containers => unreachable!(),
                };
                list = list.child(entry);
            }
        }
        if count == 0 {
            list = list.child(
                label(
                    if needle.is_empty() {
                        "No resources in this view."
                    } else {
                        "No matching resources."
                    },
                    MUTED,
                    14.,
                )
                .p(px(20.)),
            );
        }
        list
    }

    pub(crate) fn docker_page(&self, cx: &mut Context<Self>) -> Div {
        let d = &self.docker;
        let mut page = col().gap(px(16.));
        let loading = d.current().loading && d.current().snapshot.is_none();
        let header = row()
            .flex_wrap()
            .gap(px(10.))
            .child(heading("Docker"))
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
        ] {
            tabs = tabs.child(
                page_filter(name, tab == d.tab, self.accent)
                    .id(name)
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if b.docker.tab != tab {
                            b.change_docker(tab, b.docker.engine.clone(), cx);
                        }
                    })),
            );
        }
        page = page.child(tabs);
        if let Some(e) = &d.current().error {
            page=page.child(card().p(px(16.)).gap(px(8.)).child(heading("Docker unavailable"))
                .child(label(e.clone(),RED,13.).whitespace_normal())
                .child(label("Check the selected engine and Docker CLI, then refresh. The Docker Desktop dashboard can stay closed.",MUTED,13.).whitespace_normal()));
        }
        if let Some(title) = d.busy {
            page = page.child(motion::activity(title));
        }
        if let Some(s) = &d.notice {
            page = page.child(label(s.clone(), FG, 13.).whitespace_normal());
        }
        let Some(data) = &d.current().snapshot else {
            return page.when(d.current().loading, |el| {
                el.child(motion::loading(docker_skeleton(d.tab)))
            });
        };
        if let Some(e) = &data.warning {
            page = page.child(label(e.clone(), GOLD, 12.).whitespace_normal());
        }
        if d.tab == Tab::Containers {
            let active = data.items.iter().filter(|v| running(v)).count();
            let cpu: f64 = data
                .stats
                .values()
                .filter_map(|s| text(s, "CPUPerc").trim_end_matches('%').parse::<f64>().ok())
                .sum();
            page = page.child(motion::section(
                card()
                    .p(px(16.))
                    .child(
                        row()
                            .gap(px(16.))
                            .child(summary("Containers", data.items.len(), FG))
                            .child(summary("Running", active, GREEN))
                            .child(summary("Stopped", data.items.len() - active, MUTED))
                            .child(summary(
                                "CPU",
                                if data.stats.is_empty() {
                                    "—".into()
                                } else {
                                    format!("{cpu:.1}%")
                                },
                                FG,
                            )),
                    )
                    .gap(px(14.))
                    .child(motion::running_bar(active, data.items.len())),
                0,
            ));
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
                        primary(self.accent, button("Pull"))
                            .id("docker-pull")
                            .on_click(cx.listener(|b, _, _, cx| {
                                let name = b.docker.image.trim().to_owned();
                                if valid_image(&name) {
                                    b.ask_docker(Action::Pull(name.clone()), name, cx)
                                } else {
                                    b.docker.notice =
                                        Some("Enter an image name and optional tag first.".into());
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
        page = page.child(card().p(px(16.)).child(row().children((0..4).map(|_| {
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
    pub(crate) fn docker_inspector(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let d = &self.docker;
        if d.tab != Tab::Containers || d.expanded.is_empty() {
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
        if active {
            buttons = buttons.child(self.docker_action(Action::Terminal(id.clone()), name, cx));
        }
        let header = row()
            .px(px(16.))
            .h(px(52.))
            .flex_none()
            .gap(px(10.))
            .child(dot(if active { GREEN } else { DIM }))
            .child(heading(name.to_owned()).flex_1().min_w_0().truncate())
            .child(
                ghost()
                    .id("close-container")
                    .child(icon("close", MUTED))
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.docker.expanded.clear();
                        b.docker.output = None;
                        cx.notify();
                    })),
            );
        let details = col()
            .id(gpui::SharedString::from(format!("container-details-{id}")))
            .max_h(gpui::relative(0.42))
            .overflow_y_scroll()
            .px(px(16.))
            .pb(px(16.))
            .gap(px(9.))
            .child(information("Container ID", id))
            .child(information("Image", text(item, "Image")))
            .child(information("Status", text(item, "Status")))
            .child(information(
                "Ports",
                match text(item, "Ports") {
                    "" => "None",
                    ports => ports,
                },
            ))
            .child(self.docker_project(item, cx))
            .child(buttons);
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
                .child(details)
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
                                        "Docker logs".into(),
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
