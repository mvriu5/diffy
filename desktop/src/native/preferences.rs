use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_skips_duplicates_and_inherited_exclusions() {
        let mut prefs = Preferences::default();
        prefs.excluded.extend(["org".into(), "other/app".into()]);
        let repos = ["ORG/lib", "Other/app", "Other/Test", "other/test", ""];
        assert_eq!(
            prefs.exclusion_choices(repos.into_iter()),
            BTreeSet::from(["other".into(), "other/test".into()])
        );
        prefs.excluded.remove("org");
        assert!(
            prefs
                .exclusion_choices(repos.into_iter())
                .contains("org/lib")
        );
    }
    #[test]
    fn drag_sections_preserves_neighbor_order_and_visibility() {
        use Section::*;
        let mut prefs = Preferences::default();
        prefs.hidden.insert(Reviews);
        prefs.move_section(1, 3);
        assert!(prefs.order == [Pushes, Assigned, Other, Reviews]);
        prefs.move_section(3, 1);
        prefs.move_section(1, 1);
        prefs.move_section(0, 3);
        prefs.move_section(2, 0);
        assert!(prefs.order == [Pushes, Reviews, Assigned, Other]);
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert!(loaded.order == prefs.order && !loaded.show(Reviews));
    }
    #[test]
    fn saves_and_reopens_preferences() {
        let file = std::env::temp_dir().join(format!(
            "diffy-prefs-{}-{}.json",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        let mut p = Preferences::default();
        portable::File::default().write(&file).unwrap();
        p.order = [
            Section::Other,
            Section::Reviews,
            Section::Pushes,
            Section::Assigned,
        ];
        p.hidden.insert(Section::Pushes);
        p.sort = Sort::Age;
        p.theme = Theme::White;
        p.muted.insert("comment".into());
        portable::File {
            preferences: p,
            ..Default::default()
        }
        .write(&file)
        .unwrap();
        let loaded = portable::File::read(&file)
            .unwrap()
            .preferences
            .normalized();
        std::fs::remove_file(file).unwrap();
        assert_eq!(loaded.theme, Theme::White);
        assert!(
            loaded.order
                == [
                    Section::Pushes,
                    Section::Other,
                    Section::Reviews,
                    Section::Assigned
                ]
        );
        assert!(loaded.show(Section::Pushes));
        assert!(loaded.sort == Sort::Age && loaded.muted.contains("comment"));
    }
    #[test]
    fn older_files_enable_desktop_notifications() {
        let old: Preferences = serde_json::from_str(r#"{"chat_sound":false}"#).unwrap();
        assert!(old.desktop_notifications && !old.chat_sound);
        let off: Preferences = serde_json::from_str(r#"{"desktop_notifications":false}"#).unwrap();
        assert!(!off.desktop_notifications);
    }
    #[test]
    fn round_trip_and_filter_without_mutating_source() {
        let mut b = Board::default();
        b.preferences.order.swap(1, 2);
        b.preferences
            .excluded
            .extend(["org".into(), "other/app".into()]);
        b.preferences.bots = Bots::Hide;
        b.preferences.drafts = true;
        b.preferences.hidden.insert(Section::Other);
        b.preferences.sounds.insert("mention".into());
        let raw = serde_json::to_vec(&b.preferences).unwrap();
        b.preferences = serde_json::from_slice(&raw).unwrap();
        assert!(b.preferences.order[1] == Section::Assigned);
        assert!(b.preferences.sounds.contains("mention"));
        let pull = |repo: &str, draft: bool, login: &str| {
            Arc::new(
                json!({"__typename":"PullRequest","repository":{"nameWithOwner":repo},"isDraft":draft,"author":{"login":login}}),
            )
        };
        let rows = vec![
            pull("ORG/lib", false, "a"),
            pull("Other/App", false, "a"),
            pull("Other/b", true, "a"),
            pull("Other/b", false, "renovate[bot]"),
            pull("Other/b", false, "dependabot"),
            pull("Org2/b", false, "a"),
        ];
        b.data = Arc::new(Overview {
            assigned: rows.clone(),
            reviews: rows,
            ..Default::default()
        });
        let result = b.dashboard_data();
        assert_eq!(result.assigned.len(), 1);
        assert_eq!(repo(&result.reviews[0]), "Org2/b");
        assert_eq!(b.data.reviews.len(), 6);
        b.preferences.hidden.insert(Section::Reviews);
        assert!(b.dashboard_data().reviews.is_empty());
    }
    #[test]
    fn sort_and_blockers() {
        let mut b = Board::default();
        let issue = |id: &str, created: &str, updated: &str, rank: &str, blocked: bool| {
            Arc::new(
                json!({"id":id,"createdAt":created,"updatedAt":updated,"projectItems":{"nodes":[{"priority":{"name":rank}}]},"blockedBy":{"nodes":if blocked{json!([{"state":"OPEN"}])}else{json!([])}}}),
            )
        };
        b.data = Arc::new(Overview {
            assigned: vec![
                issue("a", "2", "3", "", false),
                issue("b", "1", "2", "P1", false),
                issue("c", "3", "1", "P0", true),
            ],
            ..Default::default()
        });
        let order = |b: &Board| {
            b.dashboard_data()
                .assigned
                .iter()
                .map(|i| text(i, "id"))
                .collect::<String>()
        };
        assert_eq!(order(&b), "abc");
        b.preferences.sort = Sort::Age;
        assert_eq!(order(&b), "bac");
        b.preferences.sort = Sort::Priority;
        assert_eq!(order(&b), "cba");
        b.preferences.blocked_last = true;
        assert_eq!(order(&b), "bac");
    }
}

#[derive(Clone, Copy, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub(super) enum Section {
    Pushes,
    Reviews,
    Assigned,
    Other,
}
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
enum Sort {
    Priority,
    #[default]
    Activity,
    Age,
}
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
enum Bots {
    #[default]
    Group,
    Inline,
    Hide,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub theme: Theme,
    pub order: [Section; 4],
    hidden: HashSet<Section>,
    excluded: HashSet<String>,
    bots: Bots,
    drafts: bool,
    blocked_last: bool,
    sort: Sort,
    pub muted: HashSet<String>,
    pub sounds: HashSet<String>,
    pub desktop_notifications: bool,
    pub chat_sound: bool,
    pub close_to_tray: bool,
    pub automatic_updates: bool,
    pub agent_full_access: bool,
    pub github_images: bool,
    pub external_images: bool,
    pub animate_gifs: bool,
    pub split_diff: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            order: [
                Section::Pushes,
                Section::Reviews,
                Section::Assigned,
                Section::Other,
            ],
            hidden: Default::default(),
            excluded: Default::default(),
            bots: Default::default(),
            drafts: false,
            blocked_last: false,
            sort: Default::default(),
            muted: Default::default(),
            sounds: Default::default(),
            desktop_notifications: true,
            chat_sound: true,
            close_to_tray: false,
            automatic_updates: true,
            agent_full_access: false,
            github_images: true,
            external_images: false,
            animate_gifs: false,
            split_diff: false,
        }
    }
}
impl Preferences {
    fn move_section(&mut self, from: usize, to: usize) {
        if from == 0 || to == 0 || from >= self.order.len() || to >= self.order.len() {
            return;
        }
        if from < to {
            self.order[from..=to].rotate_left(1);
        } else if from > to {
            self.order[to..=from].rotate_right(1);
        }
    }
    pub(super) fn normalized(self) -> Self {
        let mut prefs = self;
        if prefs.order.into_iter().collect::<HashSet<_>>().len() != 4 {
            prefs.order = Self::default().order;
        }
        // Older versions allowed moving the push banner.
        if let Some(i) = prefs.order.iter().position(|s| *s == Section::Pushes) {
            prefs.order[..=i].rotate_right(1);
        }
        prefs.hidden.remove(&Section::Pushes);
        prefs
    }
    fn exclusion_choices<'a>(&'a self, repos: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
        let mut choices = BTreeSet::new();
        for name in repos.chain(self.excluded.iter().map(String::as_str)) {
            let Some((owner, project)) = name.split_once('/') else {
                continue;
            };
            if owner.is_empty() || project.is_empty() || self.excludes(owner) {
                continue;
            }
            choices.insert(owner.to_ascii_lowercase());
            if !self.excludes(name) {
                choices.insert(name.to_ascii_lowercase());
            }
        }
        choices
    }
    pub fn excludes(&self, name: &str) -> bool {
        let key = name.to_ascii_lowercase();
        self.excluded.contains(&key)
            || key
                .split_once('/')
                .is_some_and(|(owner, _)| self.excluded.contains(owner))
    }
    pub fn group_bots(&self) -> bool {
        self.bots == Bots::Group
    }
    pub fn show(&self, s: Section) -> bool {
        !self.hidden.contains(&s)
    }
    pub fn assigned_visible(&self, i: &V, viewer: &str) -> bool {
        self.visible(i)
            && self.show(if pr(i) || assigned_to(i, viewer) {
                Section::Assigned
            } else {
                Section::Other
            })
    }
    pub fn review_visible(&self, i: &V) -> bool {
        self.show(Section::Reviews) && self.visible(i)
    }
    fn visible(&self, item: &V) -> bool {
        !self.excludes(repo(item))
            && !(self.drafts && item["isDraft"] == true)
            && !(self.bots == Bots::Hide && dependency(item))
    }
}
fn priority(item: &V) -> u8 {
    match text(&item["projectItems"]["nodes"][0]["priority"], "name")
        .to_ascii_lowercase()
        .split_whitespace()
        .next()
        .unwrap_or("")
    {
        "p0" | "urgent" | "critical" => 0,
        "p1" | "high" => 1,
        "p2" | "medium" | "normal" => 2,
        "p3" | "low" => 3,
        "p4" | "lowest" => 4,
        _ => 5,
    }
}
impl Board {
    pub(super) fn dashboard_data(&self) -> Overview {
        let p = &self.preferences;
        let mut data = (*self.data).clone();
        let viewer = text(&data.viewer, "login");
        data.assigned.retain(|i| p.assigned_visible(i, viewer));
        data.reviews.retain(|i| p.review_visible(i));
        for list in [&mut data.assigned, &mut data.reviews] {
            list.sort_by_cached_key(|i| {
                let blocked = p.blocked_last && !pr(i) && !self.blockers_of(i).is_empty();
                let age = if p.sort == Sort::Age {
                    text(i, "createdAt")
                } else {
                    ""
                };
                (
                    blocked,
                    if p.sort == Sort::Priority {
                        priority(i)
                    } else {
                        0
                    },
                    age.is_empty(),
                    age.to_owned(),
                    std::cmp::Reverse(text(i, "updatedAt").to_owned()),
                )
            });
        }
        data
    }
    pub(super) fn apply_preference(
        &mut self,
        change: impl Fn(&mut Preferences),
        cx: &mut Context<Self>,
    ) {
        let old = (
            self.preferences.github_images,
            self.preferences.external_images,
            self.preferences.animate_gifs,
        );
        let previous = self.preferences.theme;
        change(&mut self.preferences);
        if self.preferences.theme != previous {
            self.life.theme = Some((std::time::Instant::now(), is_white()));
        }
        if old
            != (
                self.preferences.github_images,
                self.preferences.external_images,
                self.preferences.animate_gifs,
            )
        {
            self.reset_media(cx);
        }
        if portable::update(|file| file.preferences = self.preferences.clone()).is_err() {
            self.error = Some("Could not save preferences.");
        }
        if self.settings_tab == settings::Tab::Dashboard {
            self.filter = 0;
        } else {
            self.filter_notifications();
        }
        cx.notify()
    }
    pub(super) fn preference_button(
        &self,
        id: String,
        title: &str,
        active: bool,
        change: impl Fn(&mut Preferences) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        row()
            .id(gpui::SharedString::from(id))
            .flex_none()
            .h(px(27.))
            .min_w(px(44.))
            .px(px(9.))
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .bg(rgb(if active { self.accent.dark } else { SURFACE }))
            .border_color(rgb(if active { self.accent.base } else { LINE }))
            .child(label(
                title.to_owned(),
                if active { self.accent.light } else { MUTED },
                12.,
            ))
            .cursor_pointer()
            .hover(|s| s.border_color(rgb(MUTED)))
            .on_click(cx.listener(move |b, _, _, cx| {
                b.apply_preference(&change, cx);
            }))
    }
    pub(super) fn preference_toggle(
        &self,
        id: String,
        active: bool,
        change: impl Fn(&mut Preferences) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let changed = self
            .preference_changed
            .as_ref()
            .filter(|(key, _)| key == &id)
            .map(|(_, at)| *at);
        row()
            .id(gpui::SharedString::from(id.clone()))
            .flex_none()
            .w(px(44.))
            .h(px(27.))
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|el| el.bg(rgb(HOVER)))
            .child(motion::toggle(active, changed, self.accent))
            .on_click(cx.listener(move |b, _, _, cx| {
                b.preference_changed = Some((id.clone(), std::time::Instant::now()));
                b.apply_preference(&change, cx)
            }))
    }
    pub(super) fn notification_settings(&self, cx: &mut Context<Self>) -> Div {
        let mut list = settings::group().gap(px(8.)).child(
            pref_row("Events")
                .pb(px(8.))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(label("Show", MUTED, 12.).w(px(44.)).text_center())
                .child(label("Sound", MUTED, 12.).w(px(44.)).text_center()),
        );
        for (key, name) in notifications::EVENTS {
            let line = pref_row(name)
                .child(self.preference_toggle(
                    format!("show-{key}"),
                    !self.preferences.muted.contains(key),
                    move |p| toggle(&mut p.muted, key),
                    cx,
                ))
                .child(self.preference_toggle(
                    format!("sound-{key}"),
                    self.preferences.sounds.contains(key),
                    move |p| toggle(&mut p.sounds, key),
                    cx,
                ));
            list = list.child(self.setting(key, line, cx));
        }
        let line = pref_row("Chat response complete")
            .child(self.preference_toggle(
                "show-chat-done".into(),
                !self.preferences.muted.contains("chat-done"),
                |p| toggle(&mut p.muted, "chat-done"),
                cx,
            ))
            .child(self.preference_toggle(
                "sound-chat-done".into(),
                self.preferences.chat_sound,
                |p| p.chat_sound = !p.chat_sound,
                cx,
            ));
        list = list.child(self.setting("chat-done", line, cx));
        let desktop = settings::group()
            .gap(px(4.))
            .child(
                pref_row("Desktop notifications").child(self.preference_toggle(
                    "desktop-notifications".into(),
                    self.preferences.desktop_notifications,
                    |p| p.desktop_notifications = !p.desktop_notifications,
                    cx,
                )),
            )
            .child(
                label("Appear while another window is in front. Includes the events shown below and agents that need a decision.", MUTED, 12.)
                    .line_height(px(18.))
                    .whitespace_normal(),
            );
        let mut sounds = settings::group().child(pref_heading("Sound only"));
        for (key, name) in [
            ("build-pass", "Build passed"),
            ("merge-done", "Merge completed"),
            ("agent-ask", "Agent needs a decision"),
        ] {
            let line = pref_row(name).child(self.preference_toggle(
                format!("sound-{key}"),
                self.preferences.sounds.contains(key),
                move |p| toggle(&mut p.sounds, key),
                cx,
            ));
            sounds = sounds.child(self.setting(key, line, cx));
        }
        self.scroll_settings("event-settings", col().gap(px(14.))
            .child(heading("Notifications"))
            .child(self.setting("desktop-notifications", desktop, cx))
            .child(label("Show controls the inbox, badge and desktop notifications. Sounds play independently while Diffy is running.",MUTED,12.).whitespace_normal())
            .child(list).child(sounds))
    }
    fn exclusion_picker(&self, cx: &mut Context<Self>) -> Div {
        let open = self.options_open;
        let mut field = col().flex_none().child(
            select_box("exclude-picker", open, false)
                .child(label("Add repository or organization", MUTED, 13.))
                .child(motion::dropdown(open))
                .on_click(cx.listener(|b, _, _, cx| {
                    if !b.just_closed("exclude-picker") {
                        b.options_open = !b.options_open;
                        cx.notify()
                    }
                })),
        );
        if open {
            let names = self.preferences.exclusion_choices(
                self.data
                    .assigned
                    .iter()
                    .chain(&self.data.reviews)
                    .chain(self.tabs.items())
                    .map(|i| repo(i))
                    .chain(self.pushes.iter().map(|p| p.repo.as_str())),
            );
            let mut options = col()
                .id("exclude-options")
                .max_h(px(224.))
                .overflow_y_scroll();
            if names.is_empty() {
                options =
                    options.child(label("No more repositories available.", MUTED, 13.).p(px(8.)));
            }
            for (idx, name) in names.into_iter().enumerate() {
                options = options.child(
                    select_option(("exclude", idx), false)
                        .child(
                            label(exclusion_title(&name), FG, 13.)
                                .min_w_0()
                                .flex_1()
                                .truncate(),
                        )
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.options_open = false;
                            b.apply_preference(
                                |p| {
                                    p.excluded.insert(name.clone());
                                },
                                cx,
                            );
                        })),
                );
            }
            let popup = select_list("exclusions", 524.)
                .child(options)
                .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                    if b.options_open {
                        b.options_open = false;
                        b.note_closed("exclude-picker".into());
                        cx.notify();
                    }
                }));
            field = field.child(
                div().relative().h(px(0.)).child(
                    gpui::deferred(
                        gpui::anchored()
                            .position_mode(gpui::AnchoredPositionMode::Local)
                            .attach(
                                Bounds::new(
                                    gpui::point(px(0.), px(-INPUT_HEIGHT)),
                                    size(px(0.), px(INPUT_HEIGHT)),
                                ),
                                gpui::Anchor::BottomLeft,
                            )
                            .offset(gpui::point(px(0.), px(4.)))
                            .snap_to_window_with_margin(px(8.))
                            .child(motion::dialog(popup, true)),
                    )
                    .with_priority(2),
                ),
            );
        }
        field
    }
    pub(super) fn dashboard_settings(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.preferences;
        let mut list = settings::group().child(
            row()
                .justify_between()
                .child(pref_heading("Dashboard sections"))
                .child(label("Drag to reorder", MUTED, 12.)),
        );
        let mut sections = col().flex_none();
        let accent = self.accent.light;
        for (idx, section) in p.order.into_iter().enumerate().skip(1) {
            let switch = self.preference_toggle(
                format!("section-{}", section as usize),
                !p.hidden.contains(&section),
                move |p| {
                    if !p.hidden.remove(&section) {
                        p.hidden.insert(section);
                    }
                },
                cx,
            );
            let line = row()
                .id(("section-drop", idx))
                .h(px(37.))
                .flex_none()
                .border_t_2()
                .border_b_2()
                .border_color(rgb(SURFACE))
                .drag_over(move |style, from: &usize, _, _| {
                    if *from < idx {
                        style.border_t(px(0.)).pt(px(2.)).border_color(rgb(accent))
                    } else if *from > idx {
                        style.border_b(px(0.)).pb(px(2.)).border_color(rgb(accent))
                    } else {
                        style
                    }
                })
                .on_drop(cx.listener(move |b, from: &usize, _, cx| {
                    if *from != idx {
                        b.apply_preference(|prefs| prefs.move_section(*from, idx), cx);
                    }
                }))
                .child(
                    section_handle(section)
                        .id(("section-drag", idx))
                        .flex_1()
                        .cursor(gpui::CursorStyle::OpenHand)
                        .hover(|style| style.bg(rgb(HOVER)))
                        .on_drag(idx, move |_, _, _, cx| cx.new(|_| SectionPreview(section))),
                )
                .child(switch);
            sections = sections.child(line);
        }
        list = list.child(sections);
        let mut sorts = row().gap(px(6.));
        for (mode, name) in [
            (Sort::Priority, "Priority"),
            (Sort::Activity, "Recent activity"),
            (Sort::Age, "Oldest first"),
        ] {
            sorts = sorts.child(self.preference_button(
                format!("sort-{name}"),
                name,
                p.sort == mode,
                move |p| p.sort = mode,
                cx,
            ));
        }
        let mut bots = row().gap(px(6.));
        for (mode, name) in [
            (Bots::Group, "Group"),
            (Bots::Inline, "Show individually"),
            (Bots::Hide, "Hide"),
        ] {
            bots = bots.child(self.preference_button(
                format!("bot-{name}"),
                name,
                p.bots == mode,
                move |p| p.bots = mode,
                cx,
            ));
        }
        let sorting = settings::group()
            .child(
                self.setting(
                    "sort",
                    col()
                        .gap(px(10.))
                        .child(pref_heading("Sort within groups"))
                        .child(sorts),
                    cx,
                ),
            )
            .when(p.sort == Sort::Priority, |l| {
                l.child(
                    label(
                        "Uses the GitHub Projects Priority field. Unranked items come last.",
                        MUTED,
                        12.,
                    )
                    .whitespace_normal(),
                )
            })
            .child(self.setting(
                "blocked",
                pref_row("Move blocked issues to the bottom").child(self.preference_toggle(
                    "blocked".into(),
                    p.blocked_last,
                    |p| p.blocked_last = !p.blocked_last,
                    cx,
                )),
                cx,
            ))
            .child(self.setting(
                "drafts",
                pref_row("Hide draft pull requests").child(self.preference_toggle(
                    "drafts".into(),
                    p.drafts,
                    |p| p.drafts = !p.drafts,
                    cx,
                )),
                cx,
            ))
            .child(
                self.setting(
                    "bots",
                    col()
                        .gap(px(10.))
                        .child(pref_heading("Dependabot & Renovate"))
                        .child(bots),
                    cx,
                ),
            );
        let mut exclusions = settings::group().child(pref_heading("Exclude from dashboard"));
        exclusions = exclusions.child(self.exclusion_picker(cx));
        for (index, name) in p
            .excluded
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .enumerate()
        {
            let name = name.clone();
            exclusions = exclusions.child(
                pref_row(&exclusion_title(&name)).child(
                    dismiss()
                        .id(("remove-exclusion", index))
                        .side_tip(format!("remove-exclusion-{index}"), self, cx, || {
                            tooltip_label("Remove exclusion", FG)
                        })
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.apply_preference(
                                |prefs| {
                                    prefs.excluded.remove(&name);
                                },
                                cx,
                            );
                        })),
                ),
            );
        }
        self.scroll_settings(
            "dashboard-settings",
            col()
                .gap(px(14.))
                .child(self.setting("sections", list, cx))
                .child(sorting)
                .child(self.setting("exclusions", exclusions, cx)),
        )
    }
}
fn exclusion_title(name: &str) -> String {
    if name.contains('/') {
        name.to_owned()
    } else {
        format!("{name} (all repositories)")
    }
}
struct SectionPreview(Section);
impl Render for SectionPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        section_handle(self.0)
            .w(px(360.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(CONTROL_LINE))
            .shadow_md()
            .cursor(gpui::CursorStyle::ClosedHand)
    }
}
fn section_handle(section: Section) -> Div {
    let title = match section {
        Section::Pushes => "Recent pushes",
        Section::Assigned => "Assigned by repository",
        Section::Reviews => "Review requested",
        Section::Other => OTHER_ISSUES,
    };
    let grip = col().gap(px(2.)).children((0..3).map(|_| {
        row()
            .gap(px(2.))
            .children((0..2).map(|_| div().size(px(3.)).rounded_full().bg(rgb(MUTED))))
    }));
    row()
        .h(px(32.))
        .rounded(px(6.))
        .px(px(8.))
        .gap(px(10.))
        .child(grip)
        .child(label(title, FG, 13.))
}
pub(super) fn pref_row(title: &str) -> Div {
    row().flex_none().gap(px(8.)).child(
        label(title.to_owned(), FG, 13.)
            .min_w_0()
            .flex_1()
            .truncate(),
    )
}
fn pref_heading(title: &str) -> Div {
    label(title.to_owned(), FG, 14.).font_weight(FontWeight::SEMIBOLD)
}
impl Board {
    fn scroll_settings(&self, id: &'static str, list: Div) -> Div {
        col().min_h_0().flex_1().child(
            col()
                .id(id)
                .track_scroll(&self.settings_search.scroll)
                .overflow_y_scroll()
                .min_h_0()
                .flex_1()
                .p(px(22.))
                .child(list.flex_none()),
        )
    }
}
