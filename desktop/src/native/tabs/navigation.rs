use super::*;

fn profile_dir(root: std::path::PathBuf, local: bool) -> std::path::PathBuf {
    // A real GitHub user named "local" must never share this profile's drafts.
    if local {
        root.join("local-profile")
    } else {
        root
    }
}

#[test]
fn local_disk_state_cannot_overlap_a_github_account() {
    let root = std::path::PathBuf::from("Diffy");
    for filename in [
        "tabs-local.json",
        "chat-local.sqlite3",
        "notes-local.sqlite3",
    ] {
        assert_ne!(
            profile_dir(root.clone(), true).join(filename),
            profile_dir(root.clone(), false).join(filename),
        );
    }
}

impl Board {
    pub(crate) fn open_factory(&mut self, cx: &mut Context<Self>) {
        self.center_until = None;
        self.hover_task = None;
        if self.notifications.open {
            self.close_notifications(cx);
        }
        self.tabs.push(Target::factory(), None, false);
        if !self.local_profile() && !self.feed.loading {
            self.poll_runs(cx);
        }
        cx.notify();
    }

    pub(crate) fn restore_tabs(&mut self, cx: &mut Context<Self>) {
        if self.tabs.session_path.is_some() {
            return;
        }
        let login = text(&self.data.viewer, "login").to_ascii_lowercase();
        if login.is_empty()
            || !login
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return;
        }
        if let Some(dir) = crate::config_root() {
            let local = self.local_profile();
            let dir = profile_dir(dir, local);
            self.tabs = Tabs::load(dir.join(format!("tabs-{login}.json")));
            self.tab = match self.tabs.sidebar {
                0 | 2 if local => 4,
                section => section,
            };
            self.notes = notes::State::load(dir.join(format!("notes-{login}.sqlite3")));
            self.chat = chat::State::load(dir.join(format!("chat-{login}.json")));
            self.chat.restore_editor();
            if self.tab == 4 && self.tabs.current().is_none() {
                self.restore_chat_tab(cx);
            }
            self.find_editors(cx);
        }
    }
    pub(crate) fn sync_tabs(&mut self, cx: &mut Context<Self>) {
        if self.tabs.save(self.tab).is_err() {
            self.error = Some("Could not save open tabs.");
        }
        let active = self.tabs.active;
        for id in [active, active.and_then(|id| self.tabs.partner(id))]
            .into_iter()
            .flatten()
        {
            if self.tabs.by_id(id).is_some_and(|p| {
                !p.target.local() && p.value.is_none() && !p.loading && p.error.is_none()
            }) {
                self.reload_tab(id, cx)
            }
        }
    }
    pub(crate) fn open_repo(&mut self, path: &str, mode: TabMode, cx: &mut Context<Self>) {
        self.open_page(
            Target {
                path: path.to_owned(),
                number: None,
                pull: false,
            },
            None,
            mode,
            cx,
        );
    }

    pub(crate) fn repo_link(
        &self,
        path: &str,
        color: u32,
        size: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + Styled + use<> {
        let path = path.to_owned();
        label(path.clone(), color, size)
            .id(gpui::SharedString::from(format!("repo-{path}")))
            .when(path.contains('/'), |el| {
                el.cursor_pointer()
                    .hover(|s| s.underline())
                    .on_tab_click(cx, move |b, mode, cx| {
                        cx.stop_propagation();
                        b.open_repo(&path, mode, cx)
                    })
            })
    }
    pub(crate) fn open_review(&mut self, item: V, mode: TabMode, cx: &mut Context<Self>) {
        self.open_review_at(item, mode, None, cx)
    }
    pub(crate) fn open_review_at(
        &mut self,
        item: V,
        mode: TabMode,
        file: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else {
            return;
        };
        if mode == TabMode::Foreground {
            self.panel.clear();
            self.center_until = None;
            self.error = None;
        }
        let target = Target {
            path: repo(&item).into(),
            number: Some(number(&item)),
            pull: true,
        };
        let item = Arc::new(item);
        let Some(id) = self.tabs.open(target, Some(item.clone()), true, mode) else {
            cx.notify();
            return;
        };
        if let Some(state) = self.tabs.review_by_id(id) {
            state.jump = file;
        }
        self.load_review(id, item, api, cx);
    }
    pub(crate) fn retry_review(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let Some(page) = self.tabs.current_mut() else {
            return;
        };
        let (Some(item), Some(state)) = (page.value.clone(), page.review.as_mut()) else {
            return;
        };
        if state.load_error.is_none() || state.sending {
            return;
        }
        state.load_error = None;
        state.loaded = false;
        let id = page.id;
        self.load_review(id, item, api, cx);
    }
    pub(super) fn load_review(
        &mut self,
        id: usize,
        item: Arc<V>,
        api: Arc<api::Backend>,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.tabs.by_id(id) {
            page.started = Some(Self::loading_started_if(cx, move |b, start| {
                b.tabs.pages.iter().any(|page| {
                    page.id == id
                        && page.started == Some(start)
                        && page.review.as_ref().is_some_and(|review| !review.loaded)
                })
            }));
        }
        self.load_viewed(id, &item, &api, cx);
        let head = text(&item, "headRefOid").to_owned();
        let client = api.clone();
        let pull = item.clone();
        let recent = self.recent_files(&pull);
        let files = cx.background_spawn(async move {
            match recent {
                Some(files) => Ok(Arc::unwrap_or_clone(files)),
                None => pull_files(&client, &pull),
            }
            .map(workspace::arrange)
        });
        let client = api.clone();
        let comments = cx.background_spawn(async move { review::comments(&client, &item) });
        cx.spawn(async move |this, cx| {
            let (files, comments) = (files.await, comments.await);
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let Some(state) = b.tabs.review_by_id(id) else {
                    return;
                };
                state.loaded = true;
                match comments {
                    Ok(v) => state.comments = v,
                    Err(e) => state.load_error = Some(e),
                }
                match files {
                    Ok(v) => {
                        if let Some(current) = state.files.get(state.file) {
                            state.draft_path = text(current, "filename").into();
                        }
                        state.set_arranged_files(v);
                        drafts::reconcile(state, &head);
                        if let Some(path) = state.jump.take() {
                            state.focus_file(&path);
                        }
                    }
                    Err(e) => state.load_error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(crate) fn open_item(&mut self, item: &V, mode: TabMode, cx: &mut Context<Self>) {
        self.open_page(
            Target {
                path: repo(item).into(),
                number: Some(number(item)),
                pull: pr(item),
            },
            Some(Arc::new(item.clone())),
            mode,
            cx,
        );
    }
    pub(crate) fn open_target(&mut self, url: &str, mode: TabMode, cx: &mut Context<Self>) {
        if let Some(target) = Target::parse(url) {
            self.open_page(target, None, mode, cx)
        } else if mode == TabMode::Foreground {
            cx.open_url(url)
        }
    }
    pub(super) fn open_page(
        &mut self,
        target: Target,
        value: Option<Arc<V>>,
        mode: TabMode,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = target.chat_id() {
            self.open_chat(id, mode, cx);
            return;
        }
        if mode == TabMode::Foreground {
            self.center_until = None;
            self.hover_task = None;
            self.panel.clear();
        }
        let value = match (value, self.tabs.cached(&target)) {
            (Some(current), Some(cached))
                if current["id"] == cached["id"]
                    && current["updatedAt"].is_string()
                    && current["updatedAt"] == cached["updatedAt"]
                    && current["headRefOid"] == cached["headRefOid"]
                    && current["baseRefOid"] == cached["baseRefOid"] =>
            {
                // Preserve full page fields while preferring live dashboard values.
                let mut merged = (*cached).clone();
                if let (Some(dest), Some(src)) = (merged.as_object_mut(), current.as_object()) {
                    dest.extend(src.clone());
                }
                Some(Arc::new(merged))
            }
            (current, cached) => current.or(cached),
        };
        let Some(id) = self.tabs.open(target, value.clone(), false, mode) else {
            if mode == TabMode::Foreground
                && self
                    .tabs
                    .current()
                    .is_some_and(|page| page.needs_open_reload(value.as_deref()))
            {
                self.reload_page(cx);
            }
            cx.notify();
            return;
        };
        if let Some(v) = value.filter(|v| v["id"].is_string()) {
            if mode == TabMode::Foreground {
                self.load_detail(&v, cx);
            } else {
                self.refresh_detail(&v, cx);
            }
        }
        self.reload_tab(id, cx);
    }
    pub(crate) fn reload_page(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.active {
            self.reload_tab(id, cx)
        }
    }
    pub(super) fn reload_tab(&mut self, id: usize, cx: &mut Context<Self>) {
        let (Some(api), Some(page)) = (self.api.clone(), self.tabs.by_id(id)) else {
            return;
        };
        if page.target.local() || (page.review.is_some() && page.value.is_some()) {
            return;
        }
        if page.loading {
            page.reload_pending = true;
            return;
        }
        page.loading = true;
        page.started = Some(Self::loading_started_if(cx, move |b, start| {
            b.tabs
                .pages
                .iter()
                .any(|page| page.id == id && page.loading && page.started == Some(start))
        }));
        page.error = None;
        let id = page.id;
        let target = page.target.clone();
        let client = api.clone();
        let task =
            cx.background_spawn(async move { page_data(&client, &target.path, target.number) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let Some(page) = b.tabs.by_id(id) else {
                    return;
                };
                page.loading = false;
                if std::mem::take(&mut page.reload_pending) {
                    b.reload_tab(id, cx);
                    return;
                }
                match result {
                    Ok(v) => {
                        let item = Arc::new(v);
                        if page.review.is_some() && !pr(&item) {
                            page.error = Some("This pull request is unavailable.");
                            cx.notify();
                            return;
                        }
                        let cache_target = page.target.clone();
                        let renamed = page.item_title() != text(&item, "title");
                        let previous = page.value.replace(item.clone());
                        if page.target.number.is_none() {
                            files::sync_root(page, &item);
                            if previous.as_ref().map(|v| commits::head(v))
                                != Some(commits::head(&item))
                            {
                                page.commits = None;
                            }
                        }
                        if page.review.is_some() {
                            b.load_review(id, item.clone(), api.clone(), cx);
                        } else if page.target.number.is_some() {
                            page.target.pull = pr(&item);
                            let files = page.section == Some(2);
                            b.refresh_detail(&item, cx);
                            if files {
                                b.load_changed_files(text(&item, "id"), cx);
                            }
                        }
                        if let Some(before) = previous.as_deref()
                            && before["id"] == item["id"]
                            && !b.data.assigned.iter().any(|p| p["id"] == item["id"])
                        {
                            b.request_stale_reviews(before, &item, cx);
                        }
                        if pr(&item) {
                            // A new commit needs a full dashboard row, including checks and reviews.
                            if previous
                                .as_deref()
                                .is_none_or(|old| !same_pull_revision(old, &item))
                                && b.data.assigned.iter().chain(&b.data.reviews).any(|row| {
                                    row["id"] == item["id"] && !same_pull_revision(row, &item)
                                })
                            {
                                b.manual_refresh(cx);
                            }
                            b.sync_merge_status(&item);
                            b.recheck_merge_status(std::iter::once(&item), cx);
                        }
                        b.tabs.remember(cache_target, item.clone());
                        b.tabs.dirty |= renamed;
                        let users = nodes(&item["assignees"]["nodes"])
                            .iter()
                            .chain(
                                nodes(&item["reviewRequests"]["nodes"])
                                    .iter()
                                    .map(|r| &r["requestedReviewer"]),
                            )
                            .chain(
                                nodes(&item["latestOpinionatedReviews"]["nodes"])
                                    .iter()
                                    .map(|r| &r["author"]),
                            );
                        b.load_user_avatars(users, cx);
                    }
                    Err(e) => page.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
