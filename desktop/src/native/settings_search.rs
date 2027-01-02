//! Finds settings by name or a related word across all tabs of the drawer.
use super::*;
use gpui::{Animation, AnimationExt};
use settings::Tab;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

const FLASH: Duration = Duration::from_millis(1800);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Setting {
    /// Matches the anchor around the setting in its tab.
    id: &'static str,
    title: &'static str,
    tab: Tab,
    /// Other words people look for.
    words: &'static str,
}

const SETTINGS: [Setting; 27] = {
    use Tab::*;
    const fn at(id: &'static str, title: &'static str, tab: Tab, words: &'static str) -> Setting {
        Setting {
            id,
            title,
            tab,
            words,
        }
    }
    [
        at(
            "theme",
            "Theme",
            Appearance,
            "dark light white mode system color appearance",
        ),
        at(
            "accent",
            "Accent color",
            Appearance,
            "colour theme green blue violet purple orange yellow pink highlight",
        ),
        at(
            "tray",
            "Keep running in tray when closed",
            Appearance,
            "background minimize close exit quit",
        ),
        at(
            "auto-update",
            "Check for updates automatically",
            Appearance,
            "version upgrade release install",
        ),
        at(
            "gh-images",
            "Load GitHub images",
            Appearance,
            "pictures media screenshots avatars",
        ),
        at(
            "external-images",
            "Load external images",
            Appearance,
            "pictures media privacy ip address tracking",
        ),
        at(
            "animate-gifs",
            "Play animated GIFs",
            Appearance,
            "motion animation pictures media autoplay",
        ),
        at(
            "image-cache",
            "Image cache",
            Appearance,
            "clear storage disk space delete media",
        ),
        at(
            "settings-file",
            "Settings file",
            Appearance,
            "folder location export import backup move portable json",
        ),
        at(
            "sections",
            "Dashboard sections",
            Dashboard,
            "order reorder hide show reviews assigned pushes home",
        ),
        at(
            "sort",
            "Sort within groups",
            Dashboard,
            "order priority recent activity oldest age",
        ),
        at(
            "blocked",
            "Move blocked issues to the bottom",
            Dashboard,
            "order sort blockers waiting",
        ),
        at(
            "drafts",
            "Hide draft pull requests",
            Dashboard,
            "pr wip filter",
        ),
        at(
            "bots",
            "Dependabot & Renovate",
            Dashboard,
            "bots dependency dependencies group hide pull requests",
        ),
        at(
            "exclusions",
            "Exclude from dashboard",
            Dashboard,
            "ignore hide mute repository repositories organization filter",
        ),
        at(
            "desktop-notifications",
            "Desktop notifications",
            Notifications,
            "toast banner popup alert windows macos system",
        ),
        at(
            "chat-done",
            "Chat response complete",
            Notifications,
            "sound show agent finished ai reply",
        ),
        at(
            "scan",
            "Scan directory",
            Repositories,
            "find local folder repository clone checkout git",
        ),
        at(
            "scan",
            "Locate folder",
            Repositories,
            "local repository path connect checkout git directory",
        ),
        at(
            "clone",
            "Clone from GitHub",
            Repositories,
            "repository download checkout git local",
        ),
        at(
            "providers",
            "AI providers",
            Ai,
            "chatgpt openai codex grok xai claude anthropic default connect sign in login account",
        ),
        at(
            "model",
            "Model",
            Ai,
            "ai gpt opus sonnet grok codex claude default chatgpt",
        ),
        at(
            "usage",
            "Subscription usage",
            Ai,
            "limits quota weekly hours remaining claude codex",
        ),
        at(
            "agent-access",
            "Full access by default in Agent mode",
            Ai,
            "permissions sandbox shield security approve commands network",
        ),
        at(
            "build-pass",
            "Build passed",
            Notifications,
            "sound audio workflow ci pipeline success",
        ),
        at(
            "merge-done",
            "Merge completed",
            Notifications,
            "sound audio pull request pr merged",
        ),
        at(
            "agent-ask",
            "Agent needs a decision",
            Notifications,
            "sound audio question permission approval ai input",
        ),
    ]
};

fn all() -> impl Iterator<Item = Setting> {
    SETTINGS.into_iter().chain(
        notifications::EVENTS
            .into_iter()
            .map(|(id, title)| Setting {
                id,
                title,
                tab: Tab::Notifications,
                words: match id {
                    "failed" => "sound show inbox ci build workflow actions error",
                    "review_requested" => "sound show inbox pr pull request reviewer",
                    "approved" | "changes" => "sound show inbox pr review",
                    "ready" => "sound show inbox pr green mergeable",
                    "comment" => "sound show inbox reply discussion",
                    "mention" => "sound show inbox ping team",
                    "dependency" => "sound show inbox dependabot renovate bots",
                    _ => "sound show inbox release discussion subscribed",
                },
            }),
    )
}

fn matches(query: &str, available: impl Fn(&Setting) -> bool) -> Vec<Setting> {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    if words.is_empty() {
        return vec![];
    }
    let mut hits: Vec<_> = all()
        .filter(available)
        .filter_map(|s| {
            let title = s.title.to_lowercase();
            let tab = s.tab.title().to_lowercase();
            let begins = |text: &str, w: &str| {
                text.split(|c: char| !c.is_alphanumeric())
                    .any(|t| t.starts_with(w))
            };
            let rank = if title.starts_with(&query) {
                0
            } else if words.iter().all(|w| begins(&title, w)) {
                1
            } else if words.iter().all(|w| title.contains(w)) {
                2
            } else if words
                .iter()
                .all(|w| title.contains(w) || begins(s.words, w) || begins(&tab, w))
            {
                3
            } else {
                return None;
            };
            Some((rank, s))
        })
        .collect();
    // Stable, so equal hits keep the order of the tabs.
    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, s)| s).collect()
}

#[derive(Default)]
pub(super) struct State {
    pub query: String,
    selected: usize,
    /// Scroll position of the open tab.
    pub scroll: gpui::ScrollHandle,
    results: gpui::ScrollHandle,
    found: Option<(&'static str, Instant)>,
    jump: Rc<Cell<bool>>,
    clear: Option<gpui::Task<()>>,
}
impl State {
    pub(super) fn active(&self) -> bool {
        !self.query.trim().is_empty()
    }
    pub(super) fn changed(&mut self) {
        self.selected = 0;
        self.results.set_offset(Default::default());
    }
}

impl Board {
    fn found_settings(&self) -> Vec<Setting> {
        #[cfg(any(windows, target_os = "macos"))]
        let tray = self.tray.is_some();
        #[cfg(not(any(windows, target_os = "macos")))]
        let tray = false;
        matches(&self.settings_search.query, |s| match s.id {
            "tray" => tray,
            "auto-update" => updates::supported(),
            "usage" => self.connected(&self.provider),
            _ => true,
        })
    }

    pub(super) fn show_settings_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.options_open = false;
        self.settings_tab = tab;
        self.settings_search.query.clear();
        self.settings_search.found = None;
        self.settings_search.scroll.set_offset(Default::default());
        if tab == Tab::Ai && !self.settings_loaded {
            self.settings_loaded = true;
            self.setting_request(json!({"action":"settings"}), cx);
        }
        cx.notify()
    }

    fn reveal_setting(&mut self, setting: Setting, cx: &mut Context<Self>) {
        self.show_settings_tab(setting.tab, cx);
        let search = &mut self.settings_search;
        search.found = Some((setting.id, Instant::now()));
        search.jump.set(true);
        let timer = cx.background_executor().timer(FLASH);
        search.clear = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |b, cx| {
                b.settings_search.found = None;
                b.settings_search.jump.set(false);
                cx.notify();
            });
        }));
    }

    pub(super) fn settings_search_key(
        &mut self,
        k: &gpui::Keystroke,
        typing: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.panel != "settings" {
            return false;
        }
        let shortcut =
            k.key == "f" && (k.modifiers.control || k.modifiers.platform) && !k.modifiers.alt;
        if shortcut {
            self.autofocus = Some(Field::SettingsSearch);
        } else if !typing || !self.settings_search.active() {
            return false;
        } else {
            let hits = self.found_settings();
            let search = &mut self.settings_search;
            match k.key.as_str() {
                "escape" => search.query.clear(),
                "up" => search.selected = search.selected.saturating_sub(1),
                "down" => search.selected = (search.selected + 1).min(hits.len().saturating_sub(1)),
                "enter" => {
                    if let Some(setting) = hits.get(search.selected).copied() {
                        self.reveal_setting(setting, cx)
                    }
                }
                _ => return false,
            }
            self.settings_search
                .results
                .scroll_to_item(self.settings_search.selected);
        }
        cx.notify();
        cx.stop_propagation();
        true
    }

    /// Wraps one setting so that a search result can scroll to it and highlight it.
    pub(super) fn setting(&self, id: &'static str, view: Div, cx: &App) -> Div {
        if !self
            .settings_search
            .found
            .is_some_and(|(found, at)| found == id && at.elapsed() < FLASH)
        {
            return view;
        }
        let jump = self.settings_search.jump.clone();
        let scroll = self.settings_search.scroll.clone();
        let light = self.accent.light;
        let glow = div()
            .absolute()
            .top(px(-5.))
            .bottom(px(-5.))
            .left(px(-7.))
            .right(px(-7.))
            .rounded(px(BUTTON_RADIUS))
            .border_1()
            .border_color(rgb(light))
            .bg(tinted(light, 26));
        view.relative()
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        if !jump.replace(false) {
                            return;
                        }
                        let page = scroll.bounds();
                        let offset = scroll.offset();
                        // Center it, but keep the top of a tall group in view.
                        let gap = ((page.size.height - bounds.size.height) / 2.).max(px(16.));
                        let y = offset.y - (bounds.top() - page.top() - gap);
                        scroll.set_offset(gpui::point(
                            offset.x,
                            y.clamp(-scroll.max_offset().y, px(0.)),
                        ));
                        window.request_animation_frame();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(if cx.reduce_motion() {
                glow.into_any_element()
            } else {
                glow.with_animation(
                    ("setting-found", id.len()),
                    Animation::new(FLASH),
                    |el, t| {
                        // Hold, then fade out.
                        el.opacity(((1. - t) / 0.45).min(1.))
                    },
                )
                .into_any_element()
            })
    }

    pub(super) fn settings_search_box(&self) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .max_w(px(280.))
            .child(self.input(Field::SettingsSearch))
    }

    pub(super) fn settings_results(&self, cx: &mut Context<Self>) -> Div {
        let hits = self.found_settings();
        if hits.is_empty() {
            return col()
                .flex_1()
                .items_center()
                .pt(px(72.))
                .gap(px(5.))
                .child(icon("search", MUTED).size(px(20.)))
                .child(label("No matching settings", FG, 14.).font_weight(FontWeight::SEMIBOLD))
                .child(label(
                    "Try another word, such as theme or sound.",
                    MUTED,
                    12.,
                ));
        }
        let mut list = col()
            .id("settings-results")
            .track_scroll(&self.settings_search.results)
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .p(px(14.))
            .gap(px(2.));
        for (i, setting) in hits.into_iter().enumerate() {
            let chosen = i == self.settings_search.selected;
            list = list.child(
                select_option(("settings-result", i), chosen)
                    .h(px(38.))
                    .justify_between()
                    .child(label(setting.title, FG, 13.).min_w_0().truncate())
                    .child(label(setting.tab.title(), MUTED, 12.).flex_none())
                    .on_click(cx.listener(move |b, _, _, cx| b.reveal_setting(setting, cx))),
            );
        }
        col().flex_1().min_h_0().child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn titles(query: &str) -> Vec<&'static str> {
        matches(query, |_| true).iter().map(|s| s.title).collect()
    }

    #[test]
    fn names_come_before_synonyms_and_other_tabs() {
        assert_eq!(titles("  THEME ")[0], "Theme");
        assert_eq!(titles("dark"), ["Theme"]);
        assert_eq!(titles("toast"), ["Desktop notifications"]);
        assert!(titles("sound").contains(&"Mentions"));
        assert_eq!(titles("draft")[0], "Hide draft pull requests");
        assert_eq!(titles("anthropic"), ["AI providers"]);
        // Every word has to match, in any order.
        assert_eq!(titles("images external"), ["Load external images"]);
        assert!(titles("notifications mention").contains(&"Mentions"));
        assert!(titles("theme zebra").is_empty());
        assert!(titles(" ").is_empty());
    }

    #[test]
    fn unavailable_settings_stay_hidden() {
        assert_eq!(titles("tray").len(), 1);
        assert!(matches("tray", |s| s.id != "tray").is_empty());
    }

    #[test]
    fn a_new_query_starts_at_the_first_result() {
        let mut b = Board::default();
        b.settings_search.selected = 4;
        b.settings_search.query = "sound".into();
        assert!(b.settings_search.active());
        b.settings_search.changed();
        assert_eq!(b.settings_search.selected, 0);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop"]
fn results_scroll_to_their_setting() {
    // Only the drawer, so that no account or cache is opened.
    struct Drawer(gpui::Entity<Board>);
    impl Render for Drawer {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |b, cx| {
                b.sync_fields(window, cx);
                div()
                    .size_full()
                    .bg(rgb(BG))
                    .text_color(rgb(FG))
                    .track_focus(b.focus.as_ref().unwrap())
                    .child(b.settings_drawer(window.viewport_size().width, cx))
            })
        }
    }
    gpui_platform::application().run(|cx| {
        textfield::bind_keys(cx);
        let board = cx.new(|cx| {
            let mut board = Board {
                focus: Some(cx.focus_handle()),
                panel: "settings".into(),
                ..Default::default()
            };
            board.init_fields(cx);
            board.settings_search.query = "merge completed".into();
            board
        });
        let view = board.clone();
        cx.open_window(
            WindowOptions {
                focus: false,
                window_bounds: Some(WindowBounds::centered(None, size(px(900.), px(480.)), cx)),
                ..Default::default()
            },
            move |_, cx| {
                cx.new(|cx| {
                    cx.observe(&view, |_, _, cx| cx.notify()).detach();
                    Drawer(view)
                })
            },
        )
        .detach_and_log_err(cx);
        cx.spawn(async move |cx| {
            let executor = cx.background_executor().clone();
            let wait = |ms| executor.timer(Duration::from_millis(ms));
            wait(1500).await;
            board.update(cx, |b, cx| {
                let key = gpui::Keystroke::parse("enter").unwrap();
                assert!(b.settings_search_key(&key, true, cx));
                assert!(b.settings_tab == Tab::Notifications && !b.settings_search.active());
                assert!(b.settings_search.jump.get());
            });
            wait(900).await;
            board.update(cx, |b, _| {
                let y = b.settings_search.scroll.offset().y;
                assert!(!b.settings_search.jump.get() && y < px(-100.), "{y:?}");
            });
            wait(2000).await;
            board.update(cx, |b, cx| {
                assert!(b.settings_search.found.is_none());
                b.settings_search.query = "sound".into();
                cx.notify();
            });
            wait(2000).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
