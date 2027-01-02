use super::*;
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Pair {
    other: u64,
    preferred: Option<u64>,
    pub seconds: u64,
    pub tests: [u32; 2],
}

impl Board {
    pub(super) fn start_comparison(
        &mut self,
        provider: String,
        model: String,
        api: Arc<api::Backend>,
        cx: &mut Context<Self>,
    ) {
        let t = &self.chat.draft;
        let Some((p, m)) = t.compare_model.clone() else {
            return;
        };
        let error = if t.mode != Mode::Agent || t.project.is_none() {
            Some("Select a connected repository to compare.")
        } else if provider == p && model == m {
            Some("Choose two different models.")
        } else {
            self.validate_run(t, &p).err()
        };
        if let Some(msg) = error {
            self.chat.draft.notice = msg.into();
            cx.notify();
            return;
        }
        let a = self.chat.next_id();
        let b = a + 1;
        let second = Thread {
            id: b,
            title: format!("B · {}", title(&t.prompt)),
            comparison: Some(Pair {
                other: a,
                ..Default::default()
            }),
            provider: p,
            model: m,
            mode: Mode::Agent,
            project: t.project.clone(),
            base: t.base.clone(),
            links: t.links.clone(),
            files: t.files.clone(),
            prompt: t.prompt.clone(),
            ..Thread::default()
        };
        let mut first = std::mem::take(&mut self.chat.draft);
        first.id = a;
        first.title = format!("A · {}", title(&first.prompt));
        first.comparison = Some(Pair {
            other: b,
            ..Default::default()
        });
        first.provider = provider;
        first.model = model;
        first.compare_model = None;
        first.full_access = false;
        self.launch_children(vec![first, second], api, cx);
        self.open_chat(a, TabMode::Foreground, cx);
    }

    fn comparison_title(&self, index: usize, provider: &str, model: &str) -> Div {
        row()
            .gap(px(7.))
            .child(
                label(if index == 0 { "A" } else { "B" }, self.accent.light, 11.)
                    .font_weight(FontWeight::SEMIBOLD)
                    .px(px(6.))
                    .rounded(px(4.))
                    .bg(rgb(self.accent.dark)),
            )
            .child(settings::provider_mark(provider))
            .child(
                label(self.model_label(provider, model), FG, 13.)
                    .font_weight(FontWeight::SEMIBOLD)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            )
    }

    pub(super) fn compare_preview(
        &self,
        t: &Thread,
        p: &str,
        m: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut cards = row().gap(px(8.));
        for (i, (provider, model)) in [self.chat_model(t), (p, m)].into_iter().enumerate() {
            let tab = if provider == "grok" {
                "grok"
            } else if provider == "claude" {
                "claude"
            } else {
                "codex"
            };
            cards = cards.child(
                self.comparison_title(i, provider, model)
                    .id(("edit-model", i))
                    .min_w_0()
                    .flex_1()
                    .p(px(9.))
                    .rounded(px(CARD_RADIUS))
                    .border_1()
                    .border_color(rgb(CONTROL_LINE))
                    .bg(rgb(SURFACE))
                    .cursor_pointer()
                    .hover(|s| s.border_color(rgb(self.accent.light)))
                    .child(icon("down", MUTED))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let t = b.chat_mut();
                        t.menu = "model";
                        t.model_tab = tab;
                        t.choosing_peer = i == 1;
                        b.load_chat_models(cx);
                        cx.notify()
                    })),
            );
        }
        let preview =
            col()
                .gap(px(4.))
                .child(
                    row()
                        .gap(px(8.))
                        .child(heading("Compare"))
                        .child(
                            label("Two isolated runs · uses both models", MUTED, 12.)
                                .truncate()
                                .flex_1(),
                        )
                        .child(dismiss().id("cancel-compare").on_click(cx.listener(
                            |b, _, _, cx| {
                                b.chat_mut().compare_model = None;
                                cx.notify()
                            },
                        ))),
                )
                .child(cards);
        if cx.reduce_motion() {
            preview
        } else {
            col().child(motion::reveal(preview))
        }
    }

    pub(super) fn comparison_card(&self, t: &Thread, cx: &mut Context<Self>) -> Option<Div> {
        let pair = t.comparison.as_ref()?;
        let other = self.chat.get(pair.other)?;
        let mut card = col()
            .gap(px(7.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(10.))
            .p(px(12.))
            .child(label("Compare worktrees", FG, 14.).font_weight(FontWeight::SEMIBOLD));
        if let (Some(a), Some(b)) = (&t.tree, &other.tree)
            && a.start != b.start
        {
            card = card.child(label(
                "Different starting commits · review before choosing",
                GOLD,
                12.,
            ));
        }
        let mut both = [t, other];
        both.sort_by_key(|s| s.id);
        let mut cards = if self.compact { col() } else { div().flex() }.gap(px(8.));
        for (i, s) in both.into_iter().enumerate() {
            let info = s.comparison.as_ref()?;
            let id = s.id;
            let peer = info.other;
            let (add, del) = s.live.summary();
            let files = s.live.file_count();
            let seconds = if s.busy {
                s.started
                    .map(|at| at.elapsed().as_secs())
                    .unwrap_or_default()
            } else {
                info.seconds
            };
            let [ok, fail] = info.tests;
            let status = if s.busy {
                "Running"
            } else if s.needs_attention || s.outcome == Some(false) {
                "Needs attention"
            } else if s.live.loaded {
                "Ready"
            } else {
                "Awaiting diff"
            };
            let selected = pair.preferred == Some(id);
            let mut stats = row()
                .gap(px(6.))
                .flex_wrap()
                .child(dot(if s.busy {
                    self.accent.light
                } else if s.needs_attention || s.outcome == Some(false) {
                    GOLD
                } else if s.live.loaded {
                    GREEN
                } else {
                    DIM
                }))
                .child(label(status, FG, 12.));
            if seconds > 0 {
                stats = stats.child(label(format!("· {seconds}s"), MUTED, 12.));
            }
            let mut model = col()
                .min_w_0()
                .gap(px(7.))
                .p(px(10.))
                .rounded(px(CARD_RADIUS))
                .when(!self.compact, |el| el.flex_1())
                .bg(rgb(BG))
                .border_1()
                .border_color(rgb(if selected { self.accent.base } else { LINE }))
                .child(self.comparison_title(i, &s.provider, &s.model))
                .child(stats);
            if s.live.loaded || files > 0 {
                model = model.child(
                    row()
                        .gap(px(8.))
                        .child(label(
                            format!("{files} {}", if files == 1 { "file" } else { "files" }),
                            MUTED,
                            12.,
                        ))
                        .child(label(format!("+{add}"), GREEN, 12.))
                        .child(label(format!("−{del}"), RED, 12.)),
                );
            }
            if ok + fail > 0 {
                model = model.child(
                    label(
                        format!("{ok}/{} test commands passed", ok + fail),
                        if fail == 0 { MUTED } else { GOLD },
                        12.,
                    )
                    .whitespace_normal(),
                );
            }
            let mut actions = row().gap(px(6.)).flex_wrap().child(
                ghost()
                    .id(("compare-chat", i))
                    .child("Open")
                    .on_tab_click(cx, move |b, mode, cx| b.open_chat(id, mode, cx)),
            );
            if s.tree.is_some() && !t.busy && !other.busy {
                actions = actions.child(
                    button(if selected { "✓ Selected" } else { "Use this" })
                        .id(("use-worktree", i))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            for key in [id, peer] {
                                if let Some(pair) =
                                    b.chat.get_mut(key).and_then(|s| s.comparison.as_mut())
                                {
                                    pair.preferred = Some(id);
                                }
                            }
                            b.save_chat();
                            b.open_chat(id, TabMode::Foreground, cx);
                            b.open_changes(None, cx);
                        })),
                );
            }
            cards = cards.child(model.child(div().flex_1()).child(actions));
        }
        card = card.child(cards);
        Some(
            card.child(
                label(
                    "Use this opens the selected changes for review. Both branches stay intact.",
                    DIM,
                    12.,
                )
                .whitespace_normal(),
            ),
        )
    }
}
