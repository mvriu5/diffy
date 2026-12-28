use super::*;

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
        let compare = t.id == 0 && t.project.is_some() && t.can_edit();
        let peer = compare && t.choosing_peer;
        let Some(active) = [t.model_tab, current, "codex", "claude"]
            .into_iter()
            .find(|id| !id.is_empty() && self.connected(id))
        else {
            return col().p(px(8.)).child(label(
                "Connect a provider in Settings → AI.",
                MUTED,
                13.,
            ));
        };
        let mut tabs = row().gap(px(6.)).flex_none();
        for (provider, caption) in [("codex", "ChatGPT"), ("claude", "Claude")] {
            if !self.connected(provider) {
                continue;
            }
            let on = provider == active;
            tabs = tabs.child(
                col()
                    .id(provider)
                    .flex_1()
                    .gap(px(3.))
                    .p(px(9.))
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
        let provider = if active == "claude" {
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
        let index = usize::from(provider == "claude") + 2 * usize::from(peer);
        let mut list = col()
            .id(("model-choices", index))
            .track_scroll(&self.chat.picker.borrow().scroll)
            .max_h(px(160.))
            .overflow_y_scroll();
        for (i, id) in ids.into_iter().enumerate() {
            let primary = current == provider && id == selected;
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
                !peer && active == current && !self.effort_levels(current, selected).is_empty(),
                |el| el.child(self.effort_menu(cx)),
            )
    }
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
