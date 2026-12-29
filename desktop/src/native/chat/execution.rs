use super::*;

impl Thread {
    fn finish_question(&mut self, requests_input: bool) {
        self.pending_input = requests_input;
        if let Some(choice) = self.pending_choice.take() {
            self.pending_input = false;
            self.queued.push_front(choice);
        }
    }
}

impl Board {
    pub(super) fn start_next_run(
        &mut self,
        id: u64,
        api: Arc<api::Backend>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(t) = self.chat.get(id) else {
            return false;
        };
        let Some(next) = t.ready_followup() else {
            return false;
        };
        let mode = t.message_mode(&next.prompt);
        let provider = next.provider.clone();
        self.chat.get_mut(id).unwrap().mode = mode;
        let validation = self.validate_run(self.chat.get(id).unwrap(), &provider);
        let t = self.chat.get_mut(id).unwrap();
        if let Err(message) = validation {
            t.restore_queue();
            t.notice = message.into();
            t.needs_attention = true;
            return false;
        }
        let next = t.queued.pop_front().unwrap();
        self.start_run(id, api, next, cx);
        true
    }

    pub(super) fn start_run(
        &mut self,
        id: u64,
        api: Arc<api::Backend>,
        request: QueuedPrompt,
        cx: &mut Context<Self>,
    ) {
        if delegation::research_request(&request.prompt).is_some() {
            self.begin_research(id, request, api, cx);
            return;
        }
        self.run_turn(id, api, request, None, None, cx);
    }

    pub(super) fn run_turn(
        &mut self,
        id: u64,
        api: Arc<api::Backend>,
        request: QueuedPrompt,
        synthesis: Option<(usize, String)>,
        edit: Option<schedule::Edit>,
        cx: &mut Context<Self>,
    ) {
        let summarizing = synthesis.is_some();
        let QueuedPrompt {
            reply_to,
            effort,
            provider,
            model,
            prompt,
        } = request;
        let lookup = self
            .chat
            .get(id)
            .filter(|_| edit.is_none() && !summarizing && !api.is_local())
            .and_then(|thread| {
                github::Lookup::detect(
                    &prompt,
                    thread.scope(),
                    &thread.links,
                    self.chat.project_names().chain(
                        self.data
                            .assigned
                            .iter()
                            .chain(&self.data.reviews)
                            .map(|v| repo(v)),
                    ),
                )
            });
        self.chat.completed.remove(&id);
        let Some(t) = self.chat.get_mut(id) else {
            return;
        };
        let delegation = if t.comparison.is_none() && !summarizing {
            delegation::Scope::new(t, &prompt)
        } else {
            None
        };
        let coordinate =
            summarizing || t.researcher || delegation.as_ref().is_some_and(|s| s.pulls.len() > 1);
        let full =
            edit.is_none() && !coordinate && t.has_full_access(self.preferences.agent_full_access);
        let write = t.mode == Mode::Agent && !coordinate;
        t.started = Some(std::time::Instant::now());
        t.touch();
        t.set_archived(false);
        t.finished = None;
        t.outcome = None;
        t.partial = Default::default();
        t.studio.begin();
        t.inspector.start();
        t.notice.clear();
        t.menu = "";
        t.needs_attention = false;
        t.busy = true;
        t.running_at_save = true;
        t.reading_done = false;
        t.pending_input = false;
        t.live.confirm = None;
        t.before_run = None;
        t.diff.clear();
        t.partial.status("Bereite Anfrage vor");

        let publish = write && !full && provider == "codex" && intent::mentions_publish(&prompt);
        if !summarizing {
            let mut turn = Turn::request(prompt, &t.files, &t.links);
            turn.reply_to = reply_to.filter(|i| *i < t.turns.len());
            t.turns.push(turn);
        }
        let links = if summarizing { vec![] } else { t.links.clone() };
        let files = if summarizing { vec![] } else { t.files.clone() };
        let workplan = t.workplan.clone();
        let mode = if coordinate { Mode::Ask } else { t.mode };
        let project = t.project.clone();
        let folder = t.folder.clone();
        let mut start_issue = project
            .as_ref()
            .filter(|_| write && t.pushed.is_empty() && t.pr.is_empty() && t.target_pr.is_empty())
            .and_then(|p| t.issue_number(&p.name).map(|n| (p.name.clone(), n)));
        let mut issue_branch = project
            .as_ref()
            .filter(|_| write && t.tree.is_none() && t.target_pr.is_empty())
            .and_then(|project| t.issue_branch(project));
        let base = t.base.trim().to_owned();
        let target_pr = t.target_pr.clone();
        let feedback = t.feedback && !summarizing;
        let agent_review = t.agent_review && !coordinate && !summarizing;
        let draft_review = agent_review
            && mode == Mode::Ask
            && t.review_draft.is_none()
            && links.contains(&target_pr);
        let selected = if summarizing {
            vec![]
        } else {
            t.selected_threads.clone()
        };
        if write {
            t.review_threads.clear();
        }
        let head_only = !t.resolve_conflicts;
        let mut tree = t.tree.clone();
        let generation = t.generation;
        // Consume the resume token before saving. A failed, cancelled or interrupted
        // run may already have appended provider events we have never displayed.
        let previous_session = t.native_session.take();
        let native_sessions = t.native_sessions && !t.temporary && !summarizing && !agent_review;
        let cancel = Arc::new(AtomicBool::new(false));
        t.cancel = Some(cancel.clone());
        let mut turns = self.chat.context_turns(id);
        let memory = self.chat.memory_context(id, &turns);
        let thread = self.chat.get(id).unwrap();
        let offset = turns.len() - thread.turns.len();
        if let Some(draft) = &thread.review_draft
            && let Some(turn) = turns[offset..].get_mut(draft.turn)
        {
            draft.append_context(&mut turn.text, &thread.review_summary);
        }
        let guide = if let Some((turn, reports)) = synthesis {
            // Reuse the original question, not the dispatch notification or a synthetic user turn.
            turns.truncate(offset.saturating_add(turn));
            if let Some(last) = turns.last_mut()
                && let Some((_, task)) = delegation::research_request(&last.text)
            {
                last.text = delegation::reader_options(task)
                    .map_or(task, |(_, q)| q)
                    .to_owned();
            }
            Some(reports)
        } else if thread.researcher {
            Some("You are a read-only researcher. Report findings, evidence and uncertainty for the coordinator. Do not edit or delegate further.\n".into())
        } else if thread.delegated {
            Some(format!(
                "This is an isolated child chat. Only implement your assigned task in this worktree. Parent messages provide context about other assignments. Do not delegate further. Your PR target: {target_pr}\n"
            ))
        } else {
            delegation.as_ref().map(|scope| scope.guide(coordinate))
        };
        if self.chat.save().is_err() {
            let t = self.chat.get_mut(id).unwrap();
            t.busy = false;
            t.running_at_save = false;
            t.restore_queue();
            t.cancel = None;
            t.needs_attention = true;
            t.notice =
                "Could not save this message. Check the configuration directory before retrying."
                    .into();
            cx.notify();
            return;
        }
        let mut capabilities = self.chat.get(id).unwrap().capabilities;
        // Allow requesting a decision for this turn. No command is pre-approved.
        if publish {
            capabilities.approvals = true;
        }
        if summarizing || self.chat.get(id).unwrap().researcher {
            capabilities = ai::chat_cli::Capabilities {
                web: capabilities.web,
                ..Default::default()
            };
        }
        let grants = self.chat.get(id).unwrap().grants.clone();
        let followups = ai::chat_cli::Followups::default();
        self.chat.get_mut(id).unwrap().followups = edit.is_none().then(|| LiveInput {
            effort: effort.clone(),
            provider: provider.clone(),
            model: model.clone(),
            inbox: followups.clone(),
        });
        let data = self.data.clone();
        let client = api.clone();
        let (tx, rx) = async_channel::unbounded();
        cx.background_spawn(async move {
            let mut snapshot = context::Feedback::new();
            let mut review = None;
            let run = || -> Result<ai::chat_cli::Progress> {
                if let Some(path) = &folder {
                    repositories::check_folder(path)?;
                }
                if let Some(edit) = &edit {
                    if let Some(project)=&project {
                        project.check()?;
                        if tree.is_none() {
                            let new=project.create(&client,id,generation,"",None,None)?;
                            tx.send_blocking(Event::Tree(new.clone())).map_err(|_|"Session closed.")?;
                            tree=Some(new);
                        }
                    }
                    if let Some(tree)=&tree {
                        tree.check()?;
                        if let Ok(before)=worktree::baseline(tree) { let _=tx.try_send(Event::Baseline(before)); }
                    }
                    let root=tree.as_ref().map(|w|&w.path).or(folder.as_ref()).ok_or("Missing scheduled workspace.")?;
                    return schedule::execute_edit(edit,root,&turns.last().ok_or("Missing scheduled task.")?.text,&provider,&model,&effort,&cancel);
                }
                let verified = ai::chat_cli::verify(&provider, &model)?;
                if draft_review {
                    review = Some(agent_review::Source::load(&client, &target_pr)?);
                }
                let github = lookup.map(|query| query.load(&client));
                let (mut input, mut resumed_input) = context::prepare(
                    &client,
                    &data,
                    context::Sources {
                        memory: &memory,
                        local_folder: folder.is_some(),
                        review: review.as_ref(),
                        github: github.as_ref(),
                        issue_branch: issue_branch.as_mut(),
                        links: &links,
                        files: &files,
                        feedback: feedback.then_some(target_pr.as_str()),
                        selected: &selected,
                        snapshot: &mut snapshot,
                    },
                    &turns,
                    mode,
                    &cancel,
                )?;
                let plan_context = workplan.context()?;
                input.insert_str(0, &plan_context);
                resumed_input.insert_str(0, &plan_context);
                if let Some(guide) = guide {
                    input.insert_str(0, &guide);
                    resumed_input.insert_str(0, &guide);
                }
                if cancel.load(Ordering::Relaxed) {
                    return Err("Stopped.");
                }
                if let Some(p) = &project {
                    p.check()?;
                }
                if (write || agent_review) && tree.is_none() && let Some(project) = &project {
                    let merge = if target_pr.is_empty() {
                        None
                    } else {
                        Some(projects::PullTarget::load(
                            &client, project, &target_pr, head_only,
                        )?)
                    };
                    let new = project.create(
                        &client,
                        id,
                        generation,
                        &base,
                        merge,
                        issue_branch.as_ref(),
                    )?;
                    tree = Some(new.clone());
                    tx.send_blocking(Event::Tree(new))
                        .map_err(|_| "Session closed.")?;
                }
                if agent_review && mode == Mode::Ask {
                    if let Some(target) = tree.as_ref().and_then(|w| w.merge.as_ref()) {
                        input.push_str(&format!(
                            "\nInspect the complete PR diff with git diff {}...{} and verify findings against those revisions.",
                            target.base, target.head
                        ));
                    } else {
                        input.push_str("\nNo local checkout is attached. The supplied patches may be incomplete. State exactly what you could review.");
                    }
                }
                if let Some(source) = &review {
                    source.instruct(&mut input, tree.as_ref())?;
                }
                let cwd = if let Some(w) = &tree {
                    w.check()?;
                    Some(w.path.clone())
                } else {
                    project.map(|p| p.path).or(folder)
                };
                if write && let Some(root) = cwd.as_deref() {
                    memory.add_stack(root, &mut input, &mut resumed_input);
                }
                if write
                    && let Some(w) = &tree
                    && let Ok(before) = worktree::baseline(w)
                {
                    let _ = tx.try_send(Event::Baseline(before));
                }
                let prefix = github.as_ref().map_or("", |g| g.cards.as_str());
                let with_cards = |mut progress: ai::chat_cli::Progress| {
                    if !prefix.is_empty() {
                        progress.prepend_cards(prefix);
                    }
                    progress
                };
                if !prefix.is_empty() {
                    let _ = tx.try_send(Event::Text(with_cards(Default::default())));
                }
                let mut status_job = None;
                let session = native_sessions.then(|| {
                    ai::chat_cli::sessions::Scope {
                        chat: id,
                        generation,
                        provider: provider.clone(),
                        model: model.clone(),
                        mode: format!("{mode:?}"),
                        cwd: cwd.clone(),
                        full,
                        git_tools: tree.is_some() && write && !full,
                        capabilities,
                    }.request(previous_session, resumed_input)
                });
                let answer = ai::chat_cli::chat(
                    ai::chat_cli::Invocation {
                        session,
                        capabilities,
                        effort,
                        grants: Some(grants),
                        git_tools: tree.filter(|_| write && !full).map(|w| {
                            let preview = w.clone();
                            let mut worktree = w.clone();
                            let events = tx.clone();
                            ai::chat_cli::GitTools {
                                fetch: Box::new(move |branch, cancel| w.fetch(branch, cancel)),
                                preview_merge: Box::new(move |base, head| {
                                    preview.merge_preview(base, head)
                                }),
                                merge: Box::new(move |branch, resolved| {
                                    let result = worktree.agent_merge(branch, resolved);
                                    events
                                        .try_send(Event::Tree(worktree.clone()))
                                        .map_err(|_| "Session closed.")?;
                                    result
                                }),
                            }
                        }),
                        #[cfg(windows)]
                        preview_job: None,
                        verified,
                        images: files
                            .iter()
                            .filter_map(|file| match &file.data {
                                attachments::Data::Picture(img) => Some(img.bytes.clone()),
                                _ => None,
                            })
                            .collect(),
                        model,
                        input,
                        cwd,
                        write,
                        full,
                    },
                    &cancel,
                    &followups,
                    |s| {
                        if let Some((repo, number)) = start_issue.take() {
                            let api = client.clone();
                            let events = tx.clone();
                            status_job = Some(std::thread::spawn(move || {
                                let ok = editors::workflow::started(&api, &repo, number).is_ok();
                                let _ = events.try_send(Event::ProjectStatus(ok));
                            }));
                        }
                        if s.permission.is_some() || !s
                            .last_message()
                            .trim_start()
                            .starts_with("{\"diffy_chats\"")
                            && !(draft_review && s.last_message().contains(agent_review::MARKER))
                        {
                            let _ = tx.try_send(Event::Text(with_cards(s)));
                        }
                    },
                )
                .map(with_cards);
                // Finish the status write before allowing a subsequent push to overtake it.
                if let Some(job) = status_job {
                    let _ = job.join();
                }
                answer
            };
            let mut result = run();
            if write
                && feedback
                && let Ok(progress) = &mut result
            {
                context::reported_fixes(progress, &mut snapshot);
            }
            let draft = review.and_then(|source| {
                let progress = result.as_mut().ok()?;
                Some(Box::new(source.finish(progress)))
            });
            let _ = tx.try_send(Event::Done(result, snapshot, draft));
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update(cx, |b, cx| {
                        if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                            return;
                        }
                        let Some(t) = b.chat.get_mut(id) else {
                            return;
                        };
                        let mut persist = true;
                        let mut text_only = false;
                        match event {
                            Event::ProjectStatus(ok) => {
                                persist = false;
                                if ok {
                                    b.refresh(cx);
                                } else {
                                    t.notice = "Could not set In Progress. Check the issue project, status options and permissions.".into();
                                }
                            }
                            Event::Tree(tree) => {
                                if t.tree.as_ref().is_some_and(Tree::merging) && !tree.merging() {
                                    t.pushed.clear();
                                    t.reset_commit_message();
                                    t.message = "Merge branch into worktree".into();
                                }
                                t.tree = Some(tree);
                            }
                            Event::Baseline(before) => {
                                t.before_run = Some(before);
                                persist = false;
                            }
                            Event::Text(s) => {
                                text_only = s.permission.is_none()
                                    && t.partial.permission.is_none()
                                    && !t.paused();
                                if t.new_permission(&s) {
                                    cx.emit(attention::InputNeeded(id));
                                }
                                if s.text != t.partial.text {
                                    t.studio.update(&t.partial.text,&s.text);
                                    t.inspector.update_components(&s.text, true);
                                }
                                t.partial = s;
                                persist = t.saved_partial.is_none_or(|at| at.elapsed().as_secs() >= 5);
                                if persist {
                                    t.paused_answer = t.partial_answer();
                                    t.saved_partial = Some(std::time::Instant::now());
                                }
                            }
                            Event::Done(mut result, snapshot, draft) => {
                                let mut children = Vec::new();
                                if let Some(scope) = &delegation
                                    && let Ok(progress) = &mut result
                                    && let Some(plan) = scope.parse(progress.last_message())
                                {
                                    if t.cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed)) {
                                        result = Err("Stopped.");
                                    } else {
                                        match plan.and_then(|tasks| b.chat.children(id, tasks)) {
                                            Ok(batch) => {
                                                progress.text = format!("{} separate chats created. Follow their progress below.", batch.len());
                                                progress.steps.clear();
                                                progress.details.clear();
                                                children = batch;
                                            }
                                            Err(message) => result = Err(message),
                                        }
                                    }
                                }
                                let t = b.chat.get_mut(id).unwrap();
                                let stopped = t.stopping();
                                if !stopped && !children.is_empty() && let Some(live) = &t.followups {
                                    let request = QueuedPrompt {
                                        reply_to: None,
                                        provider: live.provider.clone(),
                                        model: live.model.clone(),
                                        effort: live.effort.clone(),
                                        prompt: String::new(),
                                    };
                                    t.batch = Some(delegation::Batch::new(&children, t.turns.len(), request));
                                }
                                t.passed_tests=result.as_ref().is_ok_and(|p|p.tests[0]>0 && p.tests[1]==0);
                                t.expanded_activity.retain(|(turn,_)|*turn<t.turns.len());
                                if let Some(pair)=&mut t.comparison {
                                    pair.seconds=t.started.map(|s|s.elapsed().as_secs()).unwrap_or_default();
                                    pair.tests=result.as_ref().map(|p|p.tests).unwrap_or_default();
                                }
                                t.inspector
                                    .finish(result.as_ref().map_or(&t.partial.info, |p| &p.info));
                                t.workplan.remember_plan(result.as_ref().map_or(&t.partial.plan, |p| &p.plan));
                                let run = t.record_run(result.as_ref().unwrap_or(&t.partial));
                                t.end_session(result.is_ok());
                                t.touch();
                                match result {
                                    Ok(text) => {
                                        if summarizing && !stopped {
                                            t.batch = None;
                                        }
                                        if !stopped && t.native_sessions && children.is_empty() {
                                            t.native_session = text.session.clone();
                                        }
                                        if let Some(mut draft) = draft {
                                            draft.turn = t.turns.len();
                                            t.review_summary = std::mem::take(&mut draft.summary);
                                            t.review_draft = Some(*draft);
                                        }
                                        t.inspector.update_components(&text.text, false);
                                        let document =
                                            std::mem::take(&mut t.inspector.live_components);
                                        t.finish_question(document.requests_input());
                                        let needs_input = t.pending_input;
                                        if write && t.feedback {
                                            t.review_threads = snapshot;
                                        }
                                        if !summarizing {
                                            t.remember_last_attachments();
                                        }
                                        if !text.failed.is_empty() {
                                            t.tools.errors.push(t.turns.len());
                                        }
                                        t.turns.push(Turn {
                                            stored: Default::default(),
            reply_to: None,
                                            run: Some(run),
                                            interrupted: false,
                                            sent_at: None,
                                            components: Arc::new(document).into(),
                                            preview: None,
                                            attachment_names: vec![],
                                            user: false,
                                            text: text.text,
                                            steps: text.steps,
                                            details: text.details,
                                        });
                                        t.refresh_search();
                                        if !stopped {
                                            t.unread = true;
                                            if !children.is_empty() {
                                                t.outcome = None;
                                                b.launch_children(children, api.clone(), cx);
                                                b.save_chat();
                                                cx.notify();
                                                return;
                                            }
                                            // A later conversation in a former child is independent.
                                            let delegated = b.chat.active_group(id).is_some();
                                            if b.start_next_run(id, api.clone(), cx) {
                                                return;
                                            }
                                            b.pulse.agent(id, needs_input);
                                            if needs_input {
                                                cx.emit(attention::InputNeeded(id));
                                            }
                                            if !delegated && !b.preferences.muted.contains("chat-done") {
                                                b.chat.completed.insert(id);
                                                if !needs_input {
                                                    b.notify_chat(id, toasts::Kind::Reply);
                                                }
                                            }
                                            if !delegated && b.preferences.chat_sound && !needs_input {
                                                notifications::sound();
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        t.inspector.live_components = Default::default();
                                        t.needs_attention = !stopped;
                                        if stopped { t.notice.clear() } else { t.notice = e.into() }
                                    }
                                }
                                b.after_child(id, cx);
                            }
                        }
                        if persist {
                            b.save_chat();
                            if b.chat.get(id).is_some_and(|t| !t.busy) {
                                if b.usage_loading.is_empty() {
                                    b.load_usage(cx);
                                }
                                b.refresh_background_tree(id, cx);
                            }
                        }
                        if text_only
                            && b.tabs.split().is_none()
                            && b.tabs.chat_id() == Some(id)
                            && b.panel.is_empty()
                            && let Some(parts) = &b.parts
                        {
                            parts.redraw_chat(cx);
                        } else {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify()
    }
}

#[test]
fn card_answer_precedes_ordinary_queued_work() {
    let mut t = Thread::default();
    t.queued.push_back(QueuedPrompt {
        prompt: "later".into(),
        ..Default::default()
    });
    t.finish_question(true);
    assert!(t.ready_followup().is_none());
    t.pending_choice = Some(QueuedPrompt {
        prompt: "Jetzt umsetzen".into(),
        ..Default::default()
    });
    t.finish_question(true);
    assert_eq!(t.ready_followup().unwrap().prompt, "Jetzt umsetzen");
    assert_eq!(t.queued[1].prompt, "later");
    assert!(t.pending_choice.is_none());
}
