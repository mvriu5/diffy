use super::*;

/// Browsing is transient. Only the original user turns are persisted.
pub(super) struct Recall {
    draft: String,
    entries: Vec<String>,
    index: usize,
}

impl Recall {
    fn new(current: &Thread, threads: &[Thread]) -> Option<Self> {
        // A blank chat may reuse prompts from the same local workspace.
        // Once a conversation has started, stay in that conversation.
        let others = threads.iter().filter(|t| {
            current.id == 0 && t.folder == current.folder && t.project == current.project
        });
        let mut seen = HashSet::new();
        let entries: Vec<_> = std::iter::once(current)
            .chain(others)
            .flat_map(|t| t.turns.iter().rev())
            .filter(|turn| turn.user && !turn.text.trim().is_empty())
            .map(|turn| turn.text.as_str())
            .filter(|text| *text != current.prompt && seen.insert(*text))
            .take(50)
            .map(str::to_owned)
            .collect();
        (!entries.is_empty()).then(|| Self {
            draft: current.prompt.clone(),
            entries,
            index: 0,
        })
    }
}

impl Thread {
    fn recall(&self) -> Option<&Recall> {
        self.tools
            .recall
            .as_ref()
            .filter(|r| r.entries[r.index] == self.prompt)
    }

    fn step_prompt(&mut self, down: bool) {
        let Some(history) = self.tools.recall.as_mut() else {
            return;
        };
        if down && history.index == 0 {
            self.prompt = std::mem::take(&mut history.draft);
            self.tools.recall = None;
        } else {
            history.index = if down {
                history.index - 1
            } else {
                (history.index + 1).min(history.entries.len() - 1)
            };
            self.prompt.clone_from(&history.entries[history.index]);
        }
    }
}

impl Board {
    fn browse_prompts(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let t = self.conversation();
        if t.recall().is_some() {
            self.chat_mut().step_prompt(down);
        } else {
            if down {
                return false;
            }
            let Some(history) = Recall::new(t, &self.chat.store.threads) else {
                return false;
            };
            let t = self.chat_mut();
            t.prompt.clone_from(&history.entries[0]);
            t.tools.recall = Some(history);
        }
        self.autofocus = Some(Field::Prompt);
        cx.notify();
        true
    }

    pub(super) fn recall_key(&mut self, down: bool, cx: &mut Context<Self>) {
        let field = self.input(Field::Prompt);
        let input = field.read(cx);
        let t = self.conversation();
        if t.menu.is_empty()
            && t.prompt == input.text()
            && input.at_prompt_edge(down)
            && self.browse_prompts(down, cx)
        {
            cx.stop_propagation();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn history_controls(&self, t: &Thread, cx: &mut Context<Self>) -> Option<Div> {
        if t.busy && t.followups.is_none() {
            return None;
        }
        let mut controls = row().gap(px(2.)).child(
            ghost()
                .size(px(28.))
                .px_0()
                .id("prompt-history")
                .child(icon("clock", MUTED))
                .side_tip("prompt-history", self, cx, || {
                    tooltip_label("Earlier prompts · ↑ / ↓", FG)
                })
                .on_click(cx.listener(|b, _, _, cx| {
                    if !b.browse_prompts(false, cx) {
                        b.pulse.confirm("No earlier prompts");
                        cx.notify();
                    }
                })),
        );
        if let Some(r) = t.recall() {
            controls = controls.child(
                ghost()
                    .id("restore-draft")
                    .px(px(6.))
                    .h(px(26.))
                    .child(label(
                        format!("{} / {} · Restore draft", r.index + 1, r.entries.len()),
                        MUTED,
                        12.,
                    ))
                    .on_click(cx.listener(|b, _, _, cx| {
                        let t = b.chat_mut();
                        if let Some(history) = t.tools.recall.take() {
                            t.prompt = history.draft;
                            b.autofocus = Some(Field::Prompt);
                            cx.notify();
                        }
                    })),
            );
        }
        Some(controls)
    }
}

#[test]
fn history_restores_drafts_and_skips_duplicates_and_answers() {
    let mut t = Thread {
        id: 1,
        prompt: "draft".into(),
        ..Default::default()
    };
    for text in ["one", "two", "two", "  ", "answer"] {
        let mut turn = Turn::request(text.into(), &[], &[]);
        turn.user = text != "answer";
        t.turns.push(turn);
    }
    let history = Recall::new(&t, &[]).unwrap();
    assert_eq!(history.entries, ["two", "one"]);
    t.prompt = history.entries[0].clone();
    t.tools.recall = Some(history);
    t.step_prompt(false);
    assert_eq!(t.prompt, "one");
    t.step_prompt(true);
    assert_eq!(t.prompt, "two");
    t.step_prompt(true);
    assert_eq!(t.prompt, "draft");
    assert!(t.recall().is_none());
}

#[test]
fn prompt_history_respects_folder_and_thread_boundaries() {
    let mut t = Thread {
        folder: Some("work".into()),
        ..Default::default()
    };
    let mut other = Thread {
        id: 2,
        ..Default::default()
    };
    other.turns.push(Turn::request("other".into(), &[], &[]));
    let threads = std::slice::from_ref(&other);
    assert!(Recall::new(&t, threads).is_none());
    t.folder = None;
    assert_eq!(Recall::new(&t, threads).unwrap().entries, ["other"]);
    t.id = 1;
    assert!(Recall::new(&t, threads).is_none());
}
