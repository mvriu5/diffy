use super::*;
fn muted(s: impl Into<gpui::SharedString>) -> Div {
    label(s, MUTED, 13.).whitespace_normal()
}
fn command_indices(steps: &[(usize, String)]) -> Vec<usize> {
    steps
        .iter()
        .enumerate()
        .filter_map(|(i, (_, name))| (name == ai::chat_cli::COMMAND).then_some(i))
        .collect()
}

struct CommandPopover {
    board: gpui::WeakEntity<Board>,
    thread_id: u64,
    index: usize,
    expanded: std::collections::BTreeSet<usize>,
}
impl Render for CommandPopover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(board) = self.board.upgrade() else {
            return div();
        };
        let Some(t) = board.read(cx).chat.get(self.thread_id) else {
            return div();
        };
        let (steps, details) = if let Some(turn) = t.turns.get(self.index) {
            (&turn.steps, &turn.details)
        } else {
            (&t.partial.steps, &t.partial.details)
        };
        let commands = command_indices(steps);
        let panel = tooltip_panel()
            .w(px(
                (f32::from(window.viewport_size().width) - 32.).clamp(140., 560.)
            ))
            .py(px(8.))
            .gap(px(6.))
            .child(
                label(format!("Befehle ({})", commands.len()), FG, 13.)
                    .font_weight(FontWeight::SEMIBOLD),
            );
        if !commands.iter().any(|i| details.contains_key(i)) {
            return panel.child(muted(if self.index == t.turns.len() {
                "Befehlsdetails werden geladen…"
            } else {
                "Befehlsdetails sind nur in der ursprünglichen Sitzung verfügbar."
            }));
        }
        let mut list = col()
            .id("command-list")
            .w_full()
            .gap(px(3.))
            .max_h(px(
                (f32::from(window.viewport_size().height) * 0.55).min(440.)
            ))
            .overflow_y_scroll();
        for (number, i) in commands.into_iter().enumerate() {
            let open = self.expanded.contains(&i);
            let detail = details.get(&i);
            let summary = detail
                .and_then(|s| s.lines().find(|line| !line.trim().is_empty()))
                .unwrap_or("Keine Details verfügbar");
            let header = row()
                .id(("command", i))
                .gap(px(6.))
                .px(px(6.))
                .py(px(5.))
                .rounded(px(5.))
                .child(label(format!("{}", number + 1), MUTED, 12.))
                .child(
                    label(if open { "Befehl" } else { summary }.to_owned(), FG, 12.)
                        .font_family("Geist Mono")
                        .min_w_0()
                        .flex_1()
                        .truncate(),
                )
                .when(detail.is_some(), |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(rgb(HOVER)))
                        .child(icon(if open { "down" } else { "right" }, MUTED))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            cx.stop_propagation();
                            if !view.expanded.remove(&i) {
                                view.expanded.insert(i);
                            }
                            cx.notify()
                        }))
                });
            list = list.child(col().flex_none().w_full().child(header).when_some(
                detail.filter(|_| open),
                |el, body| {
                    el.child(
                        label(body.replace('\t', "    "), FG, 12.)
                            .font_family("Geist Mono")
                            .whitespace_normal()
                            .line_height(px(18.))
                            .p(px(8.))
                            .bg(rgb(BG))
                            .rounded(px(6.))
                            .min_w_0(),
                    )
                },
            ));
        }
        panel.child(list)
    }
}

#[test]
fn commands_keep_their_detail_indices_across_other_activity() {
    let steps = [
        (0, "Denke nach".into()),
        (0, ai::chat_cli::COMMAND.into()),
        (4, "Lese Datei".into()),
        (9, ai::chat_cli::COMMAND.into()),
    ];
    assert_eq!(command_indices(&steps), [1, 3]);
    assert!(command_indices(&steps[..1]).is_empty());
}

fn source_url(query: &str, kind: Option<bool>) -> Option<String> {
    let url = context::url(query)?;
    if let Some(pull) = kind {
        let (_, tail) = context::parse(&url)?;
        if pull && query.contains('#') && !query.contains("/issues/") && tail.starts_with("issues/")
        {
            return Some(url.replace("/issues/", "/pull/"));
        }
        if !tail.starts_with(if pull { "pull/" } else { "issues/" }) {
            return None;
        }
    }
    Some(url)
}
impl Board {
    pub(crate) fn dismiss_chat_popup(&mut self, cx: &mut Context<Self>) -> bool {
        if self.panel.is_empty()
            && (self.tabs.chat_id().is_some() || (self.tabs.current().is_none() && self.tab == 4))
            && matches!(
                self.conversation().menu,
                "chat-pr"
                    | "chat-issue"
                    | "context"
                    | "attached"
                    | "project"
                    | "model"
                    | "tree-files"
                    | "tree-editors"
                    | "recent"
                    | "chat-mode"
            )
        {
            self.chat_mut().menu = "";
            self.autofocus = Some(Field::Prompt);
            cx.notify();
            return true;
        }
        false
    }
    fn response(&self, thread: &Thread, index: usize, cx: &mut Context<Self>) -> Div {
        let key = format!("chat-{}-{index}", thread.id);
        let (text, steps, details, active) = if let Some(turn) = thread.turns.get(index) {
            (&turn.text, &turn.steps, &turn.details, false)
        } else {
            let p = &thread.partial;
            (&p.text, &p.steps, &p.details, p.active)
        };
        let commands = command_indices(steps);
        let mut reply = col().min_w_0().gap(px(10.));
        let mut start = 0;
        for (i, (offset, step)) in steps.iter().enumerate() {
            if step == ai::chat_cli::COMMAND && commands.first() != Some(&i) {
                continue;
            }
            let Some(chunk) = text.get(start..*offset) else {
                continue;
            };
            if !chunk.trim().is_empty() {
                reply = reply.child(self.chat_answer(&format!("{key}-{i}"), chunk, cx));
            }
            start = *offset;
            if step == ai::chat_cli::COMMAND {
                let running = active && commands.last() == Some(&(steps.len() - 1));
                let caption = format!("{step} ({})", commands.len());
                let content = if running {
                    motion::activity(&caption)
                } else {
                    muted(caption)
                };
                let board = cx.weak_entity();
                let thread_id = thread.id;
                reply = reply.child(
                    row().child(
                        row()
                            .id(gpui::SharedString::from(format!("commands-{key}")))
                            .gap(px(4.))
                            .child(content)
                            .child(icon("down", MUTED))
                            .hoverable_tooltip(move |_, cx| {
                                cx.new(|cx: &mut Context<CommandPopover>| {
                                    if let Some(entity) = board.upgrade() {
                                        cx.observe(&entity, |_, _, cx| cx.notify()).detach();
                                    }
                                    CommandPopover {
                                        board: board.clone(),
                                        thread_id,
                                        index,
                                        expanded: Default::default(),
                                    }
                                })
                                .into()
                            }),
                    ),
                );
                continue;
            }
            let running = active && i + 1 == steps.len();
            if running || (step != "Denke nach" && step != "Bereite Anfrage vor") {
                let content = if running {
                    motion::activity(step)
                } else {
                    muted(step.clone())
                };
                let id = format!("step-{key}-{i}");
                reply = reply.child(row().child(
                    content.id(gpui::SharedString::from(id.clone())).when_some(
                        details.get(&i),
                        |el, detail| {
                            el.side_tip(id, self, cx, || tips::Popup::Command(detail.clone()))
                        },
                    ),
                ));
            }
        }
        if !text[start..].trim().is_empty() {
            reply = reply.child(self.chat_answer(&format!("{key}-end"), &text[start..], cx));
        }
        reply
    }
    fn chat_answer(&self, key: &str, body: &str, cx: &mut Context<Self>) -> Div {
        use pulldown_cmark::{Event, Parser, Tag, TagEnd};
        let mut answer = col().gap(px(10.)).min_w_0();
        let mut offset = 0;
        let mut code = String::new();
        let mut lang = String::new();
        let mut in_code = false;
        let mut table = Table::default();
        for (event, span) in
            Parser::new_ext(body, pulldown_cmark::Options::ENABLE_TABLES).into_offset_iter()
        {
            if let Event::Start(Tag::Table(align)) = &event {
                if span.start > offset {
                    answer = answer.child(markdown::selectable(
                        self,
                        &format!("{key}-{offset}"),
                        &body[offset..span.start],
                        None,
                        cx,
                    ));
                }
                table = Table::new(align.clone());
                continue;
            }
            if !table.align.is_empty() {
                if matches!(event, Event::End(TagEnd::Table)) {
                    offset = span.end;
                    answer = answer.child(std::mem::take(&mut table).render(
                        self,
                        &format!("{key}-table-{offset}"),
                        cx,
                    ));
                } else {
                    table.push(event);
                }
                continue;
            }
            match event {
                Event::Start(Tag::CodeBlock(kind)) => {
                    if span.start > offset {
                        answer = answer.child(markdown::selectable(
                            self,
                            &format!("{key}-{offset}"),
                            &body[offset..span.start],
                            None,
                            cx,
                        ));
                    }
                    lang = match kind {
                        pulldown_cmark::CodeBlockKind::Fenced(tag) => tag.into_string(),
                        _ => String::new(),
                    };
                    in_code = true;
                }
                Event::Text(s) if in_code => code.push_str(&s),
                Event::End(TagEnd::CodeBlock) => {
                    offset = span.end;
                    let id = format!("{key}-code-{offset}");
                    let bar = row()
                        .justify_between()
                        .px(px(10.))
                        .bg(rgb(SURFACE))
                        .child(label(lang.clone(), DIM, 12.).truncate())
                        .child(self.copy_button(
                            id.clone(),
                            code.clone(),
                            gpui::SharedString::from(id.clone()),
                            cx,
                        ));
                    let mut lines = col()
                        .id(gpui::SharedString::from(format!("lines-{id}")))
                        .p(px(12.))
                        .max_h(px(360.))
                        .overflow_scroll()
                        .font_family("Geist Mono")
                        .text_size(px(12.));
                    for line in code.lines() {
                        lines = lines.child(
                            div()
                                .flex_none()
                                .whitespace_nowrap()
                                .min_h(px(18.))
                                .child(review::code_line(line)),
                        );
                    }
                    answer = answer.child(card().child(bar).child(lines));
                    code.clear();
                    in_code = false;
                }
                _ => {}
            }
        }
        if offset < body.len() {
            answer = answer.child(markdown::selectable(
                self,
                &format!("{key}-{offset}"),
                &body[offset..],
                None,
                cx,
            ));
        }
        let mut foot = row().flex_wrap().gap(px(5.)).child(self.copy_button(
            key.into(),
            body.into(),
            gpui::SharedString::from(format!("reply-{key}")),
            cx,
        ));
        let mut seen = HashSet::new();
        for part in body.split("https://github.com/").skip(1) {
            let path = part
                .split(|c: char| c.is_whitespace() || r#")]>, "'`"#.contains(c))
                .next()
                .unwrap_or("")
                .trim_end_matches('.');
            if let Some(target) = context::url(path)
                && seen.insert(target.clone())
            {
                foot = foot.child(
                    ghost()
                        .child(context::display(&target))
                        .id(gpui::SharedString::from(format!(
                            "{key}-ref-{}",
                            seen.len()
                        )))
                        .on_click(cx.listener(move |b, _, _, cx| b.open_target(&target, cx))),
                );
            }
            if seen.len() >= 8 {
                break;
            }
        }
        answer.child(foot)
    }
    fn dropdown(
        &self,
        name: &'static str,
        caption: String,
        glyph: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.conversation().menu == name;
        let mut face = row()
            .id(name)
            .flex_none()
            .cursor_pointer()
            .rounded(px(BUTTON_RADIUS))
            .when(open, |el| el.bg(rgb(ACTIVE)))
            .hover(|style| style.bg(rgb(HOVER)))
            .h(px(BUTTON_HEIGHT))
            .px(px(8.))
            .gap(px(6.));
        if !glyph.is_empty() {
            face = face.child(
                icon(
                    glyph,
                    match glyph {
                        "pr" => 0xb493fa,
                        "issue" => GREEN,
                        _ => MUTED,
                    },
                )
                .size(px(14.)),
            );
        }
        let face = face
            .child(
                label(caption, if open { FG } else { MUTED }, 13.)
                    .max_w(px(if self.compact { 108. } else { 170. }))
                    .truncate(),
            )
            .child(motion::dropdown(open))
            .on_click(cx.listener(move |b, _, _, cx| {
                if b.just_closed(name) {
                    return;
                }
                let t = b.chat_mut();
                if t.menu == name {
                    t.menu = "";
                } else {
                    t.menu = name;
                    t.search.clear();
                    if matches!(name, "chat-pr" | "chat-issue" | "project") {
                        b.autofocus = Some(Field::ChatSearch);
                    }
                    if matches!(name, "chat-pr" | "chat-issue") {
                        b.load_picker(cx);
                    }
                }
                cx.notify();
            }));
        let mut field = col().relative().flex_none().child(face);
        if open {
            field = field.child(self.chat_popup(name, BUTTON_HEIGHT, cx));
        }
        field
    }
    fn selected_sources(&self, name: &'static str, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .id("attached-list")
            .max_h(px(if name == "attached" { 204. } else { 96. }))
            .overflow_y_scroll();
        for (idx, link) in self
            .conversation()
            .links
            .iter()
            .enumerate()
            .filter(|(_, s)| picker::group(s) == name)
        {
            let url = link.clone();
            list = list.child(
                row()
                    .gap(px(4.))
                    .flex_none()
                    .child(
                        label(context::display(link), FG, 13.)
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .id(("open-source", idx))
                            .when(link.starts_with("https://github.com/"), |el| {
                                el.cursor_pointer().on_click(
                                    cx.listener(move |b, _, _, cx| b.open_target(&url, cx)),
                                )
                            }),
                    )
                    .child(
                        dismiss()
                            .id(("remove-source", idx))
                            .side_tip(format!("remove-source-{idx}"), self, cx, || {
                                tooltip_label("Remove source", FG)
                            })
                            .on_click(cx.listener(move |b, _, _, cx| {
                                let t = b.chat_mut();
                                t.links.remove(idx);
                                if name == "attached"
                                    && !t.links.iter().any(|link| picker::group(link) == name)
                                {
                                    t.menu = "";
                                }
                                b.save_chat();
                                cx.notify()
                            })),
                    ),
            );
        }
        col().child(list)
    }
    fn chat_popup(&self, name: &'static str, height: f32, cx: &mut Context<Self>) -> Div {
        let width = match name {
            "chat-mode" => 156.,
            "model" => 280.,
            _ => 348.,
        };
        let content = match name {
            "attached" => self.selected_sources(name, cx),
            "project" => self.project_menu(cx),
            "model" => self.model_menu(cx),
            "chat-mode" => self.mode_menu(cx),
            _ => self.context_menu(name, cx),
        };
        let popup = select_list("chat-picker", width)
            .child(content)
            .on_mouse_down_out(cx.listener(move |b, _, _, cx| {
                if b.conversation().menu == name {
                    b.chat_mut().menu = "";
                    b.note_closed(name.into());
                    cx.notify()
                }
            }));
        // Anchor to the trigger so a composer at the bottom opens its menu above it.
        div().relative().h(px(0.)).child(
            gpui::deferred(
                gpui::anchored()
                    .position_mode(gpui::AnchoredPositionMode::Local)
                    .attach(
                        Bounds::new(gpui::point(px(0.), px(-height)), size(px(0.), px(height))),
                        gpui::Anchor::BottomLeft,
                    )
                    .offset(gpui::point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(motion::dialog(popup, true)),
            )
            .with_priority(2),
        )
    }
    fn context_menu(&self, name: &'static str, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let kind = match name {
            "chat-pr" => Some(true),
            "chat-issue" => Some(false),
            _ => None,
        };
        let q = t.search.trim().to_lowercase();
        let mut sources = Vec::new();
        let pasted = source_url(t.search.trim(), kind);
        let catalog = kind.and_then(|_| self.chat.catalogs.get(t.scope()));
        for item in catalog
            .into_iter()
            .flat_map(|c| c.items.iter())
            .chain(self.data.assigned.iter())
            .chain(&self.data.reviews)
            .chain(self.tabs.items())
        {
            if kind.is_some_and(|pull| pr(item) != pull) {
                continue;
            }
            let link = text(item, "url");
            if link.is_empty() {
                continue;
            }
            sources.push((
                link.to_owned(),
                text(item, "title").to_owned(),
                if pr(item) { "pr" } else { "issue" },
            ));
        }
        if kind.is_none() {
            for run in &self.runs {
                sources.push((
                    text(run, "html_url").to_owned(),
                    text(run, "display_title").to_owned(),
                    "workflow",
                ));
            }
            let repos: std::collections::BTreeSet<_> = self
                .chat
                .store
                .projects
                .iter()
                .map(|p| p.name.as_str())
                .chain(
                    self.data
                        .assigned
                        .iter()
                        .chain(&self.data.reviews)
                        .chain(self.tabs.items())
                        .map(|i| repo(i)),
                )
                .collect();
            for repo in repos {
                sources.push((
                    format!("https://github.com/{repo}"),
                    repo.to_owned(),
                    "repo",
                ));
            }
        }
        if let Some(url) = &pasted
            && !sources.iter().any(|(link, _, _)| link == url)
        {
            sources.insert(0, (url.clone(), context::display(url), "plus"));
        }
        let mut seen = HashSet::new();
        let mut list = col()
            .id("chat-source-scroll")
            .max_h(px(204.))
            .overflow_y_scroll();
        let mut hits = 0usize;
        for (url, desc, glyph) in sources {
            let display = context::display(&url);
            if url.is_empty()
                || t.links.contains(&url)
                || !seen.insert(url.clone())
                || !(pasted.as_ref() == Some(&url)
                    || format!("{display} {desc} {url}")
                        .to_lowercase()
                        .contains(&q))
            {
                continue;
            }
            let mut lines = col()
                .flex_1()
                .min_w_0()
                .child(label(desc.clone(), FG, 13.).truncate());
            if desc != display {
                lines = lines.child(label(display, MUTED, 12.).truncate());
            }
            list = list.child(
                select_option(("chat-source", hits), false)
                    .h(px(46.))
                    .child(icon(glyph, MUTED))
                    .child(lines)
                    .on_click(cx.listener(move |b, _, _, cx| b.attach(url.clone(), cx))),
            );
            hits += 1;
        }
        if catalog.is_some_and(|c| c.loading) {
            list = list.child(muted("Loading from GitHub…").p(px(8.)));
        } else if catalog.is_some_and(|c| c.failed) {
            list = list.child(muted("Could not load more from GitHub. Reopen to retry.").p(px(8.)));
        } else if hits == 0 {
            let empty = match kind {
                Some(true) => "No pull requests found. Paste a PR URL.",
                Some(false) => "No issues found. Paste an issue URL.",
                None => "No matching sources.",
            };
            list = list.child(muted(empty).p(px(8.)));
        }
        col()
            .child(div().p(px(4.)).child(self.input(Field::ChatSearch)))
            .when(
                kind.is_some() && t.links.iter().any(|s| picker::group(s) == name),
                |el| {
                    el.child(self.selected_sources(name, cx))
                        .child(div().h(px(1.)).bg(rgb(LINE)))
                },
            )
            .child(list)
            .when(kind.is_none(), |el| {
                el.child(
                    select_option("local-file", false)
                        .child(icon("plus", MUTED))
                        .child("Attach files or images")
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.chat_mut().menu = "";
                            b.choose_source(cx)
                        })),
                )
            })
    }
    fn project_menu(&self, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let q = t.search.trim().to_lowercase();
        let mut choices = col().id("repo-choices").max_h(px(148.)).overflow_y_scroll();
        let mut hits = 0;
        for (i, p) in self.chat.store.projects.iter().enumerate() {
            let path = p.path.display().to_string();
            if !p.name.to_lowercase().contains(&q) && !path.to_lowercase().contains(&q) {
                continue;
            }
            let project = p.clone();
            let selected = t.project.as_ref() == Some(p);
            choices = choices.child(
                select_option(("local-repo", i), selected)
                    .h(px(46.))
                    .child(icon("repo", MUTED))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(label(p.name.clone(), FG, 13.).truncate())
                            .child(label(path, MUTED, 12.).truncate()),
                    )
                    .when(selected, |el| el.child(icon("check", self.accent.light)))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let t = b.chat_mut();
                        if t.project.as_ref() != Some(&project) {
                            t.base.clear();
                        }
                        t.project = Some(project.clone());
                        t.menu = "";
                        b.save_chat();
                        cx.notify()
                    })),
            );
            hits += 1;
        }
        if hits == 0 {
            choices = choices.child(
                muted(if self.chat.store.projects.is_empty() {
                    "Connect a local repository in Settings."
                } else {
                    "No matching repositories."
                })
                .p(px(8.)),
            );
        }
        col()
            .child(div().p(px(4.)).child(self.input(Field::ChatSearch)))
            .child(choices)
            .when(t.project.is_some(), |el| {
                el.child(div().p(px(4.)).child(self.input(Field::BaseBranch)))
                    .child(
                        select_option("no-project", false)
                            .child(icon("close", DIM))
                            .child("Clear repository")
                            .on_click(cx.listener(|b, _, _, cx| {
                                let t = b.chat_mut();
                                t.project = None;
                                t.mode = Mode::Ask;
                                t.base.clear();
                                t.menu = "";
                                b.save_chat();
                                cx.notify()
                            })),
                    )
            })
    }
    fn mode_menu(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col();
        for (idx, mode) in [Mode::Ask, Mode::Plan, Mode::Agent].into_iter().enumerate() {
            let selected = self.conversation().mode == mode;
            list = list.child(
                select_option(("mode-option", idx), selected)
                    .child(label(format!("{mode:?}"), FG, 13.).flex_1())
                    .when(selected, |el| el.child(icon("check", self.accent.light)))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let t = b.chat_mut();
                        t.mode = mode;
                        t.menu = "";
                        b.save_chat();
                        b.autofocus = Some(Field::Prompt);
                        cx.notify()
                    })),
            );
        }
        list
    }
    fn model_menu(&self, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let (current, selected) = self.chat_model(t);
        let mut list = col()
            .id("model-choices")
            .max_h(px(212.))
            .overflow_y_scroll();
        for (provider, caption) in [("codex", "Codex"), ("claude", "Claude")] {
            if !self.connected(provider) {
                continue;
            }
            list = list.child(
                row()
                    .flex_none()
                    .px(px(8.))
                    .py(px(6.))
                    .justify_between()
                    .child(label(caption, FG, 12.).font_weight(FontWeight::SEMIBOLD))
                    .child(self.usage_summary(provider)),
            );
            let options = nodes(&self.settings["options"][provider]);
            let mut ids = vec![""];
            for option in options {
                let id = text(option, "id");
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            let saved = text(&self.settings["models"], provider);
            if !ids.contains(&saved) {
                ids.push(saved);
            }
            if provider == current && !ids.contains(&selected) {
                ids.push(selected);
            }
            for (idx, id) in ids.into_iter().enumerate() {
                let model = id.to_owned();
                let chosen = current == provider && id == selected;
                let title = if id.is_empty() { "Default" } else { id };
                list = list.child(
                    select_option(
                        gpui::SharedString::from(format!("choose-{provider}-{idx}")),
                        chosen,
                    )
                    .child(
                        label(title.to_owned(), FG, 13.)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    )
                    .when(chosen, |el| el.child(icon("check", self.accent.light)))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let t = b.chat_mut();
                        t.provider = provider.into();
                        t.model = model.clone();
                        t.menu = "";
                        b.save_chat();
                        cx.notify()
                    })),
                );
            }
        }
        if self.settings["active"].is_null() {
            return col()
                .p(px(8.))
                .child(muted("Connect a provider in Settings → AI."));
        }
        col().child(list)
    }
    fn chat_model<'a>(&'a self, t: &'a Thread) -> (&'a str, &'a str) {
        if t.provider.is_empty() {
            let p = text(&self.settings, "active");
            (p, text(&self.settings["models"], p))
        } else {
            (&t.provider, &t.model)
        }
    }
    pub(crate) fn full_access_panel(&self, cx: &mut Context<Self>) -> Div {
        let warning = "The agent can run commands outside the worktree and access files, network services and credentials, including Git publishing. Only continue with trusted code and context. This applies to future Agent messages in this chat until you turn it off using the shield.";
        let panel = dialog_card()
            .w(px(480.))
            .child(heading("Full access for this chat"))
            .child(muted(warning))
            .child(
                row()
                    .justify_end()
                    .gap(px(CONTROL_GAP))
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel-full")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        button("Allow")
                            .id("allow-full")
                            .text_color(rgb(0xffffff))
                            .bg(rgb(0x902d2a))
                            .hover(|s| s.bg(rgb(0xb13734)))
                            .on_click(cx.listener(|b, _, _, cx| b.allow_chat_access(cx))),
                    ),
            );
        centered_dialog(panel)
    }
    pub(crate) fn chat_footer(
        &self,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if self.tabs.chat_id().is_some() && self.conversation().id == 0 {
            return div();
        }
        let show_jump = self
            .tabs
            .current()
            .is_some_and(|p| p.scroll.max_offset().y + p.scroll.offset().y > px(1.));
        div()
            .relative()
            .when(show_jump, |el| {
                el.child(
                    row()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(-42.))
                        .justify_center()
                        .child(
                            button_base()
                                .size(px(34.))
                                .px_0()
                                .rounded_full()
                                .bg(rgb(SURFACE))
                                .border_1()
                                .border_color(rgb(CONTROL_LINE))
                                .shadow_md()
                                .hover(|s| s.bg(rgb(HOVER)))
                                .id("jump-to-latest")
                                .child(icon("arrow-down", FG))
                                .side_tip("jump-to-latest", self, cx, || {
                                    tooltip_label("Jump to latest", FG)
                                })
                                .on_click(cx.listener(|b, _, _, cx| {
                                    b.scroll_chat_end();
                                    cx.notify()
                                })),
                        ),
                )
            })
            .flex_none()
            .pl(px(24.))
            .pr(px(38.))
            .pb(px(16.))
            .pt(px(6.))
            .child(
                div()
                    .w_full()
                    .max_w(px(820.))
                    .mx_auto()
                    .child(self.composer(height, window, cx)),
            )
    }
    fn composer(&self, height: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let mut area = col().gap(px(10.));
        let mut chips = row().flex_wrap().gap(px(6.));
        if t.pending_files > 0 {
            chips = chips.child(muted("Preparing attachments…"));
        }
        for (index, file) in t.files.iter().enumerate() {
            let preview = match &file.data {
                attachments::Data::Picture(pic) => div().rounded(px(6.)).overflow_hidden().child(
                    img(pic.clone())
                        .size(px(52.))
                        .object_fit(gpui::ObjectFit::Contain),
                ),
                attachments::Data::Text(_) => {
                    label(file.name.clone(), FG, 12.).max_w(px(210.)).truncate()
                }
            };
            chips = chips.child(
                row()
                    .flex_none()
                    .gap(px(4.))
                    .px(px(5.))
                    .rounded(px(8.))
                    .bg(rgb(ACTIVE))
                    .child(preview)
                    .when(!t.busy, |el| {
                        el.child(
                            dismiss()
                                .size(px(22.))
                                .id(("detach-file", index))
                                .side_tip(format!("detach-file-{index}"), self, cx, || {
                                    tooltip_label("Remove attachment", FG)
                                })
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.chat_mut().files.remove(index);
                                    cx.notify()
                                })),
                        )
                    }),
            );
        }
        for (idx, source) in t
            .links
            .iter()
            .enumerate()
            .filter(|(_, s)| s.starts_with("file:"))
        {
            let link = source.clone();
            chips = chips.child(
                row()
                    .gap(px(4.))
                    .rounded(px(7.))
                    .bg(rgb(self.accent.dark))
                    .px(px(6.))
                    .child(
                        label(context::display(source), self.accent.light, 12.)
                            .max_w(px(280.))
                            .truncate()
                            .id(("attached", idx))
                            .when(source.starts_with("https://github.com/"), |el| {
                                el.cursor_pointer().hover(|s| s.underline()).on_click(
                                    cx.listener(move |b, _, _, cx| b.open_target(&link, cx)),
                                )
                            }),
                    )
                    .when(!t.busy, |el| {
                        el.child(
                            dismiss()
                                .size(px(22.))
                                .id(("detach", idx))
                                .side_tip(format!("detach-{idx}"), self, cx, || {
                                    tooltip_label("Remove attachment", FG)
                                })
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.chat_mut().links.remove(idx);
                                    b.save_chat();
                                    cx.notify()
                                })),
                        )
                    }),
            );
        }
        let mut controls = row()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .gap(px(2.))
            .child(
                ghost()
                    .size(px(28.))
                    .px_0()
                    .id("add-files")
                    .child(icon("plus", MUTED))
                    .side_tip("add-files", self, cx, || tooltip_label("Attach files", FG))
                    .on_click(cx.listener(|b, _, _, cx| b.choose_source(cx))),
            )
            .child(self.dropdown("chat-mode", format!("{:?}", t.mode), "", cx));
        let count = t
            .links
            .iter()
            .filter(|s| picker::group(s) == "attached")
            .count();
        let caption = |name: &str, label: &str| {
            let n = t.links.iter().filter(|s| picker::group(s) == name).count();
            if n == 0 {
                label.to_owned()
            } else {
                format!("{label} ({n})")
            }
        };
        if count > 0 {
            controls =
                controls.child(self.dropdown("attached", format!("Sources ({count})"), "", cx));
        }
        let (provider, model) = self.chat_model(t);
        let title = match (provider, model) {
            ("", _) => "Model".into(),
            ("codex", "") => "Codex / Default".into(),
            ("claude", "") => "Claude / Default".into(),
            _ => model.to_owned(),
        };
        controls = controls
            .child(self.dropdown("chat-pr", caption("chat-pr", "PR"), "pr", cx))
            .child(self.dropdown("chat-issue", caption("chat-issue", "Issue"), "issue", cx));
        if t.tree.is_none() {
            let repo = t
                .project
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or("Repo".into());
            controls = controls.child(self.dropdown("project", repo, "repo", cx));
        }
        controls = controls.child(self.dropdown("model", title, "", cx));
        let accent = self.accent;
        let mut compose = col()
            .id("chat-composer")
            .when(!t.busy, |el| {
                el.drag_over(move |style, _: &gpui::ExternalPaths, _, _| {
                    style.border_color(rgb(accent.light)).bg(rgb(accent.dark))
                })
                .on_drop(cx.listener(|b, paths: &gpui::ExternalPaths, _, cx| {
                    cx.stop_propagation();
                    let files = paths
                        .paths()
                        .iter()
                        .cloned()
                        .map(attachments::Source::File)
                        .collect();
                    b.attach_files(files, cx);
                }))
            })
            .flex_none()
            .gap(px(10.))
            .p(px(10.))
            .bg(rgb(SURFACE))
            .rounded(px(18.))
            .border_1()
            .border_color(rgb(CONTROL_LINE))
            .when(
                t.pending_files > 0
                    || !t.files.is_empty()
                    || t.links.iter().any(|s| s.starts_with("file:")),
                |el| {
                    el.child(
                        div()
                            .id("attached-files")
                            .max_h(px(60.))
                            .overflow_y_scroll()
                            .child(chips),
                    )
                },
            )
            .child(
                col()
                    .px(px(7.))
                    .pt(px(5.))
                    .id("chat-input")
                    .capture_action(cx.listener(Self::paste_files))
                    .child(self.input(Field::Prompt))
                    .when(t.menu == "context" && !t.busy, |el| {
                        el.child(self.chat_popup("context", PROMPT_HEIGHT, cx))
                    }),
            );
        let mut footer = row().gap(px(6.));
        if t.busy {
            footer = footer
                .when(t.cancel.is_none(), |el| {
                    el.child(motion::activity("Running Git…"))
                })
                .child(div().flex_1())
                .when(t.cancel.is_some(), |el| {
                    el.child(motion::stop_shimmer(
                        button_base()
                            .size(px(32.))
                            .rounded_full()
                            .px_0()
                            .bg(rgb(0x646469))
                            .child(div().size(px(12.)).rounded(px(2.)).bg(rgb(0xffffff)))
                            .id("stop-agent")
                            .side_tip("stop-agent", self, cx, || tooltip_label("Stop", FG))
                            .on_click(cx.listener(|b, _, _, _| {
                                if let Some(c) = &b.conversation().cancel {
                                    c.store(true, Ordering::Relaxed);
                                }
                            })),
                    ))
                });
        } else {
            if t.mode == Mode::Agent && !self.preferences.agent_full_access {
                let allowed = t.full_access;
                controls = controls.child(
                    ghost()
                        .px(px(6.))
                        .id("full")
                        .child(
                            icon("shield", if allowed { self.accent.light } else { MUTED })
                                .size(px(14.)),
                        )
                        .side_tip("full", self, cx, move || {
                            tooltip_label(
                                if allowed {
                                    "Turn off full access for this chat"
                                } else {
                                    "Allow full access for this chat"
                                },
                                FG,
                            )
                        })
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.chat_mut().menu = "";
                            if b.conversation().full_access {
                                b.chat_mut().full_access = false;
                                b.save_chat();
                            } else {
                                b.chat.target_id = b.conversation().id;
                                b.panel = "full-access".into();
                            }
                            b.hover_tip("full", false, cx);
                            cx.notify();
                        })),
                );
            }
            #[cfg(windows)]
            let controls = controls.child(div().flex_1()).child(self.microphone(cx));
            footer = footer.child(controls).child(
                primary(
                    self.accent,
                    button_base().size(px(32.)).rounded_full().px_0(),
                )
                .id("chat-send")
                .child(icon("send", self.accent.foreground()))
                .side_tip("chat-send", self, cx, || {
                    tooltip_label("Send (Ctrl + Enter)", FG)
                })
                .on_click(cx.listener(|b, _, _, cx| b.send_chat(cx))),
            );
        }
        compose = compose.child(footer);
        let mut refs = row().gap(px(8.)).flex_wrap();
        let mut has_refs = false;
        for (index, link) in t
            .links
            .iter()
            .enumerate()
            .filter(|(_, s)| picker::group(s) == "chat-pr")
        {
            let url = link.clone();
            refs = refs.child(
                row()
                    .gap(px(4.))
                    .id(("composer-pr", index))
                    .cursor_pointer()
                    .child(icon("pr", 0xb493fa).size(px(14.)))
                    .child(
                        label(context::display(link), self.accent.light, 12.)
                            .hover(|s| s.underline()),
                    )
                    .on_click(cx.listener(move |b, _, _, cx| b.open_target(&url, cx))),
            );
            has_refs = true;
        }
        if has_refs {
            area = area.child(refs);
        }
        if !t.notice.is_empty() {
            area = area.child(muted(t.notice.clone()));
        }
        if let Some(start) = t.shake
            && !cx.reduce_motion()
        {
            let progress = start.elapsed().as_secs_f32() / 0.30;
            if progress < 1. {
                let offset = 4. * (1. - progress) * (progress * std::f32::consts::TAU * 2.).sin();
                compose = compose.relative().left(px(offset));
                window.request_animation_frame();
            }
        }
        area = area.child(compose);
        col().child(
            div()
                .id("composer-height")
                .max_h(px((height - 110.).max(176.)))
                .overflow_y_scroll()
                .child(area),
        )
    }
    pub(super) fn scroll_chat_end(&self) {
        if let Some(page) = self.tabs.current() {
            let scroll = &page.scroll;
            scroll.set_offset(gpui::point(px(0.), -scroll.max_offset().y));
            scroll.scroll_to_bottom()
        }
    }
    fn recent_menu(&self, chat: &Thread, cx: &mut Context<Self>) -> Div {
        let id = chat.id;
        let mut menu =
            select_list("recent-menu", 196.).on_mouse_down_out(cx.listener(|b, _, _, cx| {
                if b.chat.draft.menu == "recent" {
                    b.chat.draft.menu = "";
                    cx.notify();
                }
            }));
        for (key, glyph, caption) in [
            ("pin", "pin", if chat.pinned { "Unpin" } else { "Pin" }),
            ("rename", "pencil", "Rename"),
            ("delete", "trash", "Delete"),
        ] {
            let disabled = key == "delete" && chat.busy;
            let color = if key == "delete" { RED } else { FG };
            menu = menu.child(
                select_option(key, false)
                    .child(icon(glyph, color).size(px(14.)))
                    .child(label(caption, color, 13.))
                    .when(disabled, |el| el.opacity(0.45).cursor_default())
                    .when(!disabled, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| b.chat_action(id, key, cx)))
                    }),
            );
        }
        div().absolute().child(
            gpui::deferred(
                gpui::anchored()
                    .position(self.chat.menu_position)
                    .snap_to_window_with_margin(px(8.))
                    .child(motion::dialog(menu, true)),
            )
            .with_priority(3),
        )
    }
    fn chat_action(&mut self, id: u64, action: &str, cx: &mut Context<Self>) {
        self.chat_mut().menu = "";
        self.chat.target_id = id;
        let Some(t) = self.chat.get_mut(id) else {
            return;
        };
        match action {
            "pin" => {
                t.pinned = !t.pinned;
                self.save_chat();
            }
            "delete" if !t.busy => {
                self.panel = "delete-chat".into();
            }
            "rename" => {
                self.chat.rename = t.title.clone();
                self.panel = "rename-chat".into();
                self.autofocus = Some(Field::ChatTitle);
            }
            _ => {}
        }
        cx.notify();
    }
    pub(crate) fn confirm_chat_name(&mut self, cx: &mut Context<Self>) {
        let name = title(&self.chat.rename);
        if self.panel != "rename-chat" || name.is_empty() {
            return;
        }
        let id = self.chat.target_id;
        if let Some(t) = self.chat.get_mut(id) {
            t.title = name.clone();
            self.tabs.rename_chat(id, name);
            self.save_chat();
        }
        self.action("close", cx);
    }
    pub(crate) fn rename_chat_panel(&self, cx: &mut Context<Self>) -> Div {
        let panel = dialog_card()
            .w(px(440.))
            .child(heading("Rename chat"))
            .child(self.input(Field::ChatTitle))
            .child(
                row()
                    .justify_end()
                    .gap(px(CONTROL_GAP))
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel-name")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        primary(self.accent, button("Save"))
                            .id("save-name")
                            .when(self.chat.rename.trim().is_empty(), |el| {
                                el.opacity(0.45).cursor_default()
                            })
                            .on_click(cx.listener(|b, _, _, cx| b.confirm_chat_name(cx))),
                    ),
            );
        centered_dialog(panel)
    }
    pub(crate) fn delete_chat_panel(&self, cx: &mut Context<Self>) -> Div {
        let id = self.chat.target_id;
        let Some(t) = self.chat.get(id) else {
            return div();
        };
        let panel = dialog_card()
            .w(px(440.))
            .child(heading("Delete chat?"))
            .child(label(t.title.clone(), FG, 14.).truncate())
            .child(muted(
                "This permanently deletes the local conversation history.",
            ))
            .when_some(t.tree.as_ref(), |el, tree| {
                el.child(muted(format!(
                    "Files and branch will remain. Manage the worktree with Git at {}",
                    tree.path.display()
                )))
            })
            .child(
                row()
                    .justify_end()
                    .gap(px(CONTROL_GAP))
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel-delete-chat")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        button("Delete chat")
                            .id("confirm-delete-chat")
                            .text_color(rgb(0xffffff))
                            .bg(rgb(0x902d2a))
                            .hover(|s| s.bg(rgb(0xb13734)))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                if b.panel != "delete-chat" || b.chat.target_id != id {
                                    return;
                                }
                                b.action("close", cx);
                                match b.chat.delete_thread(id) {
                                    Ok(true) => b.tabs.close_chat(id),
                                    Ok(false) => (),
                                    Err(_) => b.error = Some("Could not delete chat history."),
                                }
                                cx.notify()
                            })),
                    ),
            );
        centered_dialog(panel)
    }
    pub(super) fn chat_icon(
        &self,
        key: &'static str,
        glyph: &'static str,
        title: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        ghost()
            .size(px(28.))
            .px_0()
            .id(key)
            .child(icon(glyph, MUTED).size(px(15.)))
            .side_tip(key, self, cx, || tooltip_label(title, FG))
            .on_click(cx.listener(move |b, _, _, cx| {
                let id = b.conversation().id;
                b.hover_tip(key, false, cx);
                b.chat_action(id, key, cx);
            }))
    }
    pub(crate) fn chat_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let mut page = col().w_full().max_w(px(820.)).mx_auto().gap(px(16.));
        if self.tabs.chat_id().is_some() && t.id == 0 {
            return page.child(muted(
                "This conversation is unavailable. Open Chat to start another.",
            ));
        }
        if t.id == 0 {
            let agents = self.agent_list(None, cx);
            let margin = if agents.is_some() { 12. } else { 56. };
            page = page.children(agents).child(
                col()
                    .items_center()
                    .mt(px(margin))
                    .gap(px(12.))
                    .child(icon("discussion", self.accent.light).size(px(28.)))
                    .child(
                        label("What can I help you with?", FG, 24.)
                            .line_height(px(32.))
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            );
            let mut examples = row().gap(px(8.)).flex_wrap().justify_center();
            for (i, (caption, prompt)) in [
                (
                    "Explain code",
                    "Explain how this code works and highlight the important dependencies.",
                ),
                ("Plan a change", "Help me plan the following change: "),
                (
                    "Find risks",
                    "Identify risks and missing tests in the selected code.",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                examples = examples.child(ghost().id(("sample", i)).child(caption).on_click(
                    cx.listener(move |b, _, _, cx| {
                        b.chat_mut().prompt = prompt.into();
                        b.autofocus = Some(Field::Prompt);
                        cx.notify();
                    }),
                ));
            }
            page = page.child(examples);
            for (pinned, heading) in [(true, "Pinned"), (false, "Recent chats")] {
                let mut threads = self
                    .chat
                    .store
                    .threads
                    .iter()
                    .filter(|t| t.pinned == pinned)
                    .peekable();
                if threads.peek().is_none() {
                    continue;
                }
                page = page.child(
                    label(heading, MUTED, 13.)
                        .mt(px(18.))
                        .font_weight(FontWeight::SEMIBOLD),
                );
                let mut list = card();
                for chat in threads {
                    let id = chat.id;
                    list = list.child(
                        row()
                            .id(gpui::SharedString::from(format!("recent-{id}")))
                            .p(px(12.))
                            .gap(px(10.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(HOVER)))
                            .on_mouse_down(
                                gpui::MouseButton::Right,
                                cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                                    b.chat.menu_position = e.position;
                                    b.chat.target_id = id;
                                    b.chat.draft.menu = "recent";
                                    cx.stop_propagation();
                                    cx.notify()
                                }),
                            )
                            .child(icon(if pinned { "pin" } else { "discussion" }, MUTED))
                            .child(
                                label(chat.title.clone(), FG, 14.)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .when(chat.busy, |el| el.child(dot(self.accent.light)))
                            .when_some(chat.project.as_ref(), |el, p| {
                                el.child(label(p.name.clone(), DIM, 12.).max_w(px(180.)).truncate())
                            })
                            .child(icon("right", DIM))
                            .on_click(cx.listener(move |b, _, _, cx| b.open_chat(id, cx))),
                    );
                }
                page = page.child(list);
            }
            if t.menu == "recent"
                && let Some(chat) = self.chat.get(self.chat.target_id)
            {
                page = page.child(self.recent_menu(chat, cx));
            }
            return page;
        }
        for (idx, turn) in t.turns.iter().enumerate() {
            if turn.user {
                page = page.child(
                    col()
                        .gap(px(8.))
                        .when(!turn.attachment_names.is_empty(), |bubble| {
                            let mut files = row().flex_wrap().gap(px(5.)).max_w_full();
                            for (i, name) in turn.attachment_names.iter().enumerate() {
                                let key = format!("sent-file-{}-{idx}-{i}", t.id);
                                files = files.child(
                                    row()
                                        .id(gpui::SharedString::from(key.clone()))
                                        .min_w_0()
                                        .max_w_full()
                                        .gap(px(5.))
                                        .rounded(px(6.))
                                        .bg(rgb(SURFACE))
                                        .px(px(7.))
                                        .py(px(4.))
                                        .child(icon("paperclip", self.accent.light).size(px(14.)))
                                        .child(
                                            label(name.clone(), FG, 12.)
                                                .min_w_0()
                                                .max_w(px(220.))
                                                .truncate(),
                                        )
                                        .side_tip(key, self, cx, || {
                                            tooltip_label(name.clone(), FG)
                                        }),
                                );
                            }
                            bubble.child(files)
                        })
                        .child(label(turn.text.clone(), FG, 14.).whitespace_normal())
                        .bg(rgb(self.accent.dark))
                        .rounded(px(12.))
                        .py(px(10.))
                        .px(px(14.))
                        .max_w_full()
                        .ml_auto(),
                );
                if let Some(preview) = &turn.preview
                    && !(idx + 1 == t.turns.len() && t.cancel.is_some())
                {
                    page = page.child(preview.render(false));
                }
            } else {
                page = page.child(self.response(t, idx, cx));
            }
        }
        if t.busy && t.cancel.is_some() {
            page = page.child(self.response(t, t.turns.len(), cx));
            if let Some(preview) = t.turns.last().and_then(|turn| turn.preview.as_ref()) {
                page = page.child(preview.render(true));
            }
        }
        page
    }
}

#[test]
fn chat_sources_are_filtered_by_picker() {
    assert_eq!(
        source_url("a/r#12", Some(true)).as_deref(),
        Some("https://github.com/a/r/pull/12")
    );
    assert_eq!(
        source_url("a/r#12", Some(false)).as_deref(),
        Some("https://github.com/a/r/issues/12")
    );
    assert!(source_url("https://github.com/a/r/issues/12", Some(true)).is_none());
    assert!(source_url("https://github.com/a/r/pull/12", Some(false)).is_none());
    assert!(source_url("a/r", Some(true)).is_none());
    assert!(source_url("a/r/actions/runs/10", None).is_some());
}

#[derive(Default)]
struct Table {
    align: Vec<pulldown_cmark::Alignment>,
    rows: Vec<Vec<String>>,
    cell: String,
}
impl Table {
    fn new(align: Vec<pulldown_cmark::Alignment>) -> Self {
        Self {
            align,
            ..Self::default()
        }
    }
    fn push(&mut self, event: pulldown_cmark::Event<'_>) {
        use pulldown_cmark::{Event, Tag, TagEnd};
        match event {
            Event::Start(Tag::TableHead | Tag::TableRow) => self.rows.push(vec![]),
            Event::Start(Tag::TableCell) => self.cell.clear(),
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = self.rows.last_mut() {
                    row.push(std::mem::take(&mut self.cell))
                }
            }
            Event::Text(text) => self.cell.push_str(&text),
            Event::Code(text) => self.cell.push_str(&format!("`{text}`")),
            Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) => self.cell.push_str("**"),
            Event::Start(Tag::Emphasis) | Event::End(TagEnd::Emphasis) => self.cell.push('*'),
            Event::SoftBreak | Event::HardBreak => self.cell.push('\n'),
            Event::InlineHtml(tag) if matches!(tag.as_ref(), "<br>" | "<br/>" | "<br />") => {
                self.cell.push('\n')
            }
            _ => {}
        }
    }
    fn render(self, board: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        use pulldown_cmark::Alignment;
        let mut grid = col()
            .min_w(px(140. * self.align.len() as f32))
            .w_full()
            .flex_none();
        for (i, cells) in self.rows.into_iter().enumerate() {
            let mut line = div()
                .flex()
                .flex_none()
                .items_stretch()
                .when(i == 0, |el| {
                    el.bg(rgb(SURFACE)).font_weight(FontWeight::SEMIBOLD)
                })
                .when(i > 0, |el| el.border_t_1().border_color(rgb(LINE)));
            for (j, align) in self.align.iter().enumerate() {
                let content = cells.get(j).map(String::as_str).unwrap_or_default();
                let cell = col()
                    .min_w_0()
                    .flex_1()
                    .px(px(10.))
                    .py(px(7.))
                    .whitespace_normal()
                    .when(j > 0, |el| el.border_l_1().border_color(rgb(LINE)))
                    .when(*align == Alignment::Center, |el| el.text_center())
                    .when(*align == Alignment::Right, |el| el.text_right())
                    .child(markdown::selectable(
                        board,
                        &format!("{key}-{i}-{j}"),
                        content,
                        None,
                        cx,
                    ));
                line = line.child(cell);
            }
            grid = grid.child(line);
        }
        card().min_w_0().w_full().child(
            div()
                .id(gpui::SharedString::from(key.to_owned()))
                .overflow_x_scroll()
                .child(grid),
        )
    }
}
#[test]
fn markdown_table_keeps_headers_empty_cells_and_escaped_pipes() {
    use pulldown_cmark::{Options, Parser};
    let mut table = Table::default();
    for event in Parser::new_ext(
        "| A | B |\n|---|---:|\n| a\\|b | |\n| `x` | 2 |",
        Options::ENABLE_TABLES,
    ) {
        table.push(event);
    }
    assert_eq!(table.rows, [["A", "B"], ["a|b", ""], ["`x`", "2"]]);
}
