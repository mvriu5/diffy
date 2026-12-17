use super::*;
use std::time::Instant;

#[derive(Clone, PartialEq, Eq)]
enum Destination {
    Chat(u64),
    Item(String),
    Build(u64),
}
#[derive(Default)]
pub(super) struct Pulse {
    pub pressed: Option<(&'static str, Instant)>,
    pub lift: Option<(usize, Instant)>,
    pub pull: (f32, f32, f32),
    expanded: bool,
    login: String,
    last: i64,
    since: Option<i64>,
    until: Option<i64>,
    retained: usize,
    returned: Option<Instant>,
    events: Vec<(&'static str, String, Destination)>,
    pub highlights: HashMap<String, Instant>,
    pub merged: Option<Instant>,
    confirmation: Option<(Instant, &'static str)>,
    pub removed: Option<(Instant, String)>,
}
fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}
fn file(login: &str) -> Option<std::path::PathBuf> {
    if login.is_empty()
        || !login
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return None;
    }
    Some(
        dirs::data_local_dir()?
            .join("Gitboard")
            .join(format!("seen-{login}.txt")),
    )
}
impl Pulse {
    pub(super) fn confirm(&mut self, message: &'static str) {
        self.confirmation = Some((Instant::now(), message));
    }

    pub fn returning(&self) -> bool {
        self.returned.is_some_and(|t| t.elapsed().as_secs() < 8)
    }
    pub fn account(&mut self, login: &str) {
        if self.login == login {
            return;
        }
        *self = Self {
            login: login.into(),
            ..Default::default()
        };
        if let Some(path) = file(login)
            && let Ok(raw) = std::fs::read_to_string(path)
            && let Ok(ts) = raw.trim().parse::<i64>()
            && now() - ts >= 300
        {
            self.since = Some(ts);
            self.until = Some(now());
            self.returned = Some(Instant::now())
        }
    }
    pub fn activity(&mut self, active: bool, force: bool) {
        let Some(path) = file(&self.login) else {
            return;
        };
        let stamp = now();
        if !active {
            if self.since.is_none() || self.returned.is_some() {
                self.retained = self.events.len();
                self.until = None;
                self.since = Some(stamp)
            }
            self.returned = None;
            return;
        }
        if self.returned.is_none()
            && let Some(since) = self.since
        {
            if stamp - since >= 300 {
                self.until = Some(stamp);
                self.returned = Some(Instant::now())
            } else {
                self.since = None;
                self.events.truncate(self.retained);
                if !self.events.is_empty() {
                    self.returned = Some(Instant::now())
                }
            }
        }
        if force || stamp - self.last >= 60 {
            self.last = stamp;
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, stamp.to_string());
        }
    }
    fn record(&mut self, kind: &'static str, key: String, to: Destination, stamp: i64) {
        if self.until.is_some_and(|end| stamp > end)
            || !self.since.is_some_and(|start| stamp > start)
            || self.returned.is_some_and(|at| at.elapsed().as_secs() > 90)
        {
            return;
        }
        if self.events.iter().any(|(_, k, _)| k == &key) {
            return;
        }
        self.events.push((kind, key, to));
        if self.events.len() > 200 {
            self.events.remove(0);
        }
    }
    pub fn agent(&mut self, id: u64, waiting: bool) {
        if self.returned.is_some() || self.since.is_none() {
            return;
        }
        self.events.retain(|(_, _, d)| *d != Destination::Chat(id));
        self.record(
            if waiting {
                "Needs input"
            } else {
                "Agents finished"
            },
            format!("chat-{id}"),
            Destination::Chat(id),
            now() + 1,
        );
    }
    pub fn comment(&mut self, n: &V, url: String) {
        if let Ok(date) = text(n, "updated_at").parse::<jiff::Timestamp>() {
            self.record(
                "Review threads",
                format!("comment-{}", text(n, "id")),
                Destination::Item(url),
                date.as_second(),
            );
        }
    }
    pub fn builds(&mut self, old: &[V], runs: &[V], sounds: &HashSet<String>) {
        let mut play = false;
        for r in runs {
            let Some(id) = r["id"].as_u64() else { continue };
            let success = r["conclusion"] == "success";
            if !success && r["conclusion"] != "failure" {
                continue;
            }
            let previous = old.iter().find(|p| p["id"] == r["id"]);
            if previous.is_some_and(|p| {
                p["conclusion"] == r["conclusion"] && p["run_attempt"] == r["run_attempt"]
            }) {
                continue;
            }
            play |= success && previous.is_some();
            if let Ok(date) = text(r, "updated_at").parse::<jiff::Timestamp>() {
                let kind = if success {
                    "Builds passed"
                } else if text(r, "name").to_lowercase().contains("deploy") {
                    "Deployments failed"
                } else {
                    "Builds failed"
                };
                self.record(
                    kind,
                    format!("run-{id}-{}", r["run_attempt"]),
                    Destination::Build(id),
                    date.as_second(),
                );
            }
        }
        if play && sounds.contains("build-pass") {
            notifications::cue("build-pass")
        }
    }
    pub fn changed(&mut self, old: &Overview, next: &Overview) {
        self.highlights.retain(|_, at| at.elapsed().as_secs() < 3);
        if old.viewer["login"] != next.viewer["login"] {
            return;
        }
        let before: HashMap<_, _> = old
            .assigned
            .iter()
            .chain(&old.reviews)
            .map(|p| (text(p, "id"), p))
            .collect();
        for p in next.assigned.iter().chain(&next.reviews) {
            let id = text(p, "id");
            if !id.is_empty() && before.get(id).is_none_or(|a| a.as_ref() != p.as_ref()) {
                self.highlights.insert(id.into(), Instant::now());
            }
        }
    }
}
impl Board {
    pub(super) fn digest(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.pulse.events.is_empty() || self.pulse.returned.is_none() {
            return None;
        }
        let summary = col()
            .gap(px(5.))
            .rounded(px(9.))
            .p(px(12.))
            .bg(rgb(SURFACE))
            .child(
                row()
                    .justify_between()
                    .child(label("While you were away", FG, 15.).font_weight(FontWeight::SEMIBOLD))
                    .child(
                        row()
                            .gap(px(4.))
                            .child(
                                ghost()
                                    .id("show-away")
                                    .child(if self.pulse.expanded {
                                        "Summary"
                                    } else {
                                        "Show changes"
                                    })
                                    .on_click(cx.listener(|b, _, _, cx| {
                                        b.pulse.expanded = !b.pulse.expanded;
                                        cx.notify()
                                    })),
                            )
                            .child(ghost().id("dismiss-away").child("Dismiss").on_click(
                                cx.listener(|b, _, _, cx| {
                                    b.pulse.events.clear();
                                    b.pulse.expanded = false;
                                    b.pulse.since = None;
                                    b.pulse.returned = None;
                                    cx.notify()
                                }),
                            )),
                    ),
            );
        let mut events = row().gap(px(5.)).flex_wrap();
        for (i, key) in [
            "Needs input",
            "Deployments failed",
            "Builds failed",
            "Review threads",
            "Agents finished",
            "Builds passed",
        ]
        .into_iter()
        .enumerate()
        {
            let list = self
                .pulse
                .events
                .iter()
                .filter(|(k, _, _)| *k == key)
                .collect::<Vec<_>>();
            for (j, (_, token, dest)) in list.iter().copied().enumerate() {
                let name = if self.pulse.expanded {
                    let name = match dest {
                        Destination::Chat(id) => self
                            .chat
                            .digest_title(*id)
                            .unwrap_or_else(|| format!("Chat {id}")),
                        Destination::Item(url) => {
                            url.trim_start_matches("https://github.com/").to_owned()
                        }
                        Destination::Build(id) => self
                            .runs
                            .iter()
                            .find(|r| r["id"] == *id)
                            .map(|r| {
                                format!(
                                    "{} · {}",
                                    text(&r["repository"], "full_name"),
                                    text(r, "name")
                                )
                            })
                            .unwrap_or_else(|| format!("Run {id}")),
                    };
                    format!("{key} · {} ↗", name.chars().take(55).collect::<String>())
                } else {
                    format!("{}  {key}  ↗", list.len())
                };
                let dest = dest.clone();
                let token = token.clone();
                events = events.child(
                    button(name)
                        .id(("away", i * 201 + j))
                        .on_middle(cx, {
                            let dest = dest.clone();
                            move |b, cx| match &dest {
                                Destination::Chat(id) => b.open_chat(*id, TabMode::Background, cx),
                                Destination::Item(url) => {
                                    b.open_target(url, TabMode::Background, cx)
                                }
                                _ => {}
                            }
                        })
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.pulse.events.retain(|(_, k, _)| *k != token);
                            match &dest {
                                Destination::Chat(id) => b.open_chat(*id, TabMode::Foreground, cx),
                                Destination::Item(url) => {
                                    b.open_target(url, TabMode::Foreground, cx)
                                }
                                Destination::Build(id) => {
                                    b.visit_section(2, cx);
                                    if b.jobs.run != Some(*id) {
                                        b.toggle_run(*id, cx)
                                    }
                                }
                            }
                            cx.notify()
                        })),
                );
                if !self.pulse.expanded {
                    break;
                }
            }
        }
        Some(summary.child(events))
    }
}
#[test]
fn away_ignores_old_events_and_collapses_duplicates() {
    let mut p = Pulse {
        since: Some(50),
        ..Default::default()
    };
    for t in [40, 51, 51] {
        p.record("test", "x".into(), Destination::Chat(1), t);
    }
    assert_eq!(p.events.len(), 1);
}
impl Board {
    pub(super) fn animate_palette(&mut self, window: &mut Window, cx: &App) {
        set_white(self.preferences.theme.is_white(window.appearance()));
        let mut fade = None;
        let mut wave = None;
        if !cx.reduce_motion() {
            if let Some((at, old)) = self.life.theme {
                let t = at.elapsed().as_secs_f32() / 0.3;
                if t < 1. {
                    fade = Some((old, t))
                }
            }
            if let Some((at, old, _)) = self.life.wave {
                let t = at.elapsed().as_secs_f32() / 0.40;
                if t < 1. {
                    wave = Some((old, self.accent, t))
                }
            }
        }
        if wave.is_some() || fade.is_some() {
            window.request_animation_frame()
        }
        palette_fade(wave, fade)
    }
    pub(super) fn feedback_overlay(&self, window: &mut Window, cx: &App) -> Option<Div> {
        let mut layer = div().absolute().inset_0().overflow_hidden();
        let mut visible = false;
        if let Some((at, _, pos)) = self
            .life
            .wave
            .filter(|(at, _, _)| at.elapsed().as_millis() < 410 && !cx.reduce_motion())
        {
            let t = (at.elapsed().as_secs_f32() / 0.41).min(1.);
            let extent = content_size(window);
            let r = f32::from(extent.width).hypot(f32::from(extent.height)) * t * t;
            layer = layer.child(
                div()
                    .absolute()
                    .top(pos.y - px(TITLEBAR_HEIGHT + r))
                    .left(pos.x - px(r))
                    .size(px(2. * r))
                    .rounded_full()
                    .border_2()
                    .border_color(tinted(self.accent.light, (110. * (1. - t)) as u8))
                    .bg(tinted(self.accent.light, (16. * (1. - t)) as u8)),
            );
            visible = true;
        }
        let toast = row()
            .absolute()
            .top(px(12.))
            .right(px(24.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(9.))
            .gap(px(8.))
            .py(px(6.))
            .px(px(11.))
            .shadow_md();
        if let Some(at) = self
            .pulse
            .merged
            .filter(|at| at.elapsed().as_millis() < 1300)
        {
            let t = if cx.reduce_motion() {
                1.
            } else {
                (at.elapsed().as_secs_f32() / 0.5).min(1.)
            };
            let mut tracks = div().relative().size(px(26.));
            for branch in [0., 1.] {
                for i in 0..=20 {
                    let u = i as f32 / 20.;
                    if u > t {
                        break;
                    }
                    let y = 5. + branch * 15. * (1. - u * u * (3. - 2. * u));
                    tracks = tracks.child(
                        div()
                            .absolute()
                            .top(px(y))
                            .left(px(2. + u * 19.))
                            .size(px(2.5))
                            .rounded_full()
                            .bg(rgb(0xb394ff)),
                    );
                }
            }
            let toast = toast
                .child(tracks.when(t >= 1., |el| {
                    el.child(dot(0xb394ff).absolute().top(px(2.)).right_0())
                }))
                .child(label("Merged", FG, 13.))
                .when(t >= 1., |el| el.child(motion::check(GREEN)));
            layer = layer.child(toast);
            visible = true;
        } else if let Some((at, msg)) = self
            .pulse
            .removed
            .as_ref()
            .filter(|(at, _)| at.elapsed().as_millis() < 800)
        {
            let k = if cx.reduce_motion() {
                1.
            } else {
                (1. - (at.elapsed().as_secs_f32() - 0.62) / 0.18).clamp(0., 1.)
            };
            layer = layer.child(
                toast
                    .opacity(k)
                    .h(px(32. * k))
                    .overflow_hidden()
                    .child(label(msg.clone(), MUTED, 12.)),
            );
            visible = true;
        } else if let Some((at, message)) = self
            .pulse
            .confirmation
            .filter(|(at, _)| at.elapsed().as_millis() < 1350)
        {
            let a = if cx.reduce_motion() {
                1.
            } else {
                ((1.35 - at.elapsed().as_secs_f32()) * 5.).clamp(0., 1.)
            };
            layer = layer.child(
                toast
                    .opacity(a)
                    .child(motion::tick(GREEN))
                    .child(label(message, FG, 13.)),
            );
            visible = true;
        }
        if visible {
            window.request_animation_frame();
            Some(layer)
        } else {
            None
        }
    }
}

pub(super) trait Press {
    fn tactile(self, key: &'static str, b: &Board, cx: &mut Context<Board>) -> Self;
}
impl Press for gpui::Stateful<Div> {
    fn tactile(self, key: &'static str, b: &Board, cx: &mut Context<Board>) -> Self {
        if cx.reduce_motion() {
            return self;
        }
        let mut el = self;
        if let Some((_, at)) = b.pulse.pressed.filter(|(k, _)| *k == key) {
            let t = at.elapsed().as_secs_f32() / 0.12;
            if t < 1. {
                let p = (t * std::f32::consts::PI).sin();
                el = el.relative().top(px(1.6 * p)).opacity(1. - 0.16 * p)
            }
        }
        el.on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |b, _, _, cx| {
                b.pulse.pressed = Some((key, Instant::now()));
                cx.notify()
            }),
        )
    }
}
impl Board {
    pub(crate) fn magnet<T: 'static>(
        &mut self,
        e: &gpui::DragMoveEvent<T>,
        cx: &mut Context<Self>,
    ) {
        let pos = e.event.position;
        let bounds = e.bounds;
        let dx = f32::from(pos.x - pos.x.clamp(bounds.left(), bounds.right()));
        let dy = f32::from(pos.y - pos.y.clamp(bounds.top(), bounds.bottom()));
        let strength = (1. - dx.hypot(dy) / 70.).clamp(0., 1.);
        self.pulse.pull = (
            strength,
            dx.signum() * strength * 2.,
            dy.signum() * strength * 2.,
        );
        cx.notify();
    }
}

#[test]
fn digest_excludes_post_return_and_repeated_builds() {
    let mut p = Pulse {
        since: Some(10),
        until: Some(20),
        ..Default::default()
    };
    let run = json!({"id":10,"run_attempt":1,"updated_at":"1970-01-01T00:00:15Z","conclusion":"failure","name":"Deploy production"});
    p.builds(&[], &[run.clone(), run], &HashSet::new());
    p.record("test", "later".into(), Destination::Chat(1), 21);
    assert_eq!(p.events.len(), 1);
    assert_eq!(p.events[0].0, "Deployments failed");
}
