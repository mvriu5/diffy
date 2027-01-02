use super::*;

impl Thread {
    // Keep real provider IDs in requests and saved sessions, including in Auto.
    pub(super) fn set_route(&mut self, provider: &str, model: &str) -> bool {
        let switched = !self.provider.is_empty() && self.provider != provider;
        if switched {
            self.full_access = false;
            self.grants = Default::default();
            self.native_session = None;
            self.capabilities = Default::default();
        }
        self.provider = provider.into();
        self.model = model.into();
        switched
    }
}

fn friendly_id(id: &str) -> String {
    id.split(['-', '_'])
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.eq_ignore_ascii_case("gpt") {
                return "GPT".into();
            }
            let mut word = s.to_owned();
            if let Some(first) = word.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            word
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Board {
    pub(super) fn uses_auto(&self, t: &Thread) -> bool {
        t.auto_model
            || (t.provider.is_empty()
                && !t.busy
                && self
                    .chat
                    .store
                    .last_model
                    .as_ref()
                    .is_some_and(|(p, _)| p == "auto"))
    }

    // Local routing only. Never send a classification prompt to either provider.
    pub(super) fn route_model(&self, mode: Mode, prompt: &str, attached: bool) -> (&str, &str) {
        let preferred = match mode {
            Mode::Agent => "codex",
            Mode::Plan => "claude",
            Mode::Ask => text(&self.settings, "active"),
        };
        let now = jiff::Timestamp::now();
        let Some(provider) = ["codex", "claude", "grok"]
            .into_iter()
            .filter(|p| self.connected(p))
            .min_by_key(|p| {
                let pressure = self
                    .limits(p)
                    .into_iter()
                    .flatten()
                    .filter(|w| w.reset.is_none_or(|reset| reset > now))
                    .map(|w| {
                        if w.used >= 100. {
                            2
                        } else if w.used >= 95. {
                            1
                        } else {
                            0
                        }
                    })
                    .max()
                    .unwrap_or(0);
                (pressure, *p != preferred)
            })
        else {
            return ("", "");
        };
        let models = nodes(&self.settings["options"][provider]);
        let configured = text(&self.settings["models"], provider);
        if mode == Mode::Ask
            && !attached
            && !prompt.is_empty()
            && prompt.chars().count() <= 180
            && let Some(small) = models
                .iter()
                .map(|m| text(m, "id"))
                .find(|id| id.split('-').any(|part| matches!(part, "mini" | "haiku")))
        {
            return (provider, small);
        }
        let model = if !configured.is_empty()
            && (models.is_empty()
                || models
                    .iter()
                    .any(|m| m["id"] == configured || m["alias"] == configured))
        {
            configured
        } else {
            models
                .iter()
                .find(|m| m["is_default"] == true)
                .map(|m| text(m, "id"))
                .unwrap_or_default()
        };
        (provider, model)
    }

    // The catalog normally loads when opening AI settings. Chat must work on its own.
    pub(super) fn load_chat_models(&mut self, cx: &mut Context<Self>) {
        if self.chat.loading_models
            || !self.connected("claude")
            || !self.settings["options"]["claude"].is_null()
        {
            return;
        }
        self.chat.loading_models = true;
        let task = cx.background_spawn(async {
            ai::handle(r#"{"action":"claudemodels"}"#)
                .ok()
                .and_then(|json| serde_json::from_str::<V>(&json).ok())
                .filter(V::is_array)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.chat.loading_models = false;
                if b.connected("claude")
                    && let Some(models) = result
                {
                    b.settings["options"]["claude"] = models;
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn model_label(&self, provider: &str, model: &str) -> String {
        if model.is_empty() {
            return match provider {
                "codex" => "Codex default",
                "claude" => "Claude default",
                "grok" => "Grok default",
                _ => "Model",
            }
            .into();
        }
        let title = nodes(&self.settings["options"][provider])
            .iter()
            .find(|v| v["id"] == model || v["alias"] == model)
            .map(|v| text(v, "label"))
            .unwrap_or_default();
        if title.is_empty() || title.eq_ignore_ascii_case(model) {
            friendly_id(model)
        } else {
            title.into()
        }
    }

    pub(super) fn model_menu(&self, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let (current, selected) = self.chat_model(t);
        let automatic = self.uses_auto(t);
        let compare = !automatic && t.id == 0 && t.project.is_some() && t.can_edit();
        let peer = compare && t.choosing_peer;
        let Some(active) = [t.model_tab, current, "codex", "claude", "grok"]
            .into_iter()
            .find(|id| !id.is_empty() && self.connected(id))
        else {
            return col().p(px(8.)).child(label(
                "Connect a provider in Settings → AI.",
                MUTED,
                13.,
            ));
        };
        let show_auto = automatic && t.model_tab.is_empty();
        let mut tabs = row().gap(px(6.)).flex_none();
        if !peer {
            let auto = row()
                .id("auto-model")
                .gap(px(5.))
                .py(px(8.))
                .px(px(9.))
                .rounded(px(BUTTON_RADIUS))
                .border_1()
                .bg(rgb(if show_auto { self.accent.dark } else { BG }))
                .border_color(rgb(if show_auto { self.accent.base } else { LINE }))
                .child(icon("spark", self.accent.light).size(px(15.)))
                .child(label("Auto", FG, 13.).font_weight(FontWeight::SEMIBOLD))
                .cursor_pointer()
                .hover(|s| s.border_color(rgb(DIM)));
            tabs = tabs.child(self.picker_choice(auto, None, cx, |b, cx| {
                b.select_chat_model("auto", "");
                b.save_chat();
                cx.notify()
            }));
        }
        for (provider, caption) in [("codex", "Codex"), ("claude", "Claude"), ("grok", "Grok")] {
            if !self.connected(provider) {
                continue;
            }
            let on = !show_auto && provider == active;
            tabs = tabs.child(
                col()
                    .id(provider)
                    .flex_1()
                    .gap(px(3.))
                    .p(px(7.))
                    .rounded(px(BUTTON_RADIUS))
                    .border_1()
                    .bg(rgb(if on { self.accent.dark } else { BG }))
                    .border_color(rgb(if on { self.accent.base } else { LINE }))
                    .child(
                        row()
                            .gap(px(7.))
                            .child(settings::provider_mark(provider).size(px(17.)))
                            .child(label(caption, FG, 13.).font_weight(FontWeight::SEMIBOLD))
                            .child(div().flex_1())
                            .child(radio(self.accent, on)),
                    )
                    .child(self.usage_summary(provider))
                    .when(!on, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.border_color(rgb(DIM)))
                            .map(|el| {
                                self.picker_choice(el, None, cx, move |b, cx| {
                                    b.chat_mut().model_tab = provider;
                                    cx.notify()
                                })
                            })
                    }),
            );
        }
        let mut menu = col().p(px(4.)).gap(px(6.));
        if !peer {
            menu = menu.child(
                label("Auto may share this chat and its sources with any connected provider. It considers task type and usage limits.", MUTED, 12.)
                    .whitespace_normal().px(px(4.))
            );
        }
        if show_auto {
            return menu.child(tabs);
        }
        if compare {
            let switch = ghost()
                .id("toggle-compare")
                .child(icon(
                    if peer { "arrow-left" } else { "swap-panes" },
                    self.accent.light,
                ))
                .child(if peer { "Back" } else { "Compare" })
                .map(|el| {
                    self.picker_choice(el, None, cx, move |b, cx| {
                        b.chat_mut().choosing_peer = !peer;
                        cx.notify()
                    })
                });
            menu = menu.child(
                row()
                    .justify_between()
                    .px(px(4.))
                    .child(
                        label(
                            if peer {
                                "Choose a second model"
                            } else {
                                "Choose model"
                            },
                            FG,
                            13.,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(switch),
            );
        }
        let provider = if active == "grok" {
            "grok"
        } else if active == "claude" {
            "claude"
        } else {
            "codex"
        };
        let mut ids = vec![""];
        for id in nodes(&self.settings["options"][provider])
            .iter()
            .map(|v| text(v, "id"))
            .chain(std::iter::once(text(&self.settings["models"], provider)))
            .chain((current == provider).then_some(selected))
        {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let index = usize::from(provider == "claude")
            + 2 * usize::from(provider == "grok")
            + 3 * usize::from(peer);
        let mut list = col()
            .id(("model-choices", index))
            .track_scroll(&self.chat.picker.borrow().scroll)
            .max_h(px(160.))
            .overflow_y_scroll();
        for (i, id) in ids.into_iter().enumerate() {
            let primary = !automatic && current == provider && id == selected;
            let secondary = t
                .compare_model
                .as_ref()
                .is_some_and(|(p, m)| p == provider && m == id);
            let chosen = if peer { secondary } else { primary };
            let model = id.to_owned();
            list = list.child(
                select_option(("chat-model", i), chosen)
                    .child(
                        label(self.model_label(provider, id), FG, 13.)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    )
                    .when(chosen, |el| el.child(icon("check", self.accent.light)))
                    .when(peer && primary, |el| {
                        el.cursor_default().child(label("First model", MUTED, 12.))
                    })
                    .when(!peer || !primary, |el| {
                        self.picker_choice(el, Some(i), cx, move |b, cx| {
                            if peer {
                                let t = b.chat_mut();
                                t.compare_model = Some((provider.into(), model.clone()));
                                t.menu = "";
                            } else {
                                b.select_chat_model(provider, &model);
                                b.save_chat();
                            }
                            cx.notify()
                        })
                    }),
            );
        }
        let content = col().child(list).when(
            provider == "claude" && self.settings["options"]["claude"].is_null(),
            |el| {
                if self.chat.loading_models {
                    el.child(loading_lines(2))
                } else {
                    el.child(retry_row(
                        "retry-models",
                        "Model list unavailable.",
                        cx,
                        |b, cx| b.load_chat_models(cx),
                    ))
                }
            },
        );
        menu.child(tabs)
            .child(if cx.reduce_motion() {
                content.into_any_element()
            } else {
                motion::page(content, index).into_any_element()
            })
            .when(
                !automatic
                    && !peer
                    && active == current
                    && !self.effort_levels(current, selected).is_empty(),
                |el| el.child(self.effort_menu(cx)),
            )
    }
}

#[test]
fn auto_routes_connected_catalogs_and_avoids_exhausted_providers() {
    let mut b = Board {
        settings: json!({
            "connected": ["claude", "codex"], "active": "codex",
            "models": {"claude":"sonnet"},
            "options": {"codex": [{"id":"gpt-main","is_default":true},{"id":"gpt-mini"}]}
        }),
        ..Default::default()
    };
    assert_eq!(
        b.route_model(Mode::Ask, "Explain this", false),
        ("codex", "gpt-mini")
    );
    assert_eq!(
        b.route_model(Mode::Ask, "Analyze", true),
        ("codex", "gpt-main")
    );
    assert_eq!(
        b.route_model(Mode::Agent, "Build", false),
        ("codex", "gpt-main")
    );
    assert_eq!(
        b.route_model(Mode::Plan, "Plan", false),
        ("claude", "sonnet")
    );
    b.usage.insert(
        "codex".into(),
        Ok([
            None,
            Some(ai::usage::WindowUsage {
                used: 100.,
                reset: None,
            }),
        ]),
    );
    assert_eq!(
        b.route_model(Mode::Agent, "Build", false),
        ("claude", "sonnet")
    );
    b.settings["connected"] = json!(["codex"]);
    assert_eq!(
        b.route_model(Mode::Plan, "Plan", false),
        ("codex", "gpt-main")
    );
    b.settings["connected"] = json!(["grok"]);
    b.settings["models"]["grok"] = json!("grok-build-latest");
    assert_eq!(
        b.route_model(Mode::Agent, "Build", false),
        ("grok", "grok-build-latest")
    );
    b.settings["connected"] = json!([]);
    assert_eq!(b.route_model(Mode::Plan, "Plan", false), ("", ""));
}

#[test]
fn auto_persists_without_becoming_a_cli_provider() {
    let mut b = Board {
        settings: json!({"active":"claude", "connected":["claude"]}),
        ..Default::default()
    };
    b.select_chat_model("auto", "");
    let saved = serde_json::to_vec(&b.chat.store).unwrap();
    b.chat = State::default();
    b.chat.store = serde_json::from_slice(&saved).unwrap();
    assert!(b.uses_auto(&b.chat.draft));
    assert_eq!(b.chat_model(&b.chat.draft), ("claude", ""));
    let mut t = Thread {
        auto_model: true,
        provider: "codex".into(),
        full_access: true,
        ..Default::default()
    };
    assert!(t.set_route("claude", "sonnet"));
    assert!(!t.full_access);
    b.select_chat_model("codex", "a");
    assert!(!b.uses_auto(&b.chat.draft));
    let restored: Thread = serde_json::from_value(json!(t)).unwrap();
    assert!(b.uses_auto(&restored));
    assert_eq!(b.chat_model(&restored), ("claude", "sonnet"));
}

#[test]
fn chat_model_titles_prefer_catalog_labels() {
    let board = Board {
        settings: json!({"options":{"claude":[{"id":"claude-opus-5-5","label":"Claude Opus 5.5"}]}}),
        ..Default::default()
    };
    assert_eq!(
        board.model_label("claude", "claude-opus-5-5"),
        "Claude Opus 5.5"
    );
    assert_eq!(board.model_label("codex", "gpt-6.3-astra"), "GPT 6.3 Astra");
    assert_eq!(board.model_label("codex", ""), "Codex default");
}
