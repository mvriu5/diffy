use super::*;
#[test]
fn filters_before_badge_and_only_alerts_on_changes() {
    let mut b = Board::default();
    let mut feed = json!([{"id":"1","updated_at":"a","reason":"team_mention"},{"id":"2","updated_at":"a","reason":"comment"}]);
    b.preferences.muted.insert("mention".into());
    b.update_unread(&feed);
    assert_eq!(nodes(&b.notifications.items).len(), 1);
    feed[0]["updated_at"] = json!("b");
    b.update_unread(&feed);
    assert!(b.bell_time.is_none());
    b.preferences.muted.clear();
    b.filter_notifications();
    assert_eq!(nodes(&b.notifications.items).len(), 2);
    b.update_unread(&feed);
    assert!(b.bell_time.is_none());
    feed[1]["updated_at"] = json!("b");
    b.update_unread(&feed);
    assert!(b.bell_time.is_some());
}
#[test]
fn pr_changes_are_not_repeated() {
    let mut b = Board::default();
    let mut data = Overview {
        viewer: json!({"login":"me"}),
        assigned: vec![Arc::new(
            json!({"id":"p","__typename":"PullRequest","author":{"login":"me"},"isDraft":false,"headRefOid":"a","mergeStateStatus":"CLEAN","commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]},"reviewDecision":"REVIEW_REQUIRED"}),
        )],
        reviews: vec![],
    };
    b.observe_pulls(&data);
    assert!(b.notifications.local.is_empty());
    Arc::make_mut(&mut data.assigned[0])["reviewDecision"] = json!("APPROVED");
    b.observe_pulls(&data);
    assert_eq!(b.notifications.local.len(), 2);
    b.notifications.local.clear();
    b.observe_pulls(&data);
    assert!(b.notifications.local.is_empty());
    let p = Arc::make_mut(&mut data.assigned[0]);
    p["reviewDecision"] = json!("CHANGES_REQUESTED");
    p["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] = json!("FAILURE");
    b.observe_pulls(&data);
    assert_eq!(b.notifications.local[0]["reason"], "changes");
    assert_eq!(b.notifications.local[1]["reason"], "failed");
}
pub(super) const EVENTS: [(&str, &str); 9] = [
    ("review_requested", "Review requested"),
    ("failed", "My pipeline failed"),
    ("approved", "Pull request approved"),
    ("ready", "Ready to merge"),
    ("changes", "Changes requested"),
    ("comment", "New comment"),
    ("mention", "Mentions"),
    ("dependency", "Dependency updates"),
    ("other", "Other GitHub notifications"),
];

static DUSK_SAMT: &[u8] = include_bytes!("../../assets/dusk-samt.wav");

pub(super) fn sound() {
    play(DUSK_SAMT)
}
pub(super) fn cue(kind: &str) {
    static BUILD: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    static MERGE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    static ASK: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let (slot, notes) = match kind {
        "build-pass" => (&BUILD, [523., 784.]),
        "merge-done" => (&MERGE, [659., 988.]),
        _ => (&ASK, [740., 554.]),
    };
    play(slot.get_or_init(|| chime(notes)))
}
fn chime(notes: [f32; 2]) -> Vec<u8> {
    let n = 8820u32;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + n * 2).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    for x in [16u32, 65537, 22050, 44100, 1048578] {
        wav.extend(x.to_le_bytes())
    }
    wav.extend(b"data");
    wav.extend((n * 2).to_le_bytes());
    for i in 0..n {
        let t = i as f32 / 22050.;
        let mut sample = 0.;
        for (j, hz) in notes.iter().enumerate() {
            let s = t - j as f32 * 0.095;
            if s >= 0. {
                sample +=
                    (s * std::f32::consts::TAU * hz).sin() * (s * 100.).min(1.) * (-16. * s).exp();
            }
        }
        wav.extend(((sample * 2750.) as i16).to_le_bytes());
    }
    wav
}
fn play(bytes: &'static [u8]) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Media::Audio::{
            PlaySoundA, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_NOSTOP,
        };
        // SAFETY: SND_MEMORY reads a complete WAV that stays alive for the entire process.
        unsafe {
            PlaySoundA(
                bytes.as_ptr(),
                std::ptr::null_mut(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT | SND_NOSTOP,
            );
        }
    }
    #[cfg(target_os = "macos")]
    std::thread::spawn(move || {
        use std::io::Write;
        let Ok(mut file) = tempfile::Builder::new().suffix(".wav").tempfile() else {
            return;
        };
        if file.write_all(bytes).is_err() {
            return;
        }
        let _ = std::process::Command::new("/usr/bin/afplay")
            .arg(file.path())
            .status();
    });
}
fn category(n: &V, data: &Overview) -> &'static str {
    let s = &n["subject"];
    let title = text(s, "title").to_ascii_lowercase();
    match text(n, "reason") {
        "mention" | "team_mention" => return "mention",
        "review_requested" => return "review_requested",
        _ => {}
    }
    if matches!(text(s, "type"), "CheckSuite" | "WorkflowRun") && title.contains("fail") {
        return "failed";
    }
    if s["type"] == "PullRequest"
        && (title.contains("dependabot")
            || title.contains("renovate")
            || data.assigned.iter().chain(&data.reviews).any(|p| {
                dependency(p)
                    && repo(p).eq_ignore_ascii_case(text(&n["repository"], "full_name"))
                    && text(s, "url")
                        .rsplit('/')
                        .next()
                        .and_then(|v| v.parse().ok())
                        == Some(number(p))
            }))
    {
        return "dependency";
    }
    if n["reason"] == "comment" || s["latest_comment_url"].is_string() {
        return "comment";
    }
    "other"
}
fn failed(p: &V) -> bool {
    matches!(
        text(
            &p["commits"]["nodes"][0]["commit"]["statusCheckRollup"],
            "state"
        ),
        "FAILURE" | "ERROR"
    )
}
fn transitions(old: &V, p: &V) -> Vec<&'static str> {
    let mut events = Vec::new();
    if failed(p) && (!failed(old) || old["headRefOid"] != p["headRefOid"]) {
        events.push("failed");
    }
    if old["reviewDecision"] != p["reviewDecision"] {
        match text(p, "reviewDecision") {
            "APPROVED" => events.push("approved"),
            "CHANGES_REQUESTED" => events.push("changes"),
            _ => {}
        }
    }
    if item_action::green(p) && !item_action::green(old) {
        events.push("ready");
    }
    events
}
impl Board {
    pub(super) fn reset_notifications(&mut self) {
        self.notifications = Menu::default();
        self.unread = None;
        self.bell_time = None;
        self.notification_request += 1;
    }
    fn alert(&mut self, keys: &[&str]) {
        if keys.iter().any(|k| !self.preferences.muted.contains(*k)) {
            self.bell_time = Some(std::time::Instant::now());
        }
        if keys.iter().any(|k| self.preferences.sounds.contains(*k)) {
            sound();
        }
    }
    pub(super) fn observe_pulls(&mut self, data: &Overview) {
        let Some(old) = self.notifications.previous.replace(data.clone()) else {
            return;
        };
        if old.viewer["login"] != data.viewer["login"] {
            self.notifications = Menu {
                previous: Some(data.clone()),
                ..Default::default()
            };
            self.unread = None;
            return;
        }
        let previous: HashMap<_, _> = old.assigned.iter().map(|p| (text(p, "id"), p)).collect();
        let mut keys = vec![];
        for p in data
            .assigned
            .iter()
            .filter(|p| pr(p) && p["author"]["login"] == data.viewer["login"])
        {
            let Some(before) = previous.get(text(p, "id")) else {
                continue;
            };
            for event in transitions(before, p) {
                keys.push(event);
                let id = format!("local:{}:{event}", text(p, "id"));
                self.notifications.local.retain(|n| n["id"] != id);
                self.notifications.local.insert(0,json!({"id":id,"updated_at":jiff::Timestamp::now().to_string(),"reason":event,"target":p["url"],"repository":{"full_name":repo(p)},"subject":{"type":"PullRequest","title":p["title"]}}));
            }
        }
        self.notifications.local.truncate(50);
        self.alert(&keys);
        self.filter_notifications();
    }
    pub(super) fn update_unread(&mut self, items: &V) {
        let mut current = HashMap::new();
        let mut keys = vec![];
        let mut remote = nodes(items).to_vec();
        for n in &mut remote {
            let key = category(n, &self.data);
            if (key == "comment" || n["subject"]["latest_comment_url"].is_string())
                && n["subject"]["type"] == "PullRequest"
            {
                self.pulse.comment(n, url(n))
            }
            n["category"] = json!(key);
            let id = text(n, "id").to_owned();
            let updated = text(n, "updated_at").to_owned();
            if self
                .unread
                .as_ref()
                .is_some_and(|old| old.get(&id) != Some(&updated))
            {
                keys.push(key);
            }
            current.insert(id, updated);
        }
        self.unread = Some(current);
        self.notifications.remote = remote;
        self.alert(&keys);
        self.filter_notifications();
    }
    pub(super) fn filter_notifications(&mut self) {
        let menu = &mut self.notifications;
        let mut items: Vec<_> = menu
            .local
            .iter()
            .chain(&menu.remote)
            .filter(|n| {
                let key = n["category"].as_str().unwrap_or_else(|| text(n, "reason"));
                !self.preferences.muted.contains(key)
            })
            .cloned()
            .collect();
        items.sort_by(|a, b| text(b, "updated_at").cmp(text(a, "updated_at")));
        if menu.history.record(&items).is_err() {
            self.error = Some("Could not save activity history.");
        }
        menu.items = V::Array(items);
    }
}
#[derive(Default)]
pub(super) struct Menu {
    pub open: bool,
    over_bell: bool,
    over_list: bool,
    close_timer: Option<gpui::Task<()>>,
    pub items: V,
    pub history: History,
    browsing: bool,
    remote: Vec<V>,
    local: Vec<V>,
    previous: Option<Overview>,

    pub saving: bool,
    pub loading: bool,
    pub error: Option<&'static str>,
}

fn reason(key: &str) -> &str {
    match key {
        "assign" => "Assigned",
        "author" => "Your activity",
        "comment" => "Comment",
        "ci_activity" => "CI",
        "invitation" => "Invitation",
        "manual" => "Subscribed",
        "member_feature_requested" => "Feature request",
        "mention" => "Mentioned",
        "review_requested" => "Review requested",
        "security_alert" => "Security alert",
        "security_advisory_credit" => "Security advisory",
        "state_change" => "State changed",
        "subscribed" => "Watching",
        "team_mention" => "Team mentioned",
        "approval_requested" => "Approval requested",
        _ => EVENTS
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(key, |(_, name)| *name),
    }
}
pub(super) fn ago(raw: &str) -> String {
    let Ok(then) = raw.parse::<jiff::Timestamp>() else {
        return String::new();
    };
    let minutes = (jiff::Timestamp::now().as_second() - then.as_second() + 30) / 60;
    let hours = (minutes + 30) / 60;
    let days = (hours + 12) / 24;
    match minutes {
        ..=0 => "just now".into(),
        1 => "a minute ago".into(),
        2..=59 => format!("{minutes} minutes ago"),
        _ if hours == 1 => "an hour ago".into(),
        _ if hours < 24 => format!("{hours} hours ago"),
        _ if days == 1 => "yesterday".into(),
        _ => format!("{days} days ago"),
    }
}
fn url(n: &V) -> String {
    if text(n, "id").starts_with("local:") && text(n, "target").starts_with("https://github.com/") {
        return text(n, "target").into();
    }
    let s = &n["subject"];
    let repo = text(&n["repository"], "html_url");
    let base = if repo.starts_with("https://github.com/") {
        repo
    } else {
        "https://github.com/notifications"
    };
    let mut page = match text(s, "type") {
        "Release" => format!("{base}/releases"),
        "CheckSuite" | "WorkflowRun" => format!("{base}/actions"),
        _ => text(s, "url")
            .strip_prefix("https://api.github.com/repos/")
            .map(|path| {
                format!(
                    "https://github.com/{}",
                    path.replace("/pulls/", "/pull/")
                        .replace("/commits/", "/commit/")
                )
            })
            .unwrap_or_else(|| base.into()),
    };
    if let Some((_, comment)) = text(s, "latest_comment_url").rsplit_once("/issues/comments/")
        && comment.parse::<u64>().is_ok()
        && matches!(text(s, "type"), "PullRequest" | "Issue")
    {
        page.push_str(&format!("#issuecomment-{comment}"))
    }
    page
}
impl Board {
    fn mark_notification(&mut self, thread: Option<String>, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if self.notifications.saving {
            return;
        }
        let visible: HashSet<String> = nodes(&self.notifications.items)
            .iter()
            .map(|n| text(n, "id").to_owned())
            .filter(|id| thread.as_ref().is_none_or(|t| t == id))
            .collect();
        self.notifications
            .local
            .retain(|n| !visible.contains(text(n, "id")));
        self.filter_notifications();
        cx.notify();
        let ids: Vec<_> = visible
            .into_iter()
            .filter(|id| !id.starts_with("local:"))
            .collect();
        if ids.is_empty() {
            return;
        }
        self.notification_request += 1;
        let request = self.notification_request;
        self.notifications.loading = false;
        self.notifications.saving = true;
        let task = cx.background_spawn(async move {
            let mut read = Vec::new();
            for id in ids {
                if let Err(e) = api.mark_read(Some(&id)) {
                    return (read, Some(e));
                }
                read.push(id);
            }
            (read, None)
        });
        cx.spawn(async move |this, cx| {
            let (read, error) = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.notification_request != request {
                    return;
                }
                b.notifications.saving = false;
                b.notifications
                    .remote
                    .retain(|n| !read.iter().any(|id| id == text(n, "id")));
                b.notifications.error = error;
                b.filter_notifications();
                cx.notify()
            });
        })
        .detach();
    }
    pub(super) fn close_notifications(&mut self, cx: &mut Context<Self>) {
        let menu = &mut self.notifications;
        menu.open = false;
        menu.browsing = false;
        menu.over_bell = false;
        menu.over_list = false;
        menu.close_timer = None;
        cx.notify();
    }

    pub(super) fn hover_notifications(&mut self, bell: bool, inside: bool, cx: &mut Context<Self>) {
        let menu = &mut self.notifications;
        if bell {
            menu.over_bell = inside;
        } else {
            menu.over_list = inside;
        }
        menu.close_timer = None;
        if bell && inside && !menu.open {
            menu.open = true;
            self.refresh_notifications(cx);
            cx.notify();
        } else if menu.open && !menu.over_bell && !menu.over_list {
            // Allow the pointer to cross the gap between the bell and the list.
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(220));
            menu.close_timer = Some(cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |b, cx| b.close_notifications(cx));
            }));
        }
    }

    pub(super) fn notification_popover(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let height = content_size(window).height - px(self.tabs.height());
        let bottom = px(72.);
        dialog_card()
            .absolute()
            .left(px(SIDEBAR_WIDTH))
            .bottom(bottom)
            .w(px(440.))
            .max_h((height - bottom - px(12.)).min(px(520.)))
            .p(px(12.))
            .gap(px(8.))
            .occlude()
            .id("notification-popover")
            .on_hover(
                cx.listener(|b, inside: &bool, _, cx| b.hover_notifications(false, *inside, cx)),
            )
            .on_mouse_down_out(cx.listener(|b, _, _, cx| b.close_notifications(cx)))
            .child(self.notification_content(cx))
    }

    fn notification_content(&self, cx: &mut Context<Self>) -> Div {
        let menu = &self.notifications;
        let browsing = menu.browsing;
        let items = if browsing {
            menu.history.rows.as_slice()
        } else {
            nodes(&menu.items)
        };
        let mut head = row()
            .flex_none()
            .gap(px(10.))
            .child(
                label(
                    if browsing {
                        "Activity"
                    } else {
                        "Notifications"
                    },
                    FG,
                    15.,
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            .child(label(
                format!("{} unread", nodes(&menu.items).len()),
                MUTED,
                12.,
            ))
            .child(div().flex_1())
            .child(
                button(if browsing { "Unread" } else { "History" })
                    .id("activity-history")
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.notifications.browsing = !b.notifications.browsing;
                        cx.notify()
                    })),
            );
        if !browsing && !items.is_empty() {
            head = head.child(
                label("Mark all read", MUTED, 12.)
                    .line_height(px(18.))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(SMALL_RADIUS))
                    .id("all-read")
                    .when(!menu.saving, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(rgb(HOVER)).text_color(rgb(FG)))
                            .on_click(cx.listener(|b, _, _, cx| b.mark_notification(None, cx)))
                    }),
            );
        }
        let page = col().min_h_0().gap(px(8.)).child(head);
        if items.is_empty() && menu.error.is_none() {
            return page.child(
                col()
                    .items_center()
                    .py(px(24.))
                    .gap(px(4.))
                    .child(motion::check(self.accent.base))
                    .child(
                        label(
                            if browsing {
                                "No activity yet"
                            } else {
                                "All caught up"
                            },
                            FG,
                            14.,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(label("New notifications show up here.", MUTED, 12.)),
            );
        }
        let mut list = col()
            .min_h_0()
            .gap(px(3.))
            .id("notification-list")
            .overflow_y_scroll();
        if let Some(e) = menu.error {
            list = list.child(
                retry_row("retry-notifications", e, cx, |b, cx| {
                    b.refresh_notifications(cx)
                })
                .p(px(12.)),
            )
        }
        for (idx, n) in items.iter().enumerate() {
            let subject = &n["subject"];
            let (glyph, tint) = match text(subject, "type") {
                "PullRequest" => ("pr", GREEN),
                "Issue" => ("issue", GREEN),
                // GitHub titles these "… workflow run failed for main branch".
                "CheckSuite" | "WorkflowRun"
                    if text(subject, "title").to_lowercase().contains("fail") =>
                {
                    ("workflow", RED)
                }
                "CheckSuite" | "WorkflowRun" => ("workflow", GOLD),
                "Release" => ("release", MUTED),
                "Discussion" => ("discussion", MUTED),
                _ => ("bell", MUTED),
            };
            let key = text(n, "reason");
            let why = if matches!(key, "mention" | "team_mention" | "review_requested") {
                0x4493f8
            } else {
                DIM
            };
            let target = url(n);
            let id = text(n, "id").to_owned();
            let thread = id.clone();
            let info = row()
                .h(px(17.))
                .min_w_0()
                .overflow_hidden()
                .child(label(
                    format!("{} · ", text(&n["repository"], "full_name")),
                    DIM,
                    META,
                ))
                .child(label(reason(key).to_owned(), why, META))
                .child(label(format!(" · {}", ago(text(n, "updated_at"))), DIM, META).truncate());
            let link = div()
                .flex()
                .flex_1()
                .min_w_0()
                .p(px(8.))
                .gap(px(10.))
                .id(("notice", idx))
                .cursor_pointer()
                .child(div().mt(px(1.)).child(icon(glyph, tint).size(px(14.))))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(label(text(subject, "title").to_owned(), FG, 13.).truncate())
                        .child(info),
                )
                .on_middle(cx, {
                    let target = target.clone();
                    move |b, _cx| b.open_target(&target, TabMode::Background, _cx)
                })
                .on_click(cx.listener(move |b, _, _, cx| {
                    b.close_notifications(cx);
                    b.open_target(&target, TabMode::Foreground, cx);
                    if !browsing {
                        b.mark_notification(Some(thread.clone()), cx)
                    }
                }));
            list = list.child(
                row()
                    .group("notice-row")
                    .flex_none()
                    .rounded(px(BUTTON_RADIUS))
                    .hover(|s| s.bg(rgb(HOVER)))
                    .child(link)
                    .when(!browsing, |row_el| {
                        row_el.child(
                            row()
                                .id(("read", idx))
                                .mr(px(4.))
                                .size(px(26.))
                                .rounded(px(SMALL_RADIUS))
                                .justify_center()
                                .invisible()
                                .group_hover("notice-row", |s| s.visible())
                                .child(icon("check", MUTED))
                                .when(!menu.saving, |el| {
                                    el.cursor_pointer().hover(|s| s.bg(rgb(LINE))).on_click(
                                        cx.listener(move |b, _, _, cx| {
                                            b.mark_notification(Some(id.clone()), cx)
                                        }),
                                    )
                                }),
                        )
                    }),
            );
        }
        page.child(list)
    }
}
#[test]
fn notification_destination() {
    let n = json!({"subject":{"url":"https://api.github.com/repos/a/b/pulls/42","type":"PullRequest","latest_comment_url":"https://api.github.com/repos/a/b/issues/comments/15"}});
    assert_eq!(url(&n), "https://github.com/a/b/pull/42#issuecomment-15");
    assert_eq!(
        url(&json!({"subject":{"url":"https://example.com"}})),
        "https://github.com/notifications"
    );
}

#[test]
fn cues_are_complete_pcm_waves() {
    let data = chime([523., 784.]);
    assert_eq!(&data[0..4], b"RIFF");
    assert_eq!(&data[8..16], b"WAVEfmt ");
    assert_eq!(
        u32::from_le_bytes(data[40..44].try_into().unwrap()) as usize,
        data.len() - 44
    );
}

#[derive(Default)]
pub(super) struct History {
    path: Option<std::path::PathBuf>,
    rows: Vec<V>,
    dirty: bool,
}
impl History {
    pub(super) fn load(path: std::path::PathBuf) -> Self {
        let rows = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            path: Some(path),
            rows,
            dirty: false,
        }
    }
    fn record(&mut self, items: &[V]) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        for n in items {
            if self.rows.iter().any(|r| {
                r["id"] == n["id"]
                    && r["updated_at"] == n["updated_at"]
                    && r["reason"] == n["reason"]
            }) {
                continue;
            }
            self.rows.push(json!({"id":n["id"],"updated_at":n["updated_at"],"reason":n["reason"],
 "repository":{"full_name":n["repository"]["full_name"],"html_url":n["repository"]["html_url"]},
 "subject":{"title":n["subject"]["title"],"type":n["subject"]["type"],"url":n["subject"]["url"],"latest_comment_url":n["subject"]["latest_comment_url"]},"target":n["target"]}));
            self.dirty = true;
        }
        if self.dirty {
            self.rows
                .sort_by(|a, b| text(b, "updated_at").cmp(text(a, "updated_at")));
            self.rows.truncate(250);
            let dir = path.parent().unwrap();
            std::fs::create_dir_all(dir)?;
            let tmp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(tmp.as_file(), &self.rows)?;
            tmp.persist(path)?;
            self.dirty = false;
        }
        Ok(())
    }
}
#[test]
fn history_survives_read_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("activity.json");
    let mut h = History::load(path.clone());
    let n = json!({"id":"42","updated_at":"2026","reason":"mention","private":"secret"});
    h.record(&[n.clone(), n]).unwrap();
    h.record(&[]).unwrap();
    let h = History::load(path);
    assert_eq!(h.rows.len(), 1);
    assert!(h.rows[0].get("private").is_none());
}
