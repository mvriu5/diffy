use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests {
    use super::*;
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
            "gitboard-prefs-{}-{}.json",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        let mut p = Preferences::default();
        p.save_to(&file).unwrap();
        p.order = [
            Section::Other,
            Section::Reviews,
            Section::Pushes,
            Section::Assigned,
        ];
        p.hidden.insert(Section::Pushes);
        p.sort = Sort::Age;
        p.muted.insert("comment".into());
        p.save_to(&file).unwrap();
        let loaded = Preferences::load_from(&file);
        std::fs::remove_file(file).unwrap();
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

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub order: [Section; 4],
    hidden: HashSet<Section>,
    excluded: HashSet<String>,
    bots: Bots,
    drafts: bool,
    blocked_last: bool,
    sort: Sort,
    pub muted: HashSet<String>,
    pub sounds: HashSet<String>,
    pub github_images: bool,
    pub external_images: bool,
    pub animate_gifs: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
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
            github_images: true,
            external_images: false,
            animate_gifs: false,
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
    fn path() -> Option<std::path::PathBuf> {
        Some(dirs::config_dir()?.join("Gitboard/preferences.json"))
    }
    pub fn load() -> Self {
        Self::path()
            .as_deref()
            .map(Self::load_from)
            .unwrap_or_default()
    }
    fn load_from(path: &std::path::Path) -> Self {
        let mut prefs: Self = std::fs::read(path)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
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
    fn save(&self) -> std::io::Result<()> {
        let path = Self::path().ok_or_else(|| std::io::Error::other("Missing config directory"))?;
        self.save_to(&path)
    }
    fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)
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
    fn apply_preference(&mut self, change: impl Fn(&mut Preferences), cx: &mut Context<Self>) {
        let old = (
            self.preferences.github_images,
            self.preferences.external_images,
            self.preferences.animate_gifs,
        );
        change(&mut self.preferences);
        if old
            != (
                self.preferences.github_images,
                self.preferences.external_images,
                self.preferences.animate_gifs,
            )
        {
            self.reset_media(cx);
        }
        if self.preferences.save().is_err() {
            self.error = Some("Could not save preferences.");
        }
        if self.settings_tab == settings::Tab::Dashboard {
            self.filter = 0;
        } else {
            self.filter_notifications();
        }
        cx.notify()
    }
    fn preference_button(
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
            .child(motion::toggle(active, changed))
            .on_click(cx.listener(move |b, _, _, cx| {
                b.preference_changed = Some((id.clone(), std::time::Instant::now()));
                b.apply_preference(&change, cx)
            }))
    }
    pub(super) fn notification_settings(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col().gap(px(8.)).child(
            pref_row("Events")
                .child(label("Show", MUTED, 12.).w(px(44.)).text_center())
                .child(label("Sound", MUTED, 12.).w(px(44.)).text_center()),
        );
        for (key, name) in notifications::EVENTS {
            list = list.child(
                pref_row(name)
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
                    )),
            );
        }
        list=list.child(label("Show controls the inbox and badge. Sound plays independently for new events while Gitboard is running.",MUTED,12.).whitespace_normal().mt(px(10.)));
        scroll_settings("event-settings", list)
    }
    pub(super) fn dashboard_settings(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.preferences;
        let mut list = col().gap(px(9.)).child(
            row()
                .justify_between()
                .child(pref_heading("Sections"))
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
                .border_color(rgb(BG))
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
        list = list
            .child(pref_heading("Sort within groups"))
            .child(sorts)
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
            .child(
                pref_row("Move blocked issues to the bottom").child(self.preference_toggle(
                    "blocked".into(),
                    p.blocked_last,
                    |p| p.blocked_last = !p.blocked_last,
                    cx,
                )),
            )
            .child(
                pref_row("Hide draft pull requests").child(self.preference_toggle(
                    "drafts".into(),
                    p.drafts,
                    |p| p.drafts = !p.drafts,
                    cx,
                )),
            )
            .child(pref_heading("Dependabot & Renovate"))
            .child(bots)
            .child(pref_heading("Exclude from dashboard"));
        let mut names = BTreeSet::new();
        for name in self
            .data
            .assigned
            .iter()
            .chain(&self.data.reviews)
            .map(|i| repo(i))
            .chain(self.pushes.iter().map(|p| p.repo.as_str()))
            .chain(p.excluded.iter().map(String::as_str))
        {
            if let Some((owner, _)) = name.split_once('/') {
                names.insert(owner.to_ascii_lowercase());
            }
            names.insert(name.to_ascii_lowercase());
        }
        if names.is_empty() {
            list = list.child(label(
                "Organizations and repositories appear after sync.",
                MUTED,
                12.,
            ));
        }
        for name in names {
            let title = if name.contains('/') {
                name.clone()
            } else {
                format!("{name} (all repositories)")
            };
            let excluded = p.excluded.contains(&name);
            let inherited = name
                .split_once('/')
                .is_some_and(|(owner, _)| p.excluded.contains(owner));
            if inherited {
                list = list.child(pref_row(&title).child(label("Excluded via owner", DIM, 12.)));
                continue;
            }
            list = list.child(pref_row(&title).child(self.preference_toggle(
                format!("exclude-{name}"),
                excluded,
                move |p| toggle(&mut p.excluded, &name),
                cx,
            )));
        }
        scroll_settings("dashboard-settings", list)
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
    label(title.to_owned(), FG, 14.)
        .font_weight(FontWeight::SEMIBOLD)
        .mt(px(8.))
}
fn scroll_settings(id: &'static str, list: Div) -> Div {
    col().min_h_0().flex_1().child(
        col()
            .id(id)
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .p(px(22.))
            .child(list.flex_none()),
    )
}
