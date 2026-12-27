use super::*;
use crate::api::failures;
use std::time::{Duration, Instant};
#[derive(Default)]
pub(super) struct Polling {
    last: Option<Instant>,
    inactive: bool,
    pub refreshing: bool,
    manual_pending: bool,
    /// A complete search was requested while another refresh was running, or it failed.
    complete_pending: bool,
    failures: u32,
    pub error: Option<&'static str>,
    /// GitHub's limit ends at this Unix time. Nothing is sent before.
    resume: Option<u64>,
    /// The dashboard still shows saved data that GitHub confirmed at this Unix time.
    pub snapshot: Option<i64>,
}
impl Polling {
    pub fn inactive(&self) -> bool {
        self.inactive
    }
    pub fn begin(&mut self) {
        self.refreshing = true;
        self.last = Some(Instant::now());
        self.error = None;
        self.resume = None;
    }
    pub fn complete(&mut self, error: Option<&'static str>) {
        self.refreshing = false;
        self.error = error;
        self.failures = if error.is_none() {
            0
        } else if error.is_some_and(|e| failures::connection(e) || failures::limited(e)) {
            // Reconnecting is cheap and limits have their own deadline.
            self.failures
        } else {
            (self.failures + 1).min(3)
        };
    }
    pub fn show_loading(&self) -> bool {
        self.last.is_some_and(|t| t.elapsed() >= LOADING_DELAY)
    }
    fn interval(&self) -> u64 {
        (if self.inactive { 300 } else { 60 }).max(60 << self.failures)
    }
    fn due(&self, now: u64) -> bool {
        // One attempt without any traffic shows why nothing arrives until then.
        if let Some(until) = self.resume.filter(|_| self.error.is_some()) {
            return now >= until;
        }
        self.last
            .is_none_or(|t| t.elapsed().as_secs() >= self.interval())
    }
    fn status(&self) -> String {
        match (self.error, self.resume) {
            (None, _) => "Refreshing".into(),
            (Some(e), _) if failures::connection(e) => "Offline".into(),
            (Some(e), Some(at)) if failures::limited(e) => {
                format!("{e} Diffy continues at {}.", clock(at as i64))
            }
            (Some(e), _) => e.into(),
        }
    }
}
pub(super) const LOADING_DELAY: Duration = Duration::from_millis(240);

/// Local time of day, with the date unless it is today.
fn clock(at: i64) -> String {
    let Ok(at) = jiff::Timestamp::from_second(at) else {
        return "an unknown time".into();
    };
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    let today = at.date() == jiff::Zoned::now().date();
    at.strftime(if today { "%H:%M" } else { "%b %-d, %H:%M" })
        .to_string()
}

impl Board {
    pub(super) fn loading_started_if(
        cx: &mut Context<Self>,
        pending: impl FnOnce(&Self, Instant) -> bool + 'static,
    ) -> Instant {
        let start = Instant::now();
        let timer = cx.background_executor().timer(LOADING_DELAY);
        cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |b, cx| {
                if pending(b, start) {
                    cx.notify();
                }
            });
        })
        .detach();
        start
    }

    pub(super) fn start_polling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.polling.inactive = !window.is_window_active();
        cx.observe_window_activation(window, |b, window, cx| {
            b.polling.inactive = !window.is_window_active();
            b.pulse.activity(!b.polling.inactive, true);
            if b.polling.inactive {
                b.push_scan = Arc::new(());
                b.hover_task = None;
            }
            if !b.polling.inactive {
                if b.pulse.returning() && b.api.is_some() && !b.local_profile() && !b.feed.loading {
                    b.load_runs(cx)
                }
                b.poll(cx);
                cx.notify();
            }
        })
        .detach();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let mut ticks = 0u64;
            let mut delay = 1;
            loop {
                executor.timer(Duration::from_secs(delay)).await;
                ticks += delay;
                if this
                    .update(cx, |b, cx| {
                        if !b.polling.inactive
                            && (b
                                .life
                                .last_input
                                .is_some_and(|t| t.elapsed().as_secs() == 300)
                                || b.chat.has_running_session())
                        {
                            cx.notify()
                        }
                        delay = if b.polling.inactive {
                            15 - ticks % 15
                        } else {
                            1
                        };
                        if !ticks.is_multiple_of(15) {
                            return;
                        }
                        if ticks.is_multiple_of(300)
                            && !b.polling.inactive
                            && b.usage_loading.is_empty()
                            && b.api.is_some()
                            && b.settings["active"].is_string()
                        {
                            b.load_usage(cx);
                        }

                        b.pulse.activity(!b.polling.inactive, false);
                        b.poll(cx);
                        if !b.local_profile() && !b.polling.inactive {
                            b.warm_visible(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
    pub(super) fn manual_refresh(&mut self, cx: &mut Context<Self>) {
        self.lookups = Default::default();
        if self.polling.refreshing {
            self.polling.manual_pending = true;
            return;
        }
        self.refresh(cx)
    }

    /// The state of the dashboard data, shown above every page that depends on it.
    pub(super) fn sync_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let Some(at) = self.polling.snapshot else {
            self.polling.error?;
            return Some(retry_row(
                "sync-retry",
                self.polling.status(),
                cx,
                |b, cx| b.manual_refresh(cx),
            ));
        };
        if !self.shows_github_data() {
            return None;
        }
        let waiting = self.polling.refreshing;
        let status = self.polling.status();
        Some(
            row()
                .flex_none()
                .flex_wrap()
                .gap(px(CONTROL_GAP))
                .min_h(px(BUTTON_HEIGHT))
                .child(
                    label(
                        format!("Showing data from {} · {status}", clock(at)),
                        if waiting { MUTED } else { GOLD },
                        CONTROL,
                    )
                    .whitespace_normal()
                    .min_w_0(),
                )
                .when(!waiting, |el| {
                    el.child(
                        button("Retry")
                            .id("sync-retry")
                            .on_click(cx.listener(|b, _, _, cx| b.manual_refresh(cx))),
                    )
                }),
        )
    }

    /// Forget everything that belongs to the account. Saved files stay in place.
    fn end_session(&mut self, cx: &mut Context<Self>) {
        self.pulse = Default::default();
        self.api = None;
        self.request_id += 1;
        self.meta_generation += 1;
        self.form = Default::default();
        self.options_open = false;
        self.choices = Default::default();
        self.panel_data = V::Null;
        self.lookups = Default::default();
        self.nav = Default::default();
        self.push_scan = Arc::new(());
        self.push_generation += 1;
        self.pushes.clear();
        self.polling.snapshot = None;
        self.access.projects_missing = false;
        self.pending_pulls = Default::default();
        self.tabs = Default::default();
        self.chat = Default::default();
        self.notes = Default::default();
        self.feed = Default::default();
        self.dashboard = Default::default();
        self.runs.clear();
        self.jobs = Default::default();
        self.reset_notifications();
        self.insights = Default::default();
        self.reset_media(cx);
        self.profile = Default::default();
        self.data = Default::default();
        self.tab = 0;
        self.panel.clear();
        self.details.clear();
        markdown::clear_cache();
        chat::clear_render_cache();
        review::clear_blocks();
        self.avatars.clear();
        self.pending_avatars.clear();
        self.open_row = None;
    }

    /// Loads the complete dashboard, for example after a change made in Diffy.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.local_profile() {
            return;
        }
        self.polling.complete_pending = true;
        self.sync_dashboard(cx)
    }

    /// Polls with one small request unless a complete search is requested.
    fn sync_dashboard(&mut self, cx: &mut Context<Self>) {
        if self.signed_out || self.busy {
            return;
        }
        let complete = std::mem::take(&mut self.polling.complete_pending);
        self.busy = true;
        self.error = None;
        self.polling.begin();
        let refresh = self.polling.last;
        Self::loading_started_if(cx, move |b, _| {
            b.polling.refreshing && b.polling.last == refresh
        });
        let seq = self.edits.seq;
        cx.notify();
        let current = self.api.clone();
        let previous = self.data.clone();
        let started = std::time::Instant::now();
        let (sender, receiver) =
            async_channel::bounded::<(Arc<api::Backend>, Arc<Overview>, i64)>(1);
        let preview = cx.spawn(async move |this, cx| {
            let Ok((api, data, at)) = receiver.recv().await else {
                return;
            };
            let (reader, viewer) = (api.clone(), data.clone());
            let avatar = cx
                .background_spawn(async move { cached_viewer_avatar(&reader, &viewer) })
                .await;
            let _ = this.update(cx, |b, cx| {
                if b.busy && b.api.is_none() {
                    if std::env::var_os("DIFFY_TIMINGS").is_some() {
                        eprintln!("Diffy: saved snapshot {:?}", started.elapsed());
                    }
                    b.api = Some(api);
                    b.avatars.extend(avatar);
                    b.data = data;
                    b.polling.snapshot = Some(at);
                    b.restore_tabs(cx);
                    b.fill_tabs_from_snapshot();
                    cx.notify();
                }
            });
        });
        let cold = current.is_none();
        let (updates, parts) =
            async_channel::unbounded::<(Arc<api::Backend>, SearchPart, V, Vec<Arc<V>>)>();
        let partial = cx.spawn(async move |this, cx| {
            while let Ok((api, part, viewer, mut rows)) = parts.recv().await {
                let _ = this.update(cx, |b, cx| {
                    if !b.busy || b.api.as_ref().is_some_and(|old| !Arc::ptr_eq(old, &api)) {
                        return;
                    }
                    b.api = Some(api);
                    let data = Arc::make_mut(&mut b.data);
                    data.viewer = viewer;
                    rows.retain(|v| !b.pending_pulls.hidden(text(v, "id")));
                    data.include(part, rows);
                    b.restore_tabs(cx);
                    cx.notify();
                });
            }
        });
        let task = cx.background_spawn(async move {
            let Some(token) = github::token()? else {
                return Ok(None);
            };
            let login = text(&previous.viewer, "login").to_owned();
            let (mut api, previous, mut new_session) = match &current {
                Some(api) if api.uses_token(&token) => (api.clone(), Some(previous), false),
                _ => {
                    let api = Arc::new(api::Backend::new(token)?);
                    let snapshot = Overview::cached(&api).map(|(data, at)| (Arc::new(data), at));
                    if current.is_none()
                        && let Some((data, at)) = &snapshot
                    {
                        let _ = sender.try_send((api.clone(), data.clone(), *at));
                    }
                    (api, snapshot.map(|(data, _)| data), true)
                }
            };
            drop(sender);
            let ready = started.elapsed();
            let result = overview(&api, previous.as_deref(), complete, |part, viewer, rows| {
                if cold && previous.is_none() && viewer["login"].is_string() {
                    let _ = updates.try_send((api.clone(), part, viewer.clone(), rows.to_vec()));
                }
            });
            drop(updates);
            if result.as_ref().is_err_and(|e| *e == failures::SIGN_IN)
                && let Some(cache) = &api.cache
            {
                cache.discard(data::SNAPSHOT);
            }
            let data = result?;
            // A renewed token of the same account keeps open chats, drafts and requests.
            if let Some(open) = current
                && !Arc::ptr_eq(&open, &api)
                && !login.is_empty()
                && text(&data.viewer, "login").eq_ignore_ascii_case(&login)
            {
                open.adopt(&api);
                api = open;
                new_session = false;
            }
            let projects_missing = api.lacks_project_scope()
                && !github::projects_declined(text(&data.viewer, "login"));
            if std::env::var_os("DIFFY_TIMINGS").is_some() {
                eprintln!(
                    "Diffy: auth/client {:?}, overview {:?}, total {:?}",
                    ready,
                    started.elapsed() - ready,
                    started.elapsed()
                );
            }
            let avatar = if new_session {
                cached_viewer_avatar(&api, &data)
            } else {
                None
            };
            Ok::<_, &'static str>(Some((api, data, avatar, projects_missing)))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            // The snapshot must appear even if the connection fails immediately.
            preview.await;
            partial.await;
            let _ = this.update(cx, |b, cx| {
                b.busy = false;
                b.polling.complete(result.as_ref().err().copied());
                b.polling.resume = b.api.as_ref().and_then(|api| api.paused_until());
                b.access.expired = matches!(&result, Err(e) if *e == failures::SIGN_IN);
                match result {
                    Ok(None) => {
                        // Missing credentials are a normal first launch, not an error.
                        if let Some(old) = b.api.take() {
                            cx.background_spawn(async move {
                                if let Some(cache) = &old.cache {
                                    cache.discard(data::SNAPSHOT);
                                }
                            })
                            .detach();
                        }
                        b.end_session(cx);
                    }
                    Ok(Some((api, mut data, avatar, projects_missing))) => {
                        let old = text(&b.data.viewer, "login");
                        let switched = b.api.as_ref().is_some_and(|old| !Arc::ptr_eq(old, &api))
                            || !old.is_empty()
                                && !old.eq_ignore_ascii_case(text(&data.viewer, "login"));
                        let snapshot = b.polling.snapshot.take().is_some();
                        b.access.projects_missing = projects_missing;
                        if switched {
                            b.tabs = Default::default();
                            b.chat = Default::default();
                            b.notes = Default::default();
                            b.feed = Default::default();
                            b.dashboard = Default::default();
                            b.runs.clear();
                            b.jobs = Default::default();
                            b.reset_notifications();
                            b.insights = Default::default();
                            b.reset_media(cx);
                            b.lookups = Default::default();
                            b.profile = Default::default();
                            b.meta_generation += 1;
                            b.edits = Default::default();
                            b.pending_pulls = Default::default();
                            b.avatars.clear();
                            b.pending_avatars.clear();
                            b.details.clear();
                            b.open_row = None;
                            b.form = Default::default();
                            b.panel.clear();
                        }
                        let changed = cold || !data.unchanged(&b.data);
                        let saved = data.clone();
                        let cache_api = api.clone();
                        cx.background_spawn(async move {
                            if changed {
                                saved.save(&cache_api)
                            } else if let Some(cache) = &cache_api.cache {
                                cache.confirm(data::SNAPSHOT)
                            }
                        })
                        .detach();
                        if let Some((url, image)) = avatar {
                            b.avatars.entry(url).or_insert(image);
                        }
                        b.pulse.account(text(&data.viewer, "login"));
                        b.pulse.activity(!b.polling.inactive, false);
                        // Differences to an old snapshot are not news.
                        if !snapshot {
                            b.pulse.changed(&b.data, &data);
                        }
                        b.observe_pulls(&data);
                        b.pending_pulls.reconcile(&mut data);
                        b.api = Some(api.clone());

                        let data = if data.unchanged(&b.data) {
                            b.data.clone()
                        } else {
                            Arc::new(data)
                        };
                        if b.data.viewer["login"] == data.viewer["login"] {
                            let old = b.data.clone();
                            let previous: HashMap<_, _> =
                                old.assigned.iter().map(|p| (text(p, "id"), p)).collect();
                            for pull in data.assigned.iter().filter(|p| pr(p)) {
                                if let Some(before) = previous.get(text(pull, "id")) {
                                    b.request_stale_reviews(before, pull, cx);
                                }
                            }
                        }
                        b.data = data.clone();
                        if switched && b.tab == profile::PAGE {
                            b.load_profile(false, cx)
                        } else if cold || switched || snapshot {
                            b.warm_statistics(false, cx)
                        }
                        b.recheck_merge_status(data.assigned.iter().chain(&data.reviews), cx);
                        b.restore_tabs(cx);
                        b.edits.settle(seq);
                        b.sync_details(cx);
                        if snapshot {
                            b.renew_tabs(cx);
                        }
                        let timer = cx.background_executor().timer(Duration::from_millis(650));
                        cx.spawn(async move |this, cx| {
                            timer.await;
                            let _ = this.update(cx, |b, cx| {
                                if !b.polling.inactive {
                                    b.warm_visible(cx);
                                }
                            });
                        })
                        .detach();
                        b.reload_page(cx);
                        b.refresh_notifications(cx);
                        if !b.polling.inactive {
                            b.load_pushes(cx);
                        }
                        b.check_chat_merges(cx);
                        let viewer_url = avatar_url(&data.viewer).to_owned();
                        let known = b.avatars.keys().cloned().collect();
                        cx.spawn(async move |this, cx| {
                            let urls = cx
                                .background_spawn(async move { avatar_urls(&data, known) })
                                .await;
                            // Show a newly downloaded profile picture without waiting for other users.
                            let first = usize::from(urls.first() == Some(&viewer_url));
                            let (viewer, others) = urls.split_at(first);
                            for chunk in viewer.chunks(1).chain(others.chunks(12)) {
                                if !avatar_batch(&this, cx, &api, chunk).await {
                                    break;
                                }
                            }
                        })
                        .detach();
                        if (b.pulse.returning() || b.tab == 2 && b.tabs.current().is_none())
                            && b.feed.due()
                        {
                            b.load_runs(cx)
                        } else if b.tab != 2 && !b.polling.inactive {
                            b.check_approvals(cx)
                        }
                    }
                    Err(e) => {
                        b.polling.complete_pending |= complete;
                        if e == failures::SIGN_IN && b.polling.snapshot.is_some() {
                            let _ = b.notes.flush();
                            let _ = b.tabs.save(b.tab);
                            b.end_session(cx);
                        }
                        if b.api.is_none() {
                            b.error = Some(e)
                        }
                    }
                }
                if std::mem::take(&mut b.polling.manual_pending) && b.api.is_some() {
                    b.manual_refresh(cx);
                } else if b.polling.complete_pending && b.polling.error.is_none() && b.api.is_some()
                {
                    b.refresh(cx);
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn poll(&mut self, cx: &mut Context<Self>) {
        if !self.panel.is_empty()
            || self.api.is_none()
            || self.local_profile()
            || self.busy
            || self.tabs.review().sending
        {
            return;
        }
        let due = self.polling.due(failures::now());
        if (self.tab == 2 && self.tabs.current().is_none() || self.tabs.factory_open())
            && !self.polling.inactive
        {
            self.poll_runs(cx);
        }
        if due {
            if self.tabs.review_item().is_some() {
                self.polling.last = Some(Instant::now());
                self.polling.resume = None;
                self.refresh_notifications(cx);
            } else {
                self.sync_dashboard(cx);
            }
        }
    }
}

#[test]
fn background_and_failure_intervals_recover() {
    let mut p = Polling::default();
    assert_eq!(p.interval(), 60);
    p.inactive = true;
    assert_eq!(p.interval(), 300);
    p.inactive = false;
    for _ in 0..10 {
        p.complete(Some("offline"));
    }
    assert_eq!(p.interval(), 480);
    p.complete(None);
    assert_eq!(p.interval(), 60);
}

#[test]
fn limits_pause_polling_until_their_deadline() {
    let mut p = Polling::default();
    p.begin();
    p.complete(Some(failures::LIMIT));
    p.resume = Some(1000);
    assert!(!p.due(999));
    assert!(p.due(1000));
    assert_eq!(p.interval(), 60);
    assert!(p.status().starts_with(failures::LIMIT) && p.status().contains("continues at"));
    p.begin();
    assert!(!p.due(1000));
    p.complete(Some(failures::OFFLINE));
    assert_eq!(p.interval(), 60);
    assert_eq!(p.status(), "Offline");
}

#[test]
fn refresh_indicator_waits_for_slow_requests() {
    let mut polling = Polling::default();
    polling.begin();
    assert!(!polling.show_loading());
    polling.last = Some(Instant::now() - LOADING_DELAY);
    assert!(polling.show_loading());
}
