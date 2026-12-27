use super::*;

#[derive(Clone, PartialEq)]
enum Action {
    Open(String),
    Note(i64),
    Chat(u64),
    Section(usize),
    NewNote,
    Issue,
    Review,
    Settings,
    Refresh,
    Repositories,
}
struct Entry {
    kind: &'static str,
    title: String,
    key: String,
    body: Option<String>,
    action: Action,
}
fn page_size(height: gpui::Pixels) -> usize {
    // Include the section labels even on pages with mixed results.
    let available = f32::from(height) - 176.;
    (1..=9)
        .rev()
        .find(|&n| (38 * n + 24 * n.min(5)) as f32 <= available)
        .unwrap_or(1)
}

impl Entry {
    fn section(&self) -> &'static str {
        match self.kind {
            "Repository" => "Repositories",
            "Issue" | "PR" => "Issues & pull requests",
            "Note" => "Notes",
            "Chat" => "Chats",
            _ => "Commands",
        }
    }

    fn glyph(&self) -> &'static str {
        match self.kind {
            "PR" => "pr",
            "Issue" => "issue",
            "Repository" => "repo",
            "Note" => "note",
            "Chat" => "discussion",
            _ => "command",
        }
    }

    fn new(kind: &'static str, title: impl Into<String>, action: Action) -> Self {
        let title = title.into();
        Self {
            kind,
            key: title.to_lowercase(),
            title,
            body: None,
            action,
        }
    }
    fn with_body(mut self, body: &str) -> Self {
        self.body = Some(body.to_lowercase());
        self
    }
}

#[derive(Default)]
pub(super) struct State {
    pub query: String,
    entries: Vec<Entry>,
    hits: Vec<usize>,
    selected: usize,
}
impl State {
    fn filter(&mut self, chat: &chat::State) {
        let query = self.query.trim().to_lowercase();
        let commands = query.starts_with('>');
        let q = query.trim_start_matches('>').trim();
        let repos = q.starts_with("repo:");
        let q = q.strip_prefix("repo:").unwrap_or(q).trim();
        let words: Vec<_> = q.split_whitespace().collect();
        let mut chat_bodies = None;
        let mut results = [Vec::new(), Vec::new(), Vec::new()];
        for (i, e) in self.entries.iter_mut().enumerate() {
            if repos && e.kind != "Repository" {
                continue;
            }
            if commands && e.kind != "Command" {
                continue;
            }
            let rank = if e.key.starts_with(q) {
                0
            } else if words.iter().all(|w| e.key.contains(w)) {
                1
            } else {
                // Build a chat's full-text index only when its title isn't enough.
                if let Action::Chat(id) = e.action
                    && e.body.is_none()
                {
                    let bodies = chat_bodies.get_or_insert_with(|| {
                        chat.searchable()
                            .map(|(id, _, body)| (id, body))
                            .collect::<std::collections::HashMap<_, _>>()
                    });
                    e.body = bodies.remove(&id).map(|body| body());
                }
                let Some(body) = &e.body else { continue };
                if !words.iter().all(|w| e.key.contains(w) || body.contains(w)) {
                    continue;
                }
                2
            };
            results[rank].push(i);
        }
        // Order sections by their best hit, then preserve relevance within each one.
        let mut sections: Vec<(&str, Vec<usize>)> = Vec::new();
        for i in results.into_iter().flatten() {
            let section = self.entries[i].section();
            if let Some((_, hits)) = sections.iter_mut().find(|(name, _)| *name == section) {
                hits.push(i);
            } else {
                sections.push((section, vec![i]));
            }
        }
        self.hits = sections.into_iter().flat_map(|(_, hits)| hits).collect();
        self.selected = 0;
    }
    fn shift(&mut self, n: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(n)
            .min(self.hits.len().saturating_sub(1));
    }
    fn current(&self) -> Option<&Entry> {
        self.hits.get(self.selected).map(|i| &self.entries[*i])
    }
}
impl Board {
    pub(super) fn visit_section(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.local_profile() && matches!(index, 0 | 2 | 3) {
            return;
        }
        if index == 4 {
            self.resume_chat(cx);
            return;
        }
        self.tabs.visit(None);
        self.tab = index;
        self.panel.clear();
        if index == profile::PAGE {
            self.close_notifications(cx);
            self.load_profile(false, cx);
        }
        if index == 2 {
            self.jobs.filter = None;
            self.load_runs(cx)
        }
        if index == docker::PAGE {
            self.refresh_docker(cx);
        }
        cx.notify()
    }
    pub(super) fn show_palette(&mut self, cx: &mut Context<Self>) {
        if !self.panel.is_empty() || self.api.is_none() || self.edits.open.is_some() {
            return;
        }
        self.close_notifications(cx);
        self.dismiss_chat_popup(cx);
        self.palette = State::default();
        self.panel = "palette".into();
        self.autofocus = Some(Field::Palette);
        self.index_palette();
        self.load_catalog(String::new(), cx);
        cx.notify()
    }
    pub(super) fn index_palette(&mut self) {
        let old = self.palette.current().map(|e| e.action.clone());
        let mut entries = Vec::new();
        for (name, action) in [
            ("New note", Action::NewNote),
            ("Create issue", Action::Issue),
            ("New chat", Action::Section(4)),
            ("Switch repository", Action::Repositories),
            ("Review next PR", Action::Review),
            ("Open settings", Action::Settings),
            ("Refresh", Action::Refresh),
            ("Dashboard", Action::Section(0)),
            ("Profile", Action::Section(profile::PAGE)),
            ("Actions", Action::Section(2)),
            ("Notes", Action::Section(5)),
            ("Hatch", Action::Section(docker::PAGE)),
        ] {
            if matches!(action, Action::Review) && self.data.reviews.is_empty() {
                continue;
            }
            entries.push(Entry::new("Command", name, action))
        }
        let mut urls = HashSet::new();
        let mut repos = std::collections::BTreeSet::new();
        for item in self.note_candidates() {
            let url = text(item, "url");
            let Some(target) = tabs::Target::parse(url) else {
                continue;
            };
            if !url.starts_with("https://github.com/") || !urls.insert(url) {
                continue;
            }
            repos.insert(target.path.clone());
            if let Some(n) = target.number {
                let title = format!("{} #{}  {}", target.path, n, text(item, "title"));
                entries.push(
                    Entry::new(
                        if target.pull { "PR" } else { "Issue" },
                        title,
                        Action::Open(url.into()),
                    )
                    .with_body(&format!(
                        "{}#{} {} {}",
                        target.path,
                        n,
                        url,
                        text(&item["author"], "login")
                    )),
                );
            }
        }
        repos.extend(
            self.chat
                .project_names()
                .filter(|n| n.contains('/'))
                .map(str::to_owned),
        );
        for repo in repos {
            entries.push(Entry::new(
                "Repository",
                &repo,
                Action::Open(format!("https://github.com/{repo}")),
            ))
        }
        for (id, title, body) in self.notes.searchable() {
            entries.push(Entry::new("Note", title, Action::Note(id)).with_body(body))
        }
        for (id, title, _) in self.chat.searchable() {
            entries.push(Entry::new("Chat", title, Action::Chat(id)))
        }
        if self.local_profile() {
            entries.retain(|entry| {
                matches!(
                    entry.action,
                    Action::NewNote
                        | Action::Note(_)
                        | Action::Chat(_)
                        | Action::Settings
                        | Action::Section(4 | 5 | docker::PAGE | profile::PAGE)
                )
            });
        }
        self.palette.entries = entries;
        self.filter_palette();
        if let Some(old) = old
            && let Some(i) = self
                .palette
                .hits
                .iter()
                .position(|&i| self.palette.entries[i].action == old)
        {
            self.palette.selected = i;
        }
    }
    pub(super) fn filter_palette(&mut self) {
        self.palette.filter(&self.chat)
    }
    fn run_palette(&mut self, cx: &mut Context<Self>) {
        if self.panel != "palette" {
            return;
        }
        let Some(e) = self.palette.current() else {
            return;
        };
        let action = e.action.clone();
        let title = e.title.clone();
        self.panel.clear();
        self.palette = State::default();
        match action {
            Action::Open(url) => self.open_target(&url, TabMode::Foreground, cx),
            Action::Note(id) => self.tabs.open_note(id, title),
            Action::Chat(id) => self.open_chat(id, TabMode::Foreground, cx),
            Action::Issue => self.action("plus", cx),
            Action::NewNote => self.create_note(cx),
            Action::Section(4) => self.new_chat(cx),
            Action::Section(i) => self.visit_section(i, cx),
            Action::Settings => self.action("settings", cx),
            Action::Refresh => self.manual_refresh(cx),
            Action::Repositories => {
                self.panel = "palette".into();
                self.autofocus = Some(Field::Palette);
                self.palette.query = "repo: ".into();
                self.index_palette()
            }
            Action::Review => {
                if let Some(item) = self.next_review().cloned() {
                    self.open_review(item, TabMode::Foreground, cx)
                }
            }
        }
        cx.notify()
    }
    pub(super) fn palette_key(
        &mut self,
        k: &gpui::Keystroke,
        height: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> bool {
        let shortcut =
            k.key == "k" && (k.modifiers.control || k.modifiers.platform) && !k.modifiers.alt;
        if self.panel != "palette" {
            if !shortcut || !self.panel.is_empty() {
                return false;
            }
            self.show_palette(cx)
        } else {
            match k.key.as_str() {
                "escape" => {
                    self.panel.clear();
                    self.palette = State::default();
                }
                "up" => self.palette.shift(-1),
                "down" => self.palette.shift(1),
                "pageup" => self.palette.shift(-(page_size(height) as isize)),
                "pagedown" => self.palette.shift(page_size(height) as isize),
                "enter" => self.run_palette(cx),
                _ => return true,
            }
            cx.notify()
        }
        cx.stop_propagation();
        true
    }
    pub(super) fn palette_panel(
        &self,
        viewport: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = &self.palette;
        let count = s.hits.len();
        let limit = page_size(viewport.height);
        let start = (s.selected / limit) * limit;
        let mut list = col().gap(px(2.));
        let mut section = None;
        for (i, &id) in s.hits.iter().enumerate().skip(start).take(limit) {
            let e = &s.entries[id];
            if section != Some(e.section()) {
                section = Some(e.section());
                list = list.child(
                    label(e.section(), MUTED, BADGE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .px(px(10.))
                        .line_height(px(22.)),
                );
            }
            list = list.child(
                row()
                    .id(("palette-result", i))
                    .on_middle(cx, move |b, cx| {
                        let Some(entry) = b.palette.entries.get(id) else {
                            return;
                        };
                        match entry.action.clone() {
                            Action::Open(url) => b.open_target(&url, TabMode::Background, cx),
                            Action::Note(id) => b.tabs.background_note(id, entry.title.clone()),
                            Action::Chat(id) => b.open_chat(id, TabMode::Background, cx),
                            Action::Review => {
                                if let Some(item) = b.next_review().cloned() {
                                    b.open_review(item, TabMode::Background, cx)
                                }
                            }
                            _ => {}
                        }
                    })
                    .h(px(36.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .gap(px(8.))
                    .when(i == s.selected, |el| el.bg(rgb(self.accent.dark)))
                    .when(i != s.selected, |el| el.hover(|el| el.bg(rgb(ACTIVE))))
                    .child(
                        icon(
                            e.glyph(),
                            if i == s.selected {
                                self.accent.light
                            } else {
                                MUTED
                            },
                        )
                        .size(px(15.))
                        .flex_none(),
                    )
                    .child(
                        label(e.title.clone(), FG, 13.)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .when_some(
                        match e.action {
                            Action::Issue if self.tab == 0 => Some("N"),
                            Action::Refresh => Some("R"),
                            Action::Repositories => Some("repo:"),
                            _ => None,
                        },
                        |el, key| el.child(keycap(key)),
                    )
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.palette.selected = i;
                        b.run_palette(cx)
                    })),
            );
        }
        if count == 0 {
            list = list.child(
                col()
                    .items_center()
                    .gap(px(5.))
                    .py(px(12.))
                    .child(motion::emblem("search", self.accent))
                    .child(heading("No matches"))
                    .child(label(
                        "Try a shorter search or type > for commands.",
                        MUTED,
                        13.,
                    )),
            )
        }
        let status = self.chat.catalog_status();
        let panel = dialog_card()
            .w(px(620.))
            .p(px(10.))
            .gap(px(8.))
            .max_w((viewport.width - px(36.)).max(px(300.)))
            .child(
                row()
                    .h(px(42.))
                    .gap(px(10.))
                    .px(px(8.))
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(icon("search", MUTED).flex_none())
                    .child(div().min_w_0().flex_1().child(self.input(Field::Palette)))
                    .child(
                        ghost()
                            .px(px(3.))
                            .child(keycap("Esc"))
                            .id("palette-close")
                            .on_click(cx.listener(|b, _, _, cx| {
                                b.panel.clear();
                                b.palette = State::default();
                                cx.notify()
                            })),
                    ),
            )
            .child(list)
            .when(status == Ok(true), |el| {
                el.child(label("Loading recent GitHub items…", MUTED, 12.))
            })
            .when_some(status.err(), |el, msg| {
                el.child(retry_row("catalog-retry", msg, cx, |b, cx| {
                    b.autofocus = Some(Field::Palette);
                    b.load_catalog(String::new(), cx)
                }))
            })
            .child(
                row()
                    .gap(px(8.))
                    .children(
                        [("↑ ↓", "Select"), ("Enter", "Open"), (">", "Commands")]
                            .into_iter()
                            .map(|(key, action)| {
                                row()
                                    .gap(px(5.))
                                    .child(keycap(key))
                                    .child(label(action, MUTED, 12.))
                            }),
                    )
                    .child(div().flex_1())
                    .child(label(
                        format!("{} / {}", (s.selected + 1).min(count), count),
                        MUTED,
                        12.,
                    ))
                    .child(ghost().child("‹").id("palette-prev").on_click(cx.listener(
                        move |b, _, _, cx| {
                            b.palette.shift(-(limit as isize));
                            cx.notify()
                        },
                    )))
                    .child(ghost().child("›").id("palette-next").on_click(cx.listener(
                        move |b, _, _, cx| {
                            b.palette.shift(limit as isize);
                            cx.notify()
                        },
                    ))),
            );
        centered_dialog(panel, cx)
    }
}

#[cfg(test)]
pub(super) fn sample(count: usize) -> State {
    State {
        entries: (0..count)
            .map(|i| Entry::new("Repository", format!("org/repo-{i}"), Action::Repositories))
            .collect(),
        query: "repo: org".into(),
        ..Default::default()
    }
}
#[cfg(test)]
impl State {
    pub(super) fn measure_filter(&mut self) -> usize {
        self.filter(&Default::default());
        self.hits.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_profile_keeps_chat_search_and_omits_github_commands() {
        let mut b = Board {
            api: Some(Arc::new(api::Backend::local())),
            ..Default::default()
        };
        b.chat.sample(42, 3);
        b.index_palette();
        let has = |action| b.palette.entries.iter().any(|entry| entry.action == action);
        assert!(has(Action::Chat(42)) && has(Action::Section(4)) && has(Action::Settings));
        assert!(!has(Action::Issue) && !has(Action::Repositories) && !has(Action::Section(0)));
    }

    #[test]
    fn chat_messages_are_indexed_only_for_full_text_search() {
        let mut b = Board::default();
        b.chat.sample(42, 3);
        b.index_palette();
        for query in ["", "> settings", "repo: app"] {
            b.palette.query = query.into();
            b.filter_palette();
            assert!(
                b.palette
                    .entries
                    .iter()
                    .find(|e| e.action == Action::Chat(42))
                    .unwrap()
                    .body
                    .is_none()
            );
        }
        b.palette.query = "MESSAGE **2**".into();
        b.filter_palette();
        assert!(b.palette.current().unwrap().action == Action::Chat(42));
        assert!(b.palette.current().unwrap().body.is_some());
    }
    #[test]
    fn search_ranks_titles_and_limits_commands() {
        let mut s = State {
            entries: vec![
                Entry::new("Command", "New note", Action::NewNote),
                Entry::new("Chat", "Debug", Action::Chat(1)).with_body("New note"),
                Entry::new("Note", "Note", Action::Note(1)),
            ],
            query: "NOTE".into(),
            ..Default::default()
        };
        s.filter(&Default::default());
        assert_eq!(s.hits, [2, 0, 1]);
        s.shift(9);
        assert_eq!(s.selected, 2);
        s.query = "> note".into();
        s.filter(&Default::default());
        assert_eq!(s.hits, [0]);
        assert_eq!(s.selected, 0);
        s.query = "absent".into();
        s.filter(&Default::default());
        s.shift(-1);
        assert!(s.current().is_none());
    }
    #[test]
    fn palette_fits_small_windows() {
        for height in [318., 360., 480., 640., 800.] {
            let count = page_size(px(height));
            assert!((1..=9).contains(&count));
            assert!(176. + (38 * count + 24 * count.min(5)) as f32 <= height);
        }
    }

    #[test]
    fn sections_follow_best_match_and_keyboard_order() {
        let mut s = State {
            entries: vec![
                Entry::new("Issue", "Fix logging", Action::Open(String::new())),
                Entry::new("Repository", "logging/lib", Action::Open(String::new())),
                Entry::new("PR", "Logging cleanup", Action::Open(String::new())),
            ],
            query: "logging".into(),
            ..Default::default()
        };
        s.filter(&Default::default());
        assert_eq!(s.hits, [1, 2, 0]);
        s.shift(2);
        assert_eq!(s.current().unwrap().kind, "Issue");
    }

    #[test]
    fn repositories_and_duplicate_github_items() {
        let item =
            Arc::new(json!({"url":"https://github.com/org/app/pull/42","title":"Fix login"}));
        let mut b = Board {
            data: Arc::new(Overview {
                assigned: vec![item.clone()],
                reviews: vec![item],
                ..Default::default()
            }),
            ..Default::default()
        };
        b.palette.query = "login #42".into();
        b.index_palette();
        assert_eq!(b.palette.hits.len(), 1);
        assert_eq!(b.palette.current().unwrap().kind, "PR");
        b.palette.query = "repo: app".into();
        b.filter_palette();
        assert_eq!(b.palette.hits.len(), 1);
        assert_eq!(b.palette.current().unwrap().title, "org/app");
    }
}
