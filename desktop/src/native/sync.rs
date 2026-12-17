use super::*;
use std::time::{Duration, Instant};
#[derive(Default)]
pub(super) struct Polling {
    last: Option<Instant>,
    inactive: bool,
    pub refreshing: bool,
    manual_pending: bool,
    failures: u32,
    pub error: Option<&'static str>,
}
impl Polling {
    pub fn begin(&mut self) {
        self.refreshing = true;
        self.last = Some(Instant::now());
        self.error = None;
    }
    pub fn complete(&mut self, error: Option<&'static str>) {
        self.refreshing = false;
        self.error = error;
        self.failures = if error.is_none() {
            0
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
}
pub(super) const LOADING_DELAY: Duration = Duration::from_millis(240);

impl Board {
    pub(super) fn loading_started(cx: &mut Context<Self>) -> Instant {
        let start = Instant::now();
        let timer = cx.background_executor().timer(LOADING_DELAY);
        cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        start
    }

    pub(super) fn start_polling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.polling.inactive = !window.is_window_active();
        cx.observe_window_activation(window, |b, window, cx| {
            b.polling.inactive = !window.is_window_active();
            b.pulse.activity(!b.polling.inactive, true);
            if !b.polling.inactive {
                if b.pulse.returning() && b.api.is_some() && !b.feed.loading {
                    b.load_runs(cx)
                }
                b.poll(cx);
                cx.notify();
            }
        })
        .detach();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let mut ticks = 0;
            loop {
                executor.timer(Duration::from_secs(1)).await;
                ticks += 1;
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
                        if ticks % 15 != 0 {
                            return;
                        }
                        if ticks % 300 == 0
                            && b.usage_loading.is_empty()
                            && b.api.is_some()
                            && b.settings["active"].is_string()
                        {
                            b.load_usage(cx);
                        }

                        b.pulse.activity(!b.polling.inactive, false);
                        b.poll(cx);
                        if !b.polling.inactive {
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
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.signed_out || self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.polling.begin();
        Self::loading_started(cx);
        let seq = self.edits.seq;
        cx.notify();
        let current = self.api.clone();
        let previous = self.data.clone();
        let started = std::time::Instant::now();
        let (sender, receiver) = async_channel::bounded::<(Arc<api::Backend>, Arc<Overview>)>(1);
        let preview = cx.spawn(async move |this, cx| {
            let Ok((api, snapshot)) = receiver.recv().await else {
                return;
            };
            let check = cx.background_spawn(async move {
                snapshot.validate(&api).then(|| {
                    let avatar = cached_viewer_avatar(&api, &snapshot);
                    (api, snapshot, avatar)
                })
            });
            if let Some((api, data, avatar)) = check.await {
                let _ = this.update(cx, |b, cx| {
                    if b.busy && b.api.is_none() {
                        if std::env::var_os("GITBOARD_TIMINGS").is_some() {
                            eprintln!("Gitboard: validated preview {:?}", started.elapsed());
                        }
                        b.api = Some(api);
                        b.avatars.extend(avatar);
                        b.data = data;
                        b.restore_tabs();
                        cx.notify();
                    }
                });
            }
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
                    b.restore_tabs();
                    cx.notify();
                });
            }
        });
        let task = cx.background_spawn(async move {
            let Some(token) = github::token()? else {
                return Ok(None);
            };
            let (api, previous, new_session) = match current {
                Some(api) if api.uses_token(&token) => (api, Some(previous), false),
                _ => {
                    let api = Arc::new(api::Backend::new(token)?);
                    let snapshot = Overview::cached(&api).map(Arc::new);
                    if current.is_none()
                        && let Some(data) = &snapshot
                    {
                        let _ = sender.try_send((api.clone(), data.clone()));
                    }
                    (api, snapshot, true)
                }
            };
            drop(sender);
            let ready = started.elapsed();
            let data = overview(&api, previous.as_deref(), |part, viewer, rows| {
                if cold && previous.is_none() && viewer["login"].is_string() {
                    let _ = updates.try_send((api.clone(), part, viewer.clone(), rows.to_vec()));
                }
            })?;
            if std::env::var_os("GITBOARD_TIMINGS").is_some() {
                eprintln!(
                    "Gitboard: auth/client {:?}, overview {:?}, total {:?}",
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
            Ok::<_, &'static str>(Some((api, data, avatar)))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            drop(preview);
            partial.await;
            let _ = this.update(cx, |b, cx| {
                b.busy = false;
                b.polling.complete(result.as_ref().err().copied());
                match result {
                    Ok(None) => {
                        // Missing credentials are a normal first launch, not an error.
                        b.pulse = Default::default();
                        b.api = None;
                        b.pending_pulls = Default::default();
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
                        b.profile = Default::default();
                        b.data = Default::default();
                        b.tab = 0;
                        b.panel.clear();
                        b.details.clear();
                        b.avatars.clear();
                        b.open_row = None;
                    }
                    Ok(Some((api, mut data, avatar))) => {
                        let switched = b.api.as_ref().is_some_and(|old| !Arc::ptr_eq(old, &api));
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
                            b.details.clear();
                            b.open_row = None;
                            b.form = Default::default();
                            b.panel.clear();
                        }
                        if cold || !data.unchanged(&b.data) {
                            let snapshot = data.clone();
                            let cache_api = api.clone();
                            cx.background_spawn(async move { snapshot.save(&cache_api) })
                                .detach();
                        }
                        if let Some((url, image)) = avatar {
                            b.avatars.entry(url).or_insert(image);
                        }
                        b.pulse.account(text(&data.viewer, "login"));
                        b.pulse.activity(!b.polling.inactive, false);
                        b.pulse.changed(&b.data, &data);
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
                        } else if cold || switched {
                            b.warm_statistics(false, cx)
                        }
                        b.recheck_merge_status(data.assigned.iter().chain(&data.reviews), cx);
                        b.restore_tabs();
                        b.edits.settle(seq);
                        b.sync_details(cx);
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
                        b.load_pushes(cx);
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
                                let owner = api.clone();
                                let batch = chunk.to_vec();
                                let images = cx
                                    .background_spawn(async move {
                                        load_avatars(&owner, batch.iter().map(String::as_str))
                                    })
                                    .await;
                                if !this
                                    .update(cx, |b, cx| {
                                        if !b
                                            .api
                                            .as_ref()
                                            .is_some_and(|current| Arc::ptr_eq(current, &api))
                                        {
                                            return false;
                                        }
                                        if !images.is_empty() {
                                            b.avatars.extend(images);
                                            cx.notify();
                                        }
                                        true
                                    })
                                    .unwrap_or(false)
                                {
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
                        if b.api.is_none() {
                            b.error = Some(e)
                        }
                    }
                }
                if std::mem::take(&mut b.polling.manual_pending) && b.api.is_some() {
                    b.manual_refresh(cx);
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn poll(&mut self, cx: &mut Context<Self>) {
        if !self.panel.is_empty() || self.api.is_none() || self.busy || self.tabs.review().sending {
            return;
        }
        let due = self
            .polling
            .last
            .is_none_or(|t| t.elapsed().as_secs() >= self.polling.interval());
        if (self.tab == 2 && self.tabs.current().is_none() || self.tabs.factory_open())
            && !self.polling.inactive
        {
            self.poll_runs(cx);
        }
        if due {
            if self.tabs.review_item().is_some() {
                self.polling.last = Some(Instant::now());
                self.refresh_notifications(cx);
            } else {
                self.refresh(cx);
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
fn refresh_indicator_waits_for_slow_requests() {
    let mut polling = Polling::default();
    polling.begin();
    assert!(!polling.show_loading());
    polling.last = Some(Instant::now() - LOADING_DELAY);
    assert!(polling.show_loading());
}
