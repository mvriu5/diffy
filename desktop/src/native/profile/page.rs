use super::*;
impl Board {
    fn switch_profile(
        &self,
        target: github::Session,
        unsaved: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let local = target == github::Session::Local;
        button(if local {
            "Use local chat"
        } else if self.local_profile() {
            "Back to sign-in"
        } else if unsaved {
            "Save drafts and sign out"
        } else {
            "Sign out"
        })
        .id(if local { "switch-local" } else { "logout" })
        .when(!local && !self.local_profile(), |el| {
            el.text_color(rgb(RED))
        })
        .on_click(cx.listener(move |b, _, window, cx| {
            if b.tabs.reviews().any(|r| r.sending)
                || b.item_action.busy
                || b.form.busy
                || b.chat.has_running_session()
            {
                b.profile.logout_error = Some("Finish active tasks before switching profiles.");
                cx.notify();
                return;
            }
            if !b.notes.flush() || !b.chat.flush() || b.tabs.save(b.tab).is_err() {
                b.profile.logout_error =
                    Some("Could not save notes, chats or drafts. Retry before switching profiles.");
                cx.notify();
                return;
            }
            if let Err(e) = target.save() {
                b.profile.logout_error = Some(e);
                cx.notify();
                return;
            }
            if !local && let Some(db) = b.api.as_ref().and_then(|api| api.cache.as_ref()) {
                db.forget_snapshot(data::SNAPSHOT);
                db.forget_snapshot(profile::CACHE_KEY);
                db.forget_snapshot(activity::COMMIT_KEY);
            }
            // Isolate outstanding async callbacks on the old entity.
            window.replace_root(cx, Board::new);
        }))
    }
}

impl Board {
    pub(crate) fn profile_page(&self, width: f32, cx: &mut Context<Self>) -> Div {
        if self.local_profile() {
            return col()
                .items_start()
                .gap(px(14.))
                .child(label("Local profile", FG, 22.).font_weight(FontWeight::SEMIBOLD))
                .child(label("Chats, notes and tabs are stored separately from GitHub accounts. Your configured AI providers still receive the messages you send.", MUTED, 14.).whitespace_normal())
                .child(self.switch_profile(github::Session::Disconnected, false, cx))
                .when_some(self.profile.logout_error, |el, e| el.child(error_notice(e)));
        }
        let viewer = &self.data.viewer;
        let login = text(viewer, "login");
        let url = format!("https://github.com/{login}");
        let repos = &self.profile.repos;
        let name = if repos.name.trim().is_empty() {
            viewer["name"]
                .as_str()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(login)
        } else {
            &repos.name
        };
        let unsaved = self.tabs.reviews().any(|r| r.unsaved());
        let header = row()
            .gap(px(14.))
            .flex_wrap()
            .child(
                row()
                    .flex_1()
                    .min_w(px(170.))
                    .gap(px(14.))
                    .child(
                        div()
                            .rounded_full()
                            .p(px(3.))
                            .border_1()
                            .border_color(tinted(self.accent.light, 110))
                            .child(self.avatar(viewer).size(px(52.))),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(
                                label(name.to_owned(), FG, 22.)
                                    .line_height(px(28.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                row().gap(px(5.)).child(
                                    label(format!("@{login}"), MUTED, 13.)
                                        .truncate()
                                        .id("profile-user")
                                        .cursor_pointer()
                                        .hover(|style| style.underline().text_color(rgb(FG)))
                                        .on_click(move |_, _, cx| cx.open_url(&url)),
                                ),
                            ),
                    ),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        ghost()
                            .id("help")
                            .child(label("Help", MUTED, 13.))
                            .side_tip("profile-help", self, cx, || tooltip_label("Help", FG))
                            .on_click(cx.listener(|b, _, _, cx| b.action("help", cx))),
                    )
                    .child(self.switch_profile(github::Session::Local, unsaved, cx))
                    .child(self.switch_profile(github::Session::Disconnected, unsaved, cx)),
            );
        let mut page = col()
            .gap(px(22.))
            .flex_none()
            .child(header)
            .when(unsaved, |el| {
                el.child(
                    label(
                        "Review drafts stay on this device for your account.",
                        GOLD,
                        13.,
                    )
                    .whitespace_normal(),
                )
            })
            .when_some(self.profile.logout_error, |el, e| el.child(error_notice(e)));
        let room = (width - PAGE_LEFT - PAGE_RIGHT).min(912.);
        page = page.child(self.statistics(room, cx));
        let mut list = card();
        for (group_index, ((kind, owner), rows)) in repos.groups(login).into_iter().enumerate() {
            let key = format!("{kind}-{owner}");
            let open = !self.profile.folded.contains(&key);
            let heading = match kind {
                0 => "My repositories".to_owned(),
                1 => owner,
                _ => "Shared with me".to_owned(),
            };
            list = list.child(
                row()
                    .id(("repo-group", group_index))
                    .px(px(15.))
                    .h(px(42.))
                    .gap(px(9.))
                    .bg(rgb(SURFACE))
                    .when(group_index > 0, |el| {
                        el.border_t_1().border_color(rgb(LINE))
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .child(motion::chevron(open, MUTED))
                    .child(
                        label(heading, FG, 13.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(count_badge(rows.len(), MUTED, ACTIVE))
                    .when(kind == 1, |el| {
                        el.child(div().flex_1())
                            .child(label("Organization", DIM, 11.))
                    })
                    .on_click(cx.listener(move |b, _, _, cx| {
                        if !b.profile.folded.remove(&key) {
                            b.profile.folded.insert(key.clone());
                        }
                        cx.notify()
                    })),
            );
            if !open {
                continue;
            }
            for (i, r) in rows {
                let name = text(r, "nameWithOwner").to_owned();
                let lang = &r["primaryLanguage"];
                let color = u32::from_str_radix(text(lang, "color").trim_start_matches('#'), 16)
                    .unwrap_or(DIM);
                let pushed = notifications::ago(text(r, "pushedAt"));
                let stars = r["stargazerCount"].as_u64().unwrap_or_default();
                let status = if r["isArchived"] == true {
                    "Archived"
                } else if r["isPrivate"] == true {
                    "Private"
                } else if r["isFork"] == true {
                    "Fork"
                } else {
                    ""
                };
                list = list.child(
                    row()
                        .id(("profile-repo", i))
                        .px(px(15.))
                        .h(px(50.))
                        .gap(px(10.))
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(HOVER)))
                        .child(icon("repo", MUTED))
                        .child(
                            label(
                                if kind == 2 {
                                    name.clone()
                                } else {
                                    name.split_once('/')
                                        .map_or(name.as_str(), |(_, repo)| repo)
                                        .to_owned()
                                },
                                FG,
                                13.,
                            )
                            .font_weight(FontWeight::MEDIUM)
                            .min_w_0()
                            .truncate(),
                        )
                        .when(!status.is_empty(), |el| {
                            el.child(
                                label(status, MUTED, 11.)
                                    .px(px(6.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(rgb(LINE)),
                            )
                        })
                        .child(div().flex_1())
                        .when(room >= 600., |el| {
                            el.child(row().gap(px(6.)).w(px(118.)).flex_none().when(
                                lang["name"].is_string(),
                                |el| {
                                    el.child(dot(color)).child(
                                        label(text(lang, "name").to_owned(), MUTED, 12.).truncate(),
                                    )
                                },
                            ))
                            .child(
                                label(format!("★ {stars}"), MUTED, 12.)
                                    .w(px(55.))
                                    .flex_none(),
                            )
                        })
                        .when(room >= 405., |el| {
                            el.child(label(pushed, DIM, 12.).w(px(112.)).flex_none().text_right())
                        })
                        .child(icon("right", DIM))
                        .on_tab_click(cx, move |b, mode, cx| b.open_repo(&name, mode, cx)),
                );
            }
        }
        if let Some(e) = repos.error {
            list = list.child(
                div()
                    .p(px(12.))
                    .child(retry_row("repo-retry", e, cx, |b, cx| {
                        b.load_profile_repos(b.profile.repos.retry_more, true, cx)
                    })),
            )
        } else if repos.loading {
            list = list.child(
                div()
                    .p(px(16.))
                    .child(motion::activity("Loading repositories…")),
            )
        } else if repos.items.is_empty() {
            list = list.child(
                col()
                    .items_center()
                    .p(px(16.))
                    .gap(px(6.))
                    .child(motion::emblem("repo", self.accent))
                    .child(label("No repositories found.", MUTED, 13.)),
            )
        } else if repos.next.is_some() {
            list = list.child(
                ghost()
                    .id("profile-more")
                    .h(px(42.))
                    .child("Load more")
                    .on_click(cx.listener(|b, _, _, cx| b.load_profile_repos(true, false, cx))),
            )
        }
        page.child(
            col()
                .gap(px(10.))
                .child(
                    row()
                        .gap(px(8.))
                        .child(heading("Repositories"))
                        .when(repos.total > 0, |el| {
                            el.child(count_badge(repos.total, MUTED, ACTIVE))
                        })
                        .child(div().flex_1())
                        .child(label("Recently pushed", DIM, 12.)),
                )
                .child(list),
        )
    }
}
