use super::*;
#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop"]
fn background_window_reopens_and_exits_after_save() {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::time::Duration;
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    fn visible(window: &Window) -> bool {
        let handle = HasWindowHandle::window_handle(window).unwrap();
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            unreachable!()
        };
        unsafe { IsWindowVisible(raw.hwnd.get() as _) != 0 }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chat.json");
    let file = path.clone();
    let timeout = Arc::new(AtomicBool::new(false));
    let expired = timeout.clone();
    gpui_platform::application().run(move |cx| {
        let opened = cx.open_window(
            WindowOptions {
                focus: false,
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| {
                    let mut board = Board {
                        focus: Some(cx.focus_handle()),
                        ..Default::default()
                    };
                    board.watch_chat_input(window, cx);
                    board.chat = State::load(path);
                    board.chat.store.threads.push(Thread {
                        id: 17,
                        busy: true,
                        ..Default::default()
                    });
                    board
                })
            },
        );
        cx.spawn(async move |cx| {
            let handle = opened.await.unwrap();
            let executor = cx.background_executor().clone();
            handle
                .update(cx, |b, w, cx| b.run_in_background(w, cx))
                .unwrap();
            executor.timer(Duration::from_millis(500)).await;
            let hidden = handle
                .update(cx, |b, w, _| b.backgrounded && !visible(w))
                .unwrap();
            let signaled = hidden && background::reopen();
            executor.timer(Duration::from_millis(600)).await;
            handle
                .update(cx, |b, w, cx| {
                    assert!(signaled && !b.backgrounded && visible(w));
                    b.run_in_background(w, cx);
                })
                .unwrap();
            executor.timer(Duration::from_millis(500)).await;
            handle
                .update(cx, |b, w, cx| {
                    assert!(b.backgrounded && !visible(w));
                    let t = &mut b.chat.store.threads[0];
                    t.busy = false;
                    t.pending_input = true;
                    cx.emit(attention::InputNeeded(t.id));
                })
                .unwrap();
            executor.timer(Duration::from_millis(750)).await;
            handle
                .update(cx, |b, w, cx| {
                    if !b.backgrounded && visible(w) && b.tabs.chat_id() == Some(17) {
                        b.run_in_background(w, cx);
                    }
                })
                .unwrap();
            executor.timer(Duration::from_secs(3)).await;
            expired.store(true, Ordering::Relaxed);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(
        !timeout.load(Ordering::Relaxed) && State::load(file).get(17).is_some(),
        "window did not reopen and finish the session"
    );
}

#[test]
fn repo_folders_match_owner_and_name_and_include_all_checkouts() {
    let mut state = State::default();
    for (name, path) in [
        ("Org/App", "one"),
        ("other/app", "two"),
        ("org/app", "three"),
    ] {
        state.store.projects.push(Project {
            name: name.into(),
            path: path.into(),
        });
    }
    assert_eq!(
        state.repo_folders("org/app").collect::<Vec<_>>(),
        [Path::new("one"), Path::new("three")]
    );
    assert!(state.repo_folders("org/missing").next().is_none());
}

#[test]
fn log_chat_keeps_pr_context_and_fits_the_composer() {
    let state = State::default();
    let url = "https://github.com/org/app/pull/42";
    let thread = state.log_thread(url, "org/app #42", &"ü".repeat(20_000));
    assert_eq!(thread.links, [url]);
    assert!(thread.mode == Mode::Ask);
    assert!(thread.prompt.chars().count() <= 16_000);
    assert!(thread.prompt.ends_with("[truncated]"));
}

#[test]
fn agent_review_is_an_unsent_read_only_pr_draft() {
    let state = State::default();
    let url = "https://github.com/org/app/pull/42";
    let t = state.agent_review_thread(url).unwrap();
    assert!(t.agent_review && t.mode == Mode::Ask && !t.has_full_access(true));
    assert!(t.turns.is_empty() && !t.busy && t.prompt.contains(url));
    assert_eq!(t.target_pr, url);
    assert_eq!(t.links, [url]);
    assert!(!t.feedback && !t.resolve_conflicts && t.review_threads.is_empty());
    assert!(state.agent_review_thread("org/app/issues/42").is_none());
}

#[test]
fn pr_task_combines_conflicts_and_feedback_in_one_thread() {
    assert!(PrTask::available(false, false).is_empty());
    assert_eq!(PrTask::available(true, false), &[PrTask::Feedback]);
    assert_eq!(PrTask::available(false, true), &[PrTask::Conflicts]);
    let tasks = PrTask::available(true, true);
    assert_eq!(tasks, &[PrTask::Conflicts, PrTask::Both]);
    let task = tasks[1];
    let url = "https://github.com/org/app/pull/42";
    let thread = State::default().pr_thread(url, task).unwrap();
    assert_eq!(thread.mode, Mode::Agent);
    assert_eq!(thread.target_pr, url);
    assert!(thread.feedback && thread.resolve_conflicts);
    assert!(thread.prompt.contains("diffy_merge_finish"));
    assert!(thread.prompt.contains("outstanding review requests"));
}

#[test]
fn feedback_task_targets_existing_pull_without_merging() {
    let state = State::default();
    let url = "https://github.com/org/app/pull/42";
    let thread = state.pr_thread(url, PrTask::Feedback).unwrap();
    assert_eq!(thread.mode, Mode::Agent);
    assert!(thread.feedback && !thread.resolve_conflicts);
    assert_eq!(thread.target_pr, url);
    assert_eq!(thread.links, [url]);
    assert!(!state.pr_thread(url, PrTask::Conflicts).unwrap().feedback);
    assert!(
        state
            .pr_thread("org/app/issues/42", PrTask::Feedback)
            .is_none()
    );
}

#[test]
fn conflict_task_attaches_the_pull_and_preserves_the_draft() {
    let mut state = State::default();
    state.draft.prompt = "Unsent".into();
    let url = "https://github.com/org/app/pull/42";
    assert!(
        state
            .pr_thread("org/app/issues/42", PrTask::Conflicts)
            .is_none()
    );
    assert!(
        state
            .pr_thread(url, PrTask::Conflicts)
            .unwrap()
            .project
            .is_none()
    );
    state.store.projects.push(Project {
        name: "Org/App".into(),
        path: "checkout".into(),
    });
    let t = state.pr_thread(url, PrTask::Conflicts).unwrap();
    assert_eq!(t.mode, Mode::Agent);
    assert_eq!(t.links, [url]);
    assert_eq!(t.target_pr, url);
    assert!(t.prompt.contains("org/app#42"));
    assert_eq!(t.project.as_ref(), state.store.projects.first());
    assert_eq!(state.draft.prompt, "Unsent");
}

#[test]
fn build_uses_only_the_issue_and_a_unique_matching_checkout() {
    let mut state = State::default();
    state.draft.prompt = "Unsent question".into();
    state.draft.mode = Mode::Ask;
    state.draft.links.push("Dashboard".into());
    state.draft.full_access = true;
    let url = "https://github.com/org/app/issues/42";
    assert!(state.issue_thread("org/app/pull/42", "PR").is_none());
    assert!(state.issue_thread(url, "Fix").unwrap().project.is_none());
    let project = Project {
        name: "Org/App".into(),
        path: "checkout".into(),
    };
    state.store.projects.push(project.clone());
    let thread = state.issue_thread(url, "Fix login").unwrap();
    assert_eq!(thread.title, "#42 Fix login");
    assert_eq!(thread.mode, Mode::Agent);
    assert_eq!(thread.links, [url]);
    assert_eq!(thread.project, Some(project.clone()));
    assert!(thread.prompt.contains("org/app#42"));
    assert!(!thread.full_access);
    assert_eq!(state.draft.prompt, "Unsent question");
    state.store.projects.push(Project {
        path: "other".into(),
        ..project
    });
    assert!(state.issue_thread(url, "Fix").unwrap().project.is_none());
}

fn unfinished_chat() -> Thread {
    let mut t = Thread {
        id: 17,
        busy: true,
        turns: vec![Turn::request("Go".into(), &[], &[])],
        followups: Some(LiveInput {
            effort: String::new(),
            provider: "codex".into(),
            model: "a".into(),
            inbox: Default::default(),
        }),
        cancel: Some(Arc::new(AtomicBool::new(false))),
        ..Default::default()
    };
    t.partial.text = "Änderung 🦀\n\n\x60\x60\x60rust\nfn main() {".into();
    t.partial.status("Test");
    t.partial.details.insert(0, "local-only".into());
    t
}
#[test]
fn pause_preserves_live_answer_and_restores_once_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chat.json");
    let mut state = State::load(file.clone());
    let mut t = unfinished_chat();
    let text = t.partial.text.clone();
    t.toggle_pause();
    assert!(t.paused() && t.busy);
    assert_eq!(t.partial.text, text);
    state.store.threads.push(t);
    state.save().unwrap();
    assert!(std::fs::read_dir(dir.path()).unwrap().all(|entry| {
        let path = entry.unwrap().path();
        // The shared-memory index holds no text and stays locked.
        path.to_string_lossy().ends_with("-shm")
            || !String::from_utf8_lossy(&std::fs::read(path).unwrap()).contains("local-only")
    }));
    let mut restored = State::load(file.clone());
    restored.save().unwrap();
    let next = State::load(file);
    let recovered = next.get(17).unwrap();
    assert!(!recovered.busy);
    assert_eq!(recovered.turns.len(), 2);
    assert!(recovered.turns[1].interrupted);
    assert_eq!(recovered.turns[1].text, text);
    let live = state.get_mut(17).unwrap();
    live.toggle_pause();
    assert!(!live.paused() && live.paused_answer.is_none());
    assert_eq!(live.partial.text, text);
    live.end_session(true);
    assert_eq!(live.turns.len(), 1);
}
#[test]
fn cancel_during_pause_keeps_text_without_error_tab() {
    let mut t = unfinished_chat();
    let text = t.partial.text.clone();
    t.toggle_pause();
    t.cancel.as_ref().unwrap().store(true, Ordering::Relaxed);
    t.end_session(false);
    assert_eq!(t.turns.len(), 2);
    assert_eq!(t.turns[1].text, text);
    assert!(t.turns[1].interrupted && t.paused_answer.is_none());
    assert_eq!(t.outcome, None);
    let mut state = State::default();
    state.store.threads.push(t);
    assert!(
        state
            .tab_progress(17, 130., settings::Accent::named("Blue"), false)
            .is_none()
    );
}
#[test]
fn failure_preserves_text_but_still_reports_error() {
    let mut t = unfinished_chat();
    t.end_session(false);
    assert_eq!(t.outcome, Some(false));
    assert!(t.turns.last().unwrap().interrupted);
    let mut t = unfinished_chat();
    t.partial = Default::default();
    t.end_session(false);
    assert_eq!(t.turns.len(), 1);
}
#[test]
fn restart_restores_unconfirmed_messages_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chat.json");
    let mut state = State::load(file.clone());
    let mut t = unfinished_chat();
    t.running_at_save = true;
    t.provider = "codex".into();
    t.model = "a".into();
    t.send_followup("unconfirmed".into(), String::new());
    t.send_followup("queued".into(), "high".into());
    t.toggle_pause();
    state.store.threads.push(t);
    state.save().unwrap();
    drop(state);
    for _ in 0..2 {
        let mut restored = State::load(file.clone());
        let recovered = restored.get(17).unwrap();
        assert_eq!(recovered.prompt, "unconfirmed\n\nqueued");
        assert_eq!(recovered.turns.len(), 2);
        assert!(recovered.turns[1].interrupted);
        restored.save().unwrap();
    }
}

#[test]
fn failure_restores_live_followups_before_queue_and_draft() {
    let mut t = unfinished_chat();
    t.provider = "codex".into();
    t.model = "a".into();
    t.send_followup("first".into(), String::new());
    t.send_followup("second".into(), String::new());
    t.send_followup("queued".into(), "high".into());
    t.prompt = "draft".into();
    t.end_session(false);
    assert_eq!(t.prompt, "first\n\nsecond\n\nqueued\n\ndraft");
    assert_eq!(t.turns.len(), 2);
    assert!(t.turns[1].interrupted);
}

#[test]
fn replies_keep_the_reference_separate_during_a_live_run_and_recovery() {
    for queue in [false, true] {
        let mut t = unfinished_chat();
        t.provider = "codex".into();
        t.model = if queue { "b" } else { "a" }.into();
        t.reply_to = Some(0);
        t.send_followup("Please explain".into(), String::new());
        assert_eq!(t.reply_to, None);
        if queue {
            assert_eq!(t.queued[0].reply_to, Some(0));
            assert_eq!(t.queued[0].prompt, "Please explain");
        } else {
            assert_eq!(t.turns[1].reply_to, Some(0));
            assert_eq!(t.turns[1].text, "Please explain");
            let sent = t.live_prompt(&t.turns[1].text, t.turns[1].reply_to);
            assert!(sent.contains("Go"));
            assert!(sent.ends_with("Please explain"));
        }
        t.end_session(false);
        assert_eq!(t.prompt, "Please explain");
        assert_eq!(t.reply_to, Some(0));
    }
}

#[test]
fn reply_references_survive_reload_and_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("replies.json");
    let mut state = State::load(path.clone());
    let mut answer = Turn::request("Answer".into(), &[], &[]);
    answer.user = false;
    let mut reply = Turn::request("Explain".into(), &[], &[]);
    reply.reply_to = Some(1);
    state.store.threads.push(Thread {
        id: 17,
        turns: vec![Turn::request("Question".into(), &[], &[]), answer, reply],
        ..Default::default()
    });
    state.save().unwrap();
    state.get_mut(17).unwrap().reply_to = Some(0);
    state.save().unwrap();
    drop(state);
    let state = State::load(path);
    let t = state.get(17).unwrap();
    assert_eq!(t.reply_to, Some(0));
    assert_eq!(t.turns[2].reply_to, Some(1));
    let retry = state.replay(t, 3).unwrap();
    assert_eq!(retry.reply_to, Some(1));
    assert_eq!(retry.prompt, "Explain");
    assert_eq!(retry.turns.len(), 2);
}

#[test]
fn followups_keep_the_selected_model_and_send_order() {
    let mut t = Thread {
        provider: "codex".into(),
        model: "a".into(),
        followups: Some(LiveInput {
            effort: String::new(),
            provider: "codex".into(),
            model: "a".into(),
            inbox: Default::default(),
        }),
        ..Default::default()
    };
    t.partial.text = "abc".into();
    t.partial.status("Denke nach");
    t.send_followup("live".into(), String::new());
    assert_eq!(t.turns[0].sent_at, Some((3, 1)));
    assert_eq!(t.turns.len(), 1);
    t.model = "b".into();
    t.send_followup("second".into(), "high".into());
    t.model = "a".into();
    t.send_followup("third".into(), String::new());
    assert_eq!(t.queued[0].effort, "high");
    assert_eq!(t.turns.len(), 1);
    assert_eq!(t.queued[0].model, "b");
    assert_eq!(t.queued[1].model, "a");
    t.prompt = "urgent".into();
    t.steer_before_queue();
    assert_eq!(t.turns.last().unwrap().text, "urgent");
    assert_eq!(t.queued.len(), 2);
    assert!(t.prompt.is_empty());
    t.prompt = "draft".into();
    t.restore_queue();
    assert_eq!(t.prompt, "second\n\nthird\n\ndraft");
    assert!(t.queued.is_empty());
    t.provider = "claude".into();
    t.send_followup("other provider".into(), String::new());
    assert_eq!(t.queued[0].provider, "claude");
}

#[test]
fn effort_is_saved_per_model_and_ignores_obsolete_levels() {
    let mut b = Board {
        settings: json!({"options":{"codex":[{"id":"a","efforts":["low","ultra"]},{"id":"b","efforts":["low"]}]}}),
        ..Default::default()
    };
    b.chat
        .store
        .efforts
        .insert("codex/a".into(), "ultra".into());
    b.chat.store = serde_json::from_value(json!(b.chat.store)).unwrap();
    assert_eq!(b.chat_effort("codex", "a"), "ultra");
    assert_eq!(b.chat_effort("codex", "b"), "");
    assert_eq!(b.chat_effort("claude", "a"), "");
    b.settings["options"]["codex"][0]["efforts"] = json!(["low"]);
    assert_eq!(b.chat_effort("codex", "a"), "");
}

#[test]
fn last_chat_model_survives_restart_but_never_overrides_existing_chats() {
    let mut b = Board {
        settings: json!({"active":"claude","models":{"claude":"luna"}}),
        ..Default::default()
    };
    b.chat.store = serde_json::from_value(json!({"projects":[],"threads":[]})).unwrap();
    assert_eq!(b.chat_model(&b.chat.draft), ("claude", "luna"));
    b.select_chat_model("codex", "chosen");
    let saved = serde_json::to_vec(&b.chat.store).unwrap();
    b.chat = State::default();
    b.chat.store = serde_json::from_slice(&saved).unwrap();
    let review = b.chat.agent_review_thread("org/app/pull/42").unwrap();
    assert_eq!(b.chat_model(&review), ("codex", "chosen"));
    assert_eq!(b.chat_model(&b.chat.draft), ("codex", "chosen"));
    let mut other = Thread {
        provider: "claude".into(),
        model: "old".into(),
        ..Default::default()
    };
    assert_eq!(b.chat_model(&other), ("claude", "old"));
    other.busy = true;
    assert_eq!(b.chat_model(&other), ("claude", "old"));
    b.select_chat_model("claude", "");
    assert_eq!(b.chat_model(&review), ("claude", ""));
}

#[test]
fn new_chats_default_to_ask_and_saved_modes_survive() {
    assert_eq!(State::default().draft.mode, Mode::Ask);
    for mode in [Mode::Ask, Mode::Plan, Mode::Agent] {
        let saved = serde_json::to_vec(&Thread {
            mode,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(serde_json::from_slice::<Thread>(&saved).unwrap().mode, mode);
    }
}
#[test]
fn full_access_is_scoped_to_agent_chats() {
    let mut t: Thread = serde_json::from_str("{}").unwrap();
    t.mode = Mode::Agent;
    assert!(!t.has_full_access(false));
    assert!(t.has_full_access(true));
    t.full_access = true;
    assert!(t.has_full_access(false));
    assert!(!Thread::default().has_full_access(false));
    for mode in [Mode::Ask, Mode::Plan] {
        t.mode = mode;
        assert!(!t.has_full_access(true));
        assert!(!t.has_full_access(false));
    }
}
#[test]
fn background_waits_for_all_sessions_and_remembers_failures() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chat.json");
    let mut state = State::load(file.clone());
    assert!(!state.has_running_session());
    for id in [1, 2] {
        state.store.threads.push(Thread {
            id,
            busy: true,
            cancel: Some(Arc::new(AtomicBool::new(false))),
            ..Default::default()
        });
    }
    assert!(state.has_running_session());
    let first = state.get_mut(1).unwrap();
    first.busy = false;
    first.cancel = None;
    first.needs_attention = true;
    assert!(state.has_running_session());
    let last = state.get_mut(2).unwrap();
    assert!(!last.cancel.take().unwrap().load(Ordering::Relaxed));
    last.busy = false;
    last.tools.saving = true;
    assert!(state.has_running_session());
    state.get_mut(2).unwrap().tools.saving = false;
    assert!(!state.has_running_session());
    state.save().unwrap();
    let restored = State::load(file);
    assert!(restored.get(1).unwrap().needs_attention);
    assert!(!restored.has_running_session());
}

#[test]
fn restart_restores_chat_access_and_history_but_not_runtime_state() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chat.json");
    let mut state = State::load(file.clone());
    state.store.threads.push(Thread {
        id: 42,
        title: "Demo".into(),
        full_access: true,
        mode: Mode::Agent,
        turns: vec![Turn::request(
            "question".into(),
            &[],
            &["file:/docs/report.md".into()],
        )],
        links: vec!["https://github.com/o/r/pull/42".into()],
        busy: true,
        menu: "full",
        partial: {
            let mut p = ai::chat_cli::Progress::default();
            p.status("temporary");
            p
        },
        ..Default::default()
    });
    state.save().unwrap();
    let next = State::load(file);
    let t = next.get(42).unwrap();
    assert!(t.has_full_access(false));
    assert_eq!(t.turns[0].text, "question");
    assert_eq!(t.turns[0].attachment_names, ["report.md"]);
    assert_eq!(t.links.len(), 1);
    assert!(!t.busy && t.partial.steps.is_empty() && t.menu.is_empty());
}
#[test]
fn deleting_only_removes_the_confirmed_idle_chat_and_rolls_back_on_error() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chat.json");
    let mut state = State::load(file.clone());
    for id in [1, 2] {
        state.store.threads.push(Thread {
            id,
            busy: id == 1,
            ..Default::default()
        });
    }
    assert!(!state.delete_thread(1).unwrap());
    assert!(!state.delete_thread(3).unwrap());
    state.file = PathBuf::new();
    assert!(state.delete_thread(2).is_err());
    assert!(state.get(2).is_some());
    state.file = file.clone();
    assert!(state.delete_thread(2).unwrap());
    let next = State::load(file);
    assert!(next.get(2).is_none());
    assert!(next.get(1).is_some());
}
#[test]
fn title_is_compact() {
    assert_eq!(title("  test   idea\nplease "), "test idea please");
}

/// Work on the UI thread around chats: opening the history, saving and streaming.
#[test]
#[ignore = "local performance measurement"]
fn measure_history() {
    let time = |name: &str, run: &mut dyn FnMut()| {
        let mut times: Vec<_> = (0..15)
            .map(|_| {
                let start = std::time::Instant::now();
                run();
                start.elapsed()
            })
            .collect();
        times.sort_unstable();
        println!("{name}: median {:?}, slowest {:?}", times[7], times[14]);
    };
    time("detect editors", &mut || drop(editor::detect()));
    time("GitHub client", &mut || {
        drop(crate::api::Backend::client().unwrap())
    });
    let answer = "Some **bold** text with `code` and a [link](https://example.com).\n\n```rust\nlet value = compute(1);\n```\n\n";
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chat.json");
    let mut state = State::load(file.clone());
    for id in 1..=60 {
        let mut thread = Thread {
            id,
            title: format!("Chat {id}"),
            ..Default::default()
        };
        for turn in 0..40 {
            thread.turns.push(Turn {
                stored: Default::default(),
                reply_to: None,
                run: None,
                interrupted: false,
                sent_at: None,
                components: Default::default(),
                preview: None,
                attachment_names: vec![],
                steps: vec![],
                details: Default::default(),
                user: turn % 2 == 0,
                text: answer.repeat(if turn % 2 == 0 { 1 } else { 30 }),
            });
        }
        state.store.threads.push(thread);
    }
    state.save().unwrap();
    time("save without changes", &mut || {
        assert!(state.queue_save());
    });
    drop(state);
    time("open history", &mut || {
        drop(storage::Database::open(&file).unwrap())
    });
    for size in [5, 50] {
        let text = answer.repeat(size * 1024 / answer.len());
        time(&format!("parse {size} kB answer"), &mut || {
            drop(components::Document::parse(&text, true))
        });
    }
}
