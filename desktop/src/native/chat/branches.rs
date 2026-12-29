//! User-created branches own their transcript. They do not own a parent's
//! worktree, session, delegations, approvals, pending input or unsent files.
use super::*;

pub(super) fn temporary_prompt(text: &str) -> bool {
    matches!(text.split_whitespace().next(), Some("/temporary" | "/side"))
}

impl State {
    pub(super) fn fork_snapshot(&self, id: u64, end: usize) -> Thread {
        let source = self.get(id).expect("fork source must still exist");
        self.snapshot_at(source, end, None)
    }

    fn snapshot_at(&self, source: &Thread, end: usize, edit: Option<&Turn>) -> Thread {
        let id = source.id;
        let mut turns = self.context_turns(id);
        let offset = turns.len() - source.turns.len();
        let end = end.min(source.turns.len());
        turns.truncate(offset + end);
        for turn in &mut turns {
            // A preview points at the original worktree.
            turn.preview = None;
        }
        // Live prompts are stored before a single combined response. Only copy
        // the part already visible at this point, never the rest of the answer.
        let next = source.turns[end..].iter().find(|t| t.sent_at.is_none());
        let partial = if source.busy && next.is_none() {
            source.partial_answer()
        } else {
            None
        };
        let cut = edit
            .and_then(|t| t.sent_at)
            .or_else(|| turns.last().and_then(|t| t.sent_at));
        if end == source.turns.len()
            && let Some(answer) = partial.as_ref()
        {
            turns.push(answer.clone());
        } else if let Some((bytes, steps)) = cut
            && let Some(response) = next.or(partial.as_ref()).filter(|t| !t.user)
        {
            turns.push(visible_answer(response, bytes, steps));
        } else {
            for turn in turns.iter_mut().rev().take_while(|t| t.user) {
                turn.sent_at = None;
            }
        }
        Thread {
            fork_snapshot: true,
            temporary: source.temporary,
            parent: Some(delegation::Parent {
                id,
                turn: end.saturating_sub(1),
            }),
            title: title(&format!("Branch · {}", source.title)),
            reply_to: edit
                .and_then(|t| t.reply_to)
                .filter(|n| *n < end)
                .map(|n| n + offset),
            turns,
            memory: source.memory.fork(),
            project: source.project.clone(),
            // A researcher may only be borrowing its parent’s worktree.
            folder: if source.researcher {
                None
            } else {
                source.folder.clone()
            },
            project_from_folder: source.project_from_folder,
            base: source.base.clone(),
            target_pr: source.target_pr.clone(),
            links: source.links.clone(),
            model: source.model.clone(),
            auto_model: source.auto_model,
            provider: source.provider.clone(),
            mode: source.mode,
            ..Default::default()
        }
    }

    fn side_chat(&self, source: &Thread) -> Thread {
        let mut side = self.fork_snapshot(source.id, source.turns.len());
        side.temporary = true;
        side.side_start = Some(side.turns.len());
        side.title = title(&format!("Side · {}", source.title));
        side.mode = Mode::Ask;
        side.folder = source.folder.clone();
        if let Some(tree) = &source.tree {
            // Read the latest worktree contents without sharing ownership.
            // Temporary chats cannot switch to write mode.
            side.folder = Some(tree.path.clone());
            side.project = None;
            side.project_from_folder = false;
            side.target_pr.clear();
        }
        side
    }

    pub(super) fn replay(&self, source: &Thread, end: usize) -> Option<Thread> {
        let i = source.turns.get(..end)?.iter().rposition(|t| t.user)?;
        let turn = &source.turns[i];
        let mut fork = self.snapshot_at(source, i, Some(turn));
        fork.parent.as_mut().unwrap().turn = i;
        fork.prompt = turn.text.clone();
        fork.files = source.reusable_for_turn(i);
        let available = Turn::request(String::new(), &fork.files, &fork.links);
        if fork.files.len() + fork.links.len() > 8 {
            fork.files.clear();
            fork.notice = "More than eight sources. Review your attachments before sending.".into();
        } else if turn.attachment_names != available.attachment_names {
            fork.notice =
                "Original attachments changed or unavailable. Review before sending.".into();
        } else if delegation::research_request(&fork.prompt).is_some_and(|(mixed, _)| mixed) {
            fork.notice =
                "Mixed research shares this context with both providers. Review before sending."
                    .into();
        }
        Some(fork)
    }
}

fn return_note(source: &Thread, note: &str) -> Result<(u64, String)> {
    let (Some(start), Some(parent)) = (source.side_start, &source.parent) else {
        return Err("Use /return in a side chat.");
    };
    let text = if note.is_empty() {
        source
            .turns
            .get(start..)
            .unwrap_or_default()
            .iter()
            .rev()
            .find(|turn| !turn.user && !turn.interrupted && !turn.text.trim().is_empty())
            .ok_or("Wait for a side answer or use /return <note>.")?
            .text
            .trim()
    } else {
        note
    };
    let mut quoted = String::from("From the side chat:");
    for line in text.lines() {
        quoted.push_str("\n> ");
        quoted.push_str(line);
    }
    Ok((parent.id, quoted))
}

fn visible_answer(response: &Turn, bytes: usize, steps: usize) -> Turn {
    let mut prefix = response.clone();
    prefix.interrupted = true;
    prefix.preview = None;
    prefix.run = None;
    prefix.components = Default::default();
    prefix.text.truncate(
        prefix
            .text
            .floor_char_boundary(bytes.min(prefix.text.len())),
    );
    prefix.steps.truncate(steps);
    prefix.details = response
        .output()
        .range(..steps)
        .map(|(&i, s)| (i, s.clone()))
        .collect();
    prefix
}

impl Board {
    fn return_to_chat(&mut self, note: &str, cx: &mut Context<Self>) -> Result<()> {
        let (id, quoted) = return_note(self.conversation(), note)?;
        let parent = self
            .chat
            .get_mut(id)
            .ok_or("The original chat is no longer available.")?;
        if parent.prompt.chars().count() + quoted.chars().count() + 2 > 16_000 {
            return Err("The combined draft is too long. Use /return with a shorter note.");
        }
        if !parent.prompt.is_empty() {
            parent.prompt.push_str("\n\n");
        }
        parent.prompt.push_str(&quoted);
        self.chat_mut().prompt.clear();
        self.open_chat(id, TabMode::Foreground, cx);
        self.save_chat();
        Ok(())
    }

    fn open_branch(&mut self, mut branch: Thread, send: bool, cx: &mut Context<Self>) {
        let (provider, model) = if self.uses_auto(&branch) {
            self.route_model(branch.mode, &branch.prompt, !branch.files.is_empty())
        } else {
            self.chat_model(&branch)
        };
        let (provider, model) = (provider.to_owned(), model.to_owned());
        let request = if send && !branch.prompt.is_empty() && branch.notice.is_empty() {
            match (self.api.clone(), self.validate_run(&branch, &provider)) {
                (_, Err(err)) => {
                    branch.notice = err.into();
                    None
                }
                (None, _) => {
                    branch.notice =
                        "Chat backend unavailable. Your draft is ready to retry.".into();
                    None
                }
                (Some(api), Ok(())) => {
                    branch.provider.clone_from(&provider);
                    branch.model.clone_from(&model);
                    Some((
                        api,
                        QueuedPrompt {
                            reply_to: branch.reply_to.take(),
                            effort: self.chat_effort(&provider, &model).to_owned(),
                            provider,
                            model,
                            prompt: std::mem::take(&mut branch.prompt),
                        },
                    ))
                }
            }
        } else {
            None
        };
        self.start_thread(branch);
        if let Some((api, request)) = request {
            self.start_run(self.conversation().id, api, request, cx);
        }
        self.save_chat();
        self.scroll_chat_end();
        self.autofocus = Some(Field::Prompt);
        cx.notify();
    }

    pub(super) fn branch_command(&mut self, cx: &mut Context<Self>) -> bool {
        let source = self.conversation();
        let mut parts = source.prompt.trim().splitn(2, char::is_whitespace);
        let command = parts.next().unwrap_or_default();
        let arg = parts.next().unwrap_or_default().trim();
        if command == "/return" {
            let note = arg.to_owned();
            if let Err(message) = self.return_to_chat(&note, cx) {
                self.chat_mut().notice = message.into();
            }
            cx.notify();
            return true;
        }
        if !matches!(
            command,
            "/temporary" | "/side" | "/fork" | "/retry" | "/edit"
        ) {
            return false;
        }
        let edit = matches!(command, "/edit" | "/retry");
        let error = if arg.chars().count() > 16_000 {
            Some("Message exceeds the 16,000 character limit.")
        } else if edit && !arg.is_empty() {
            Some("Use /edit or /retry without arguments.")
        } else if command != "/temporary" && source.id == 0 {
            Some("Open an existing conversation before branching.")
        } else if edit && (source.busy || source.tools.saving) {
            Some("Wait until this run finishes, or ask a separate question with /side.")
        } else {
            None
        };
        if let Some(message) = error {
            self.chat_mut().notice = message.into();
            cx.notify();
            return true;
        }
        let mut branch = match command {
            "/temporary" => {
                let (provider, model) = self.chat_model(source);
                Thread {
                    temporary: true,
                    title: "Temporary chat".into(),
                    auto_model: self.uses_auto(source),
                    mode: Mode::Ask,
                    provider: provider.to_owned(),
                    model: model.to_owned(),
                    ..Default::default()
                }
            }
            "/side" => self.chat.side_chat(source),
            "/fork" => self.chat.fork_snapshot(source.id, source.turns.len()),
            _ => {
                let Some(branch) = self.chat.replay(source, source.turns.len()) else {
                    self.chat_mut().notice = "No user message to retry.".into();
                    cx.notify();
                    return true;
                };
                branch
            }
        };
        if !edit {
            branch.prompt = arg.to_owned();
        }
        let send = command != "/edit";
        self.chat_mut().prompt.clear();
        self.open_branch(branch, send, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(s: &str) -> Turn {
        Turn::request(s.into(), &[], &[])
    }

    fn answer(s: &str) -> Turn {
        serde_json::from_value(json!({"user": false, "text": s})).unwrap()
    }

    #[test]
    fn nested_forks_keep_exact_prefix_and_survive_deleting_the_parent() {
        let mut state = State::default();
        state.store.threads.push(Thread {
            id: 1,
            turns: vec![user("first"), answer("answer"), user("too late")],
            full_access: true,
            mode: Mode::Plan,
            base: "release".into(),
            provider: "claude".into(),
            delegated: true,
            native_sessions: true,
            ..Default::default()
        });
        let mut branch = state.fork_snapshot(1, 2);
        branch.id = 2;
        branch.turns.push(user("second"));
        state.store.threads.push(branch);
        let mut fork = state.fork_snapshot(2, 3);
        fork.id = 3;
        assert_eq!(fork.mode, Mode::Plan);
        assert_eq!(fork.base, "release");
        assert_eq!(fork.provider, "claude");
        assert!(!fork.full_access && !fork.delegated && !fork.native_sessions);
        state.store.threads.push(fork);
        assert_eq!(state.context_turns(3).len(), 3);
        state.store.threads.retain(|t| t.id == 3);
        state.store = serde_json::from_slice(&serde_json::to_vec(&state.store).unwrap()).unwrap();
        let turns = state.context_turns(3);
        assert_eq!(
            turns.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["first", "answer", "second"]
        );
    }

    #[test]
    fn legacy_parent_chain_can_be_forked_without_replaying_future_turns() {
        let mut state = State::default();
        for id in 1..=3 {
            state.store.threads.push(Thread {
                id,
                parent: (id > 1).then_some(delegation::Parent {
                    id: id - 1,
                    turn: 1,
                }),
                turns: vec![user(&id.to_string()), answer("future")],
                ..Default::default()
            });
        }
        let fork = state.fork_snapshot(3, 1);
        assert_eq!(
            fork.turns
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>(),
            ["1", "2", "3"]
        );
        state.get_mut(1).unwrap().parent = Some(delegation::Parent { id: 3, turn: 1 });
        assert_eq!(state.context_turns(3).len(), 4);
    }

    #[test]
    fn retry_restores_the_requested_prompt_without_its_answer() {
        let mut state = State::default();
        let mut prompt = user("inspect diagram");
        prompt.attachment_names = vec!["diagram.png".into()];
        state.store.threads.push(Thread {
            id: 1,
            turns: vec![user("first"), answer("answer"), prompt, answer("old")],
            ..Default::default()
        });
        let source = state.get(1).unwrap();
        let fork = state.replay(source, 3).unwrap();
        assert_eq!(fork.turns.len(), 2);
        assert_eq!(fork.prompt, "inspect diagram");
        assert!(!fork.notice.is_empty());
        assert_eq!(source.turns.len(), 4);
    }

    #[test]
    fn edits_inside_live_streams_preserve_only_prior_output() {
        let mut state = State::default();
        let mut a = user("one");
        a.sent_at = Some((2, 0));
        let mut b = user("two");
        b.sent_at = Some((4, 0));
        let mut reply = answer("abé later");
        reply.details.insert(0, "future".into());
        state.store.threads.push(Thread {
            id: 1,
            turns: vec![user("question"), a, b, reply],
            ..Default::default()
        });
        let branch = state.fork_snapshot(1, 2);
        assert_eq!(branch.turns[2].text, "ab");
        let edit = state.replay(state.get(1).unwrap(), 3).unwrap();
        assert_eq!(edit.turns.len(), 3);
        assert_eq!(edit.turns[2].text, "abé");
        assert!(edit.turns[2].details.is_empty());
        assert_eq!(edit.prompt, "two");
    }

    #[test]
    fn side_question_keeps_the_running_chat_separate_and_read_only() {
        let mut state = State::default();
        let mut source = Thread {
            id: 1,
            mode: Mode::Agent,
            turns: vec![user("start")],
            busy: true,
            full_access: true,
            ..Default::default()
        };
        source.partial.text = "in progress".into();
        state.store.threads.push(source);
        let mut side = state.side_chat(state.get(1).unwrap());
        assert!(return_note(&side, "").is_err());
        side.turns.push(answer("One\nTwo"));
        assert_eq!(
            return_note(&side, "").unwrap(),
            (1, "From the side chat:\n> One\n> Two".into())
        );
        assert_eq!(
            return_note(&side, "keep").unwrap().1,
            "From the side chat:\n> keep"
        );
        assert!(side.temporary && !side.full_access && !side.busy);
        assert_eq!(side.turns[1].text, "in progress");
        assert_eq!(side.mode, Mode::Ask);
        assert!(state.get(1).unwrap().busy);
        side.mode = Mode::Agent;
        assert!(side.validate_workspace(&[]).is_err());
    }
}
