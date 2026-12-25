use super::*;
#[test]
fn search_matches_code_and_tool_output_and_wraps() {
    let mut t = Thread::default();
    t.turns.push(Turn::request("Find CODE".into(), &[], &[]));
    let mut reply = Turn::request("done".into(), &[], &[]);
    reply.user = false;
    reply.details.insert(0, "exit code 1".into());
    t.turns.push(reply);
    t.tools.query = "code".into();
    t.find_turn(0);
    assert_eq!(t.tools.hits, [0, 1]);
    t.find_turn(-1);
    assert_eq!(t.tools.cursor, 1);
    t.find_turn(1);
    assert_eq!(t.tools.cursor, 0);
    t.pins.push(1);
    let restored: Thread = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
    assert_eq!(restored.pins, [1]);
    assert!(restored.tools.query.is_empty());
}

#[derive(Default)]
pub(crate) struct Tools {
    pub(super) recall: Option<prompt_history::Recall>,
    pub query: String,
    pub input: String,
    pub editing: String,
    pub values: BTreeMap<String, String>,
    pub errors: Vec<usize>,
    #[cfg(windows)]
    pub preview_key: Option<String>,
    find: bool,
    hits: Vec<usize>,
    cursor: usize,
    activity: bool,
    pins: bool,
    pub history: bool,
    pub confirm: Option<usize>,
    pub report: String,
    pub saving: bool,
}

impl Thread {
    pub(super) fn marker(&self, i: usize) -> (&'static str, u32) {
        let m = &self.turns[i];
        if self.pins.contains(&i) {
            ("Pinned", GOLD)
        } else if m.user {
            ("Prompt", FG)
        } else if self.tools.errors.contains(&i)
            || m.interrupted
            || m.steps
                .iter()
                .any(|(_, s)| s.to_lowercase().contains("fail"))
            || m.text.contains("\"state\":\"failed\"")
        {
            ("Error", RED)
        } else if m.text.contains("diffy") && m.document().requests_input() {
            ("Decision", GREEN)
        } else {
            ("Answer", DIM)
        }
    }
    pub(super) fn refresh_search(&mut self) {
        if self.tools.find {
            self.find_turn(0)
        }
    }
    fn jump(&self, i: usize) {
        self.studio.scroll.set(None);
        self.studio.track.borrow_mut().go(timeline::Goal::Turn(i))
    }
    pub(crate) fn find_turn(&mut self, delta: isize) {
        let s = &mut self.tools;
        if delta == 0 {
            let q = s.query.trim().to_lowercase();
            s.hits = self
                .turns
                .iter()
                .enumerate()
                .filter(|(_, m)| {
                    !q.is_empty()
                        && (m.text.to_lowercase().contains(&q)
                            || m.steps.iter().any(|(_, v)| v.to_lowercase().contains(&q))
                            || m.details.values().any(|v| v.to_lowercase().contains(&q)))
                })
                .map(|(i, _)| i)
                .collect();
            s.cursor = 0;
        } else if !s.hits.is_empty() {
            s.cursor = (s.cursor as isize + delta).rem_euclid(s.hits.len() as isize) as usize
        }
        if let Some(&i) = s.hits.get(s.cursor) {
            self.jump(i)
        }
    }
}
impl Board {
    pub(crate) fn chat_find_key(
        &mut self,
        k: &gpui::Keystroke,
        field: Option<Field>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.panel.is_empty() || self.tabs.chat_id().is_none() {
            return false;
        }
        if k.key == "f" && (k.modifiers.control || k.modifiers.platform) && !k.modifiers.alt {
            self.chat_mut().tools.find = true;
            self.chat_mut().find_turn(0);
            self.autofocus = Some(Field::FindTurn)
        } else if field == Some(Field::FindTurn) {
            match k.key.as_str() {
                "escape" => {
                    self.chat_mut().tools.find = false;
                    self.autofocus = Some(Field::Prompt)
                }
                "enter" | "down" | "up" => {
                    self.chat_mut()
                        .find_turn(if k.modifiers.shift || k.key == "up" {
                            -1
                        } else {
                            1
                        })
                }
                _ => return false,
            }
        } else {
            return false;
        }
        cx.stop_propagation();
        cx.notify();
        true
    }
    pub(super) fn pin_button(
        &self,
        t: &Thread,
        i: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let pinned = t.pins.contains(&i);
        ghost()
            .id(("pin-turn", i))
            .child(label(
                if pinned { "Unpin" } else { "Pin" },
                if pinned { GOLD } else { MUTED },
                12.,
            ))
            .on_click(cx.listener(move |b, _, _, cx| {
                let t = b.chat_mut();
                if pinned {
                    t.pins.retain(|p| *p != i)
                } else {
                    t.pins.push(i)
                }
                b.save_chat();
                cx.notify()
            }))
    }
    pub(super) fn chat_tools(&self, t: &Thread, cx: &mut Context<Self>) -> Div {
        let s = &t.tools;
        let mut out = col().gap(px(4.));
        if t.busy {
            let p = &t.partial;
            let done = p.plan.iter().filter(|(_, v)| v == "completed").count();
            let status = if p.permission.is_some() {
                "Awaiting permission"
            } else if t.paused() {
                "Paused"
            } else if let Some((name, _)) = p.plan.iter().find(|(_, v)| v == "inProgress") {
                name
            } else {
                p.steps.last().map(|(_, v)| v.as_str()).unwrap_or("Working")
            };
            let secs = t.started.map_or(0, |v| v.elapsed().as_secs());
            let mut island = col()
                .rounded(px(12.))
                .bg(rgb(SURFACE))
                .px(px(10.))
                .py(px(4.));
            island = island.child(
                row()
                    .id("activity-toggle")
                    .cursor_pointer()
                    .gap(px(9.))
                    .child(icon(if s.activity { "down" } else { "right" }, MUTED))
                    .child(
                        label(status.to_owned(), self.accent.light, 13.)
                            .flex_1()
                            .truncate(),
                    )
                    .when(!p.plan.is_empty(), |e| {
                        e.child(label(format!("{done}/{} steps", p.plan.len()), FG, 12.))
                    })
                    .child(label(
                        format!(
                            "{} files · {}:{:02}",
                            t.live.file_count(),
                            secs / 60,
                            secs % 60
                        ),
                        MUTED,
                        12.,
                    ))
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.chat_mut().tools.activity ^= true;
                        cx.notify()
                    })),
            );
            if s.activity {
                let mut list = col()
                    .id("activity-list")
                    .max_h(px(156.))
                    .overflow_y_scroll();
                if !p.plan.is_empty() {
                    list = list.child(self.live_plan(&p.plan, cx))
                }
                for child in self
                    .chat
                    .store
                    .threads
                    .iter()
                    .filter(|c| c.busy && c.parent.as_ref().is_some_and(|a| a.id == t.id))
                {
                    list = list.child(self.related_chat(child, "Running", cx))
                }
                for (_, v) in p.steps.iter().rev().take(5) {
                    list = list.child(label(v.clone(), MUTED, 12.).truncate())
                }
                if let Some((_, cmd)) = &p.terminal {
                    list = list.child(label(cmd.clone(), FG, 12.).truncate())
                }
                island = island.child(list)
            }
            out = out.child(island)
        }
        if t.turns.is_empty() && t.tree.is_none() {
            return out;
        }
        let mut bar = row().flex_wrap().gap(px(5.));
        if s.find {
            bar = bar
                .child(
                    div()
                        .min_w(px(110.))
                        .flex_1()
                        .child(self.input(Field::FindTurn)),
                )
                .child(label(
                    format!(
                        "{}/{}",
                        if s.hits.is_empty() { 0 } else { s.cursor + 1 },
                        s.hits.len()
                    ),
                    MUTED,
                    12.,
                ));
            for (i, (name, d)) in [("↑", -1), ("↓", 1), ("×", 0)].into_iter().enumerate() {
                bar = bar.child(
                    ghost()
                        .id(("find-chat", i))
                        .child(label(name, FG, 14.))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            if d == 0 {
                                b.chat_mut().tools.find = false;
                                b.autofocus = Some(Field::Prompt)
                            } else {
                                b.chat_mut().find_turn(d)
                            }
                            cx.notify()
                        })),
                )
            }
        } else {
            for (i, name) in [
                "Find".into(),
                format!("Pins · {}", t.pins.len()),
                format!("Checkpoints · {}", t.checkpoints.len()),
            ]
            .into_iter()
            .enumerate()
            {
                if i == 2 && t.tree.is_none() {
                    continue;
                }
                bar = bar.child(
                    ghost()
                        .id(("chat-nav", i))
                        .child(label(name, MUTED, 12.))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            match i {
                                0 => {
                                    b.chat_mut().tools.find = true;
                                    b.chat_mut().find_turn(0);
                                    b.autofocus = Some(Field::FindTurn)
                                }
                                1 => b.chat_mut().tools.pins ^= true,
                                _ => b.chat_mut().tools.history ^= true,
                            }
                            cx.notify()
                        })),
                )
            }
            let q = t.prompt.trim_start().to_lowercase();
            if q.chars().count() >= 2 && !t.busy {
                let options = if t.tree.is_some() {
                    [
                        "Review the latest changes",
                        "Run the relevant tests",
                        "Explain the diff",
                    ]
                } else {
                    [
                        "Explain the last answer",
                        "Summarize this conversation",
                        "List the next steps",
                    ]
                };
                for (i, a) in options
                    .into_iter()
                    .enumerate()
                    .filter(|(_, a)| a.to_lowercase().starts_with(&q) && a.len() > q.len())
                {
                    bar = bar.child(
                        ghost()
                            .id(("suggest", i))
                            .child(label(a, self.accent.light, 12.))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.chat_mut().prompt = a.into();
                                b.autofocus = Some(Field::Prompt);
                                cx.notify()
                            })),
                    )
                }
            }
        }
        out = out.child(bar);
        if s.pins || s.find {
            let mut list = col().id("turn-links").max_h(px(104.)).overflow_y_scroll();
            let rows = if s.find { &s.hits } else { &t.pins };
            if rows.is_empty() && !s.find {
                list = list.child(label("Hover over a message and choose Pin.", MUTED, 12.))
            }
            let first = if s.find {
                s.cursor.saturating_sub(1)
            } else {
                0
            };
            for &i in rows
                .iter()
                .skip(first)
                .take(if s.find { 3 } else { usize::MAX })
            {
                if let Some(m) = t.turns.get(i) {
                    let text = m
                        .text
                        .lines()
                        .chain(m.steps.iter().map(|(_, x)| x.as_str()))
                        .chain(m.details.values().map(String::as_str))
                        .find(|l| {
                            !s.find || l.to_lowercase().contains(&s.query.trim().to_lowercase())
                        })
                        .unwrap_or(&m.text);
                    list = list.child(
                        ghost()
                            .id(("turn-link", i))
                            .child(
                                label(
                                    format!(
                                        "#{}  {}",
                                        i + 1,
                                        text.chars().take(150).collect::<String>()
                                    ),
                                    if s.find && rows[s.cursor] == i {
                                        self.accent.light
                                    } else {
                                        FG
                                    },
                                    12.,
                                )
                                .truncate(),
                            )
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.conversation().jump(i);
                                cx.notify()
                            })),
                    )
                }
            }
            out = out.child(list)
        }
        if s.history {
            out = out.child(self.checkpoint_panel(t, cx))
        }
        out
    }
}
