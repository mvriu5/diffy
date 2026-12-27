use super::*;
impl Board {
    pub(super) fn detail_displayed(&self, key: &str) -> bool {
        self.open_row
            .as_ref()
            .is_some_and(|row| row.splitn(3, '-').nth(2) == Some(key))
            || self.tabs.items().any(|item| text(item, "id") == key)
    }

    pub(super) fn warm_candidates<'a>(
        &self,
        visible: impl Iterator<Item = &'a Arc<V>>,
    ) -> Vec<Arc<V>> {
        let mut seen = HashSet::new();
        let mut candidates = Vec::new();
        for item in visible {
            let id = text(item, "id");
            if id.is_empty() || !seen.insert(id) {
                continue;
            }
            let detail = self.details.get(id);
            if detail.is_some_and(|d| {
                d.version == text(item, "updatedAt")
                    && d.same_revision(item)
                    && d.state == text(checks(item), "state")
            }) {
                continue;
            }
            let visits = detail.map_or(0, |d| d.visits);
            let position = candidates.partition_point(|(count, _)| *count >= visits);
            if position < 2 {
                candidates.insert(position, (visits, item));
                candidates.truncate(2);
            }
        }
        candidates
            .into_iter()
            .map(|(_, item)| item.clone())
            .collect()
    }

    pub(crate) fn warm_visible(&mut self, cx: &mut Context<Self>) {
        if self.busy
            || self.tab != 0
            || self.tabs.current().is_some()
            || !self.panel.is_empty()
            || self.details.values().any(|d| d.loading || d.loading_files)
        {
            return;
        }
        let view = self.scroll[0].bounds();
        let candidates = {
            let bounds = self.row_bounds.borrow();
            let rows = self.rows.borrow();
            self.warm_candidates(
                rows.iter()
                    .filter(|(key, _)| bounds.get(key).is_some_and(|b| b.intersects(&view)))
                    .map(|(_, item)| item),
            )
        };
        for item in candidates {
            self.refresh_detail(&item, cx);
        }
    }

    pub(crate) fn prefetch_detail(&mut self, item: Arc<V>, cx: &mut Context<Self>) {
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(220));
        self.hover_task = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |b, cx| {
                if b.tab == 0
                    && b.panel.is_empty()
                    && !b.busy
                    && b.data
                        .assigned
                        .iter()
                        .chain(&b.data.reviews)
                        .chain(b.tabs.items())
                        .any(|v| Arc::ptr_eq(v, &item))
                {
                    b.refresh_detail(&item, cx);
                    b.prefetch_files(&item, cx);
                }
            });
        }));
    }

    /// Loads the files of smaller pull requests before they are opened, with one request.
    fn prefetch_files(&mut self, item: &V, cx: &mut Context<Self>) {
        let small = matches!(item["changedFiles"].as_u64(), Some(1..=100));
        let key = text(item, "id");
        if pr(item) && small && self.details.get(key).is_some_and(|d| d.files.is_none()) {
            self.load_changed_files(key, cx);
        }
    }

    /// Files of this exact commit that were loaded a moment ago.
    pub(crate) fn recent_files(&self, item: &V) -> Option<Arc<Vec<V>>> {
        let detail = self.details.get(text(item, "id"))?;
        let recent = detail.files_started?.elapsed().as_secs() < 60;
        match &detail.files {
            Some(Ok(files)) if recent && detail.same_revision(item) => Some(files.clone()),
            _ => None,
        }
    }

    pub(crate) fn load_detail(&mut self, item: &V, cx: &mut Context<Self>) {
        let key = text(item, "id").to_string();
        let detail = self.details.entry(key.clone()).or_default();
        detail.visits += 1;
        if self.tabs.current().is_none() {
            detail.tab = initial_tab(item);
            detail.full_description = false;
        }
        self.refresh_detail(item, cx);
        self.prefetch_files(item, cx)
    }
    pub(crate) fn refresh_detail(&mut self, item: &V, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let key = text(item, "id").to_owned();
        let detail = self.details.entry(key.clone()).or_default();
        let version = text(item, "updatedAt");
        let state = text(checks(item), "state");
        if detail.same_revision(item)
            && detail.version == version
            && detail.state == state
            && (detail.loading || detail.requested.is_some_and(|t| t.elapsed().as_secs() < 20))
        {
            return;
        }
        detail.version = version.to_owned();
        detail.state = state.to_owned();
        detail.loading = true;
        detail.refresh_error = None;
        let pending_key = key.clone();
        detail.requested = Some(Self::loading_started_if(cx, move |b, start| {
            b.details
                .get(&pending_key)
                .is_some_and(|d| d.loading && d.requested == Some(start))
                && b.detail_displayed(&pending_key)
        }));
        detail.generation += 1;
        let generation = detail.generation;
        if !detail.same_revision(item) {
            detail.reset_revision(item);
        }
        let owner = api.clone();
        let data = item.clone();
        let task = cx.background_spawn(async move { conversation(&api, &data) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|api| Arc::ptr_eq(api, &owner)) {
                    return;
                }
                let Some(detail) = b.details.get_mut(&key) else {
                    return;
                };
                if detail.generation != generation {
                    return;
                }
                detail.loading = false;
                if result.is_err() {
                    detail.requested = None;
                }
                let result = result.map(|(extra, comments)| {
                    detail.extra = Some(extra);
                    comments
                });
                if let Ok(comments) = &result {
                    let urls: HashSet<String> = comments
                        .iter()
                        .flat_map(|row| {
                            std::iter::once(row).chain(
                                nodes(&row["threads"])
                                    .iter()
                                    .flat_map(|t| nodes(&t["comments"]["nodes"])),
                            )
                        })
                        .map(|c| avatar_url(&c["author"]))
                        .filter(|url| !url.is_empty())
                        .filter(|u| !b.avatars.contains_key(*u))
                        .map(str::to_owned)
                        .collect();
                    if !urls.is_empty() {
                        let urls: Vec<_> = urls.into_iter().collect();
                        cx.spawn(async move |this, cx| {
                            avatar_batch(&this, cx, &owner, &urls).await;
                        })
                        .detach();
                    }
                }
                if let Err(err) = &result
                    && matches!(detail.comments, Some(Ok(_)))
                    && detail.extra.is_some()
                {
                    detail.refresh_error = Some(*err);
                } else {
                    detail.comments = Some(result);
                }
                if std::mem::take(&mut detail.pipeline_waiting) || b.detail_displayed(&key) {
                    cx.notify()
                }
            });
        })
        .detach();
    }
    pub(crate) fn sync_details(&mut self, cx: &mut Context<Self>) {
        if self.details.is_empty() {
            return;
        }
        let data = self.data.clone();
        let mut reload = vec![];
        let mut active = None;
        // Keep the first match, just like the dashboard's assigned/reviews/tab lookup.
        let mut items = HashMap::new();
        for item in data
            .assigned
            .iter()
            .chain(&data.reviews)
            .chain(self.tabs.items())
        {
            let id = text(item, "id");
            if self.details.contains_key(id) {
                items.entry(id).or_insert(item);
            }
        }
        self.details.retain(|id, d| {
            let Some(&item) = items.get(id.as_str()) else {
                return d.outgoing.is_some();
            };
            if self
                .open_row
                .as_ref()
                .is_some_and(|key| key.splitn(3, '-').nth(2) == Some(id.as_str()))
                && (d.version != text(item, "updatedAt")
                    || d.state != text(checks(item), "state")
                    || !d.same_revision(item)
                    || matches!(d.state.as_str(), "PENDING" | "EXPECTED")
                    || d.tab == 3
                    || d.extra.is_none())
            {
                active = Some(item.clone());
            }
            if !d.same_revision(item) {
                d.reset_revision(item);
                d.generation += 1;
                d.requested = None;
                d.loading = false;
                if d.tab == 2 && self.open_row.as_ref().is_some_and(|k| k.ends_with(id)) {
                    reload.push(id.clone())
                }
            }
            // Drop old previews only when neither a tab nor a dashboard row uses them.
            if !d.loading_files
                && d.files.is_some()
                && d.files_started
                    .is_some_and(|at| at.elapsed().as_secs() >= 120)
                && !self.open_row.as_ref().is_some_and(|key| key.ends_with(id))
                && !self.tabs.items().any(|it| text(it, "id") == id.as_str())
            {
                d.files = None;
                d.previews.get_mut().clear();
            }
            true
        });
        if let Some(item) = active {
            self.refresh_detail(&item, cx);
        }
        for id in reload {
            self.load_changed_files(&id, cx)
        }
    }
    pub(super) fn select_detail(&mut self, key: &str, tab: usize, cx: &mut Context<Self>) {
        let Some(detail) = self.details.get_mut(key) else {
            return;
        };
        if let Some(page) = self.tabs.current_mut() {
            page.section = Some(tab);
        } else {
            detail.tab = tab;
        }
        cx.notify();
        if tab == 2 {
            self.load_changed_files(key, cx);
        }
    }
    pub(crate) fn load_changed_files(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(detail) = self.details.get_mut(key) else {
            return;
        };
        if detail.loading_files || matches!(detail.files, Some(Ok(_))) {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let Some(item) = self
            .tabs
            .items()
            .chain(&self.data.assigned)
            .chain(&self.data.reviews)
            .find(|v| text(v, "id") == key && detail.same_revision(v))
            .cloned()
        else {
            return;
        };
        detail.loading_files = true;
        let pending_key = key.to_owned();
        detail.files_started = Some(Self::loading_started_if(cx, move |b, start| {
            b.details
                .get(&pending_key)
                .is_some_and(|d| d.loading_files && d.files_started == Some(start))
                && b.detail_displayed(&pending_key)
        }));
        detail.files = None;
        let started = detail.files_started;
        let id = key.to_string();
        let owner = api.clone();
        let task = cx.background_spawn(async move { pull_files(&api, &item) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner))
                    && let Some(d) = b.details.get_mut(&id)
                    && d.files_started == started
                {
                    d.files = Some(result.map(Arc::new));
                    d.loading_files = false;
                    cx.notify()
                }
            });
        })
        .detach();
    }
}

#[test]
fn changing_only_the_base_invalidates_cached_pull_files() {
    let mut board = Board::default();
    let old = json!({"id":"pr", "headRefOid":"same", "baseRefOid":"old"});
    let new = json!({"id":"pr", "headRefOid":"same", "baseRefOid":"new"});
    let detail = board.details.entry("pr".into()).or_default();
    detail.reset_revision(&old);
    detail.files_started = Some(std::time::Instant::now());
    let files = Arc::new(vec![json!({"filename":"old.rs"})]);
    detail.files = Some(Ok(files.clone()));
    detail.open.insert(0);
    assert!(Arc::ptr_eq(&board.recent_files(&old).unwrap(), &files));
    assert!(board.recent_files(&new).is_none());
    let detail = board.details.get_mut("pr").unwrap();
    detail.reset_revision(&new);
    assert!(detail.files.is_none() && detail.open.is_empty() && detail.files_started.is_none());
    assert!(detail.same_revision(&new));
}

impl Detail {
    fn same_revision(&self, item: &V) -> bool {
        self.sha == text(item, "headRefOid") && self.base_sha == text(item, "baseRefOid")
    }

    fn reset_revision(&mut self, item: &V) {
        self.sha = text(item, "headRefOid").into();
        self.base_sha = text(item, "baseRefOid").into();
        self.extra = None;
        self.files = None;
        self.files_started = None;
        self.open.clear();
        self.previews.get_mut().clear();
        self.loading_files = false;
    }

    pub(crate) fn extra(&self) -> &V {
        self.extra.as_ref().unwrap_or(&V::Null)
    }
    pub(crate) fn set_message(&mut self, message: Option<&'static str>) {
        self.message = message
    }
    pub(crate) fn loaded(&self) -> bool {
        self.extra.is_some()
    }
    pub(crate) fn set_auto_merge(&mut self, value: V) {
        if let Some(extra) = &mut self.extra {
            extra["autoMergeRequest"] = value;
        }
    }
}

#[test]
fn changing_either_revision_invalidates_the_file_preview() {
    let detail = Detail {
        sha: "head".into(),
        base_sha: "main".into(),
        ..Default::default()
    };
    assert!(detail.same_revision(&json!({"headRefOid":"head","baseRefOid":"main"})));
    assert!(!detail.same_revision(&json!({"headRefOid":"head","baseRefOid":"other"})));
    assert!(!detail.same_revision(&json!({"headRefOid":"new","baseRefOid":"main"})));
}
