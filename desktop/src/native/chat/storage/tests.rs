use super::*;

const OLD: &str = r#"{
    "projects": [{"name":"org/app","path":"checkout"}],
    "threads": [
        {"id":20,"title":"Newest","pinned":true,"mode":"Ask","conflict_pr":"https://github.com/org/app/pull/4",
         "turns":[{"user":true,"text":"Grüße 👋"},{"user":false,"text":"Hello","steps":[[0,"Lese Datei"]]}],
         "links":["https://github.com/org/app"],"unknown":true},
        {"title":"No ID","turns":[{"user":true,"text":"One"}]},
        {"id":0,"title":"Also none"},
        {"id":10,"turns":[],"paused_answer":{"user":false,"text":"Partial","interrupted":true}}
    ]
}"#;

fn file(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("chat-me.json")
}
fn count(file: &Path, table: &str) -> i64 {
    Connection::open(path(file))
        .unwrap()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}
fn thread(id: u64, texts: &[&str]) -> Thread {
    Thread {
        id,
        title: format!("Chat {id}"),
        turns: texts
            .iter()
            .map(|t| Turn::request((*t).into(), &[], &[]))
            .collect(),
        ..Default::default()
    }
}
fn queued(prompt: &str) -> QueuedPrompt {
    QueuedPrompt {
        reply_to: None,
        prompt: prompt.into(),
        provider: "codex".into(),
        model: "a".into(),
        effort: "high".into(),
    }
}
/// The changes a save would write now, in a readable form.
fn pending(state: &mut State) -> Vec<String> {
    let (store, draft) = (&mut state.store, &mut state.draft);
    let written = &mut state.db.as_mut().unwrap().written;
    let changes = written.changes(store, draft, false).unwrap();
    changes
        .iter()
        .map(|c| match c {
            Change::Reset => "reset".into(),
            Change::Meta(key, _) => (*key).to_owned(),
            Change::Thread(id, _) => format!("thread {id}"),
            Change::Turn(id, i, _) => format!("turn {id}/{i}"),
            Change::Truncate(id, n) => format!("truncate {id}/{n}"),
            Change::Unsent(id, _) => format!("unsent {id}"),
            Change::Delete(id) => format!("delete {id}"),
        })
        .collect()
}

#[test]
fn rail_resizing_updates_preferences_without_rewriting_transcripts() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let mut state = State::load(file.clone());
    state.store.threads.push(thread(7, &["History"]));
    state.save().unwrap();
    let before = state.unsent_signature();
    state.store.rail.width = if state.store.rail.width == 280 {
        255
    } else {
        280
    };
    let width = state.store.rail.width;
    assert_ne!(before, state.unsent_signature());
    state.save().unwrap();
    drop(state);
    let mut state = State::load(file);
    assert_eq!(state.store.rail.width, width);
    state.store.rail.width += 1;
    assert_eq!(pending(&mut state), ["rail"]);
}

#[test]
fn temporary_chats_and_side_question_drafts_do_not_reach_disk() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let mut state = State::load(file.clone());
    let mut saved = thread(1, &["keep"]);
    saved.prompt = "/side sensitive".into();
    let mut temp = thread(2, &["secret"]);
    temp.temporary = true;
    temp.prompt = "secret".into();
    state.store.threads = vec![saved, temp];
    state.draft.prompt = "  /temporary secret".into();
    state.save().unwrap();
    drop(state);
    assert_eq!(count(&file, "threads"), 1);
    assert_eq!(count(&file, "turns"), 1);
    let reloaded = State::load(file);
    assert_eq!(reloaded.store.threads.len(), 1);
    assert!(reloaded.get(1).unwrap().prompt.is_empty());
    assert!(reloaded.draft.prompt.is_empty());
}

#[test]
fn old_json_moves_once_and_stays_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    std::fs::write(&file, OLD).unwrap();
    let mut state = State::load(file.clone());
    assert!(state.unreadable.is_none());
    let titles: Vec<_> = state
        .store
        .threads
        .iter()
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(titles, ["Newest", "No ID", "Also none", ""]);
    let ids: HashSet<_> = state.store.threads.iter().map(|t| t.id).collect();
    assert!(ids.len() == 4 && !ids.contains(&0));
    let first = state.get(20).unwrap();
    assert_eq!(first.mode, Mode::Ask);
    assert!(serde_json::to_value(first).unwrap().get("pinned").is_none());
    assert_eq!(first.target_pr, "https://github.com/org/app/pull/4");
    assert_eq!(first.turns[0].text, "Grüße 👋");
    assert_eq!(first.turns[1].steps, [(0, "Lese Datei".to_owned())]);
    assert_eq!(state.get(10).unwrap().turns[0].text, "Partial");
    assert_eq!(state.store.projects[0].name, "org/app");
    state.get_mut(20).unwrap().title = "Renamed".into();
    drop(state);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), OLD);
    // The database is authoritative now, even if the old file changes or disappears.
    std::fs::write(&file, "{}").unwrap();
    let next = State::load(file);
    assert_eq!(next.get(20).unwrap().title, "Renamed");
    assert_eq!(next.store.threads.len(), 4);
}

#[test]
fn unreadable_history_is_never_replaced() {
    for broken_database in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let file = file(&dir);
        let source = if broken_database { OLD } else { "{broken" };
        std::fs::write(&file, source).unwrap();
        let junk = "not a database ".repeat(400);
        if broken_database {
            std::fs::write(path(&file), &junk).unwrap();
        }
        let mut state = State::load(file.clone());
        assert!(state.unreadable.is_some() && !state.status.is_empty());
        assert!(state.save().is_err() && !state.queue_save());
        assert!(state.flush(), "the window can still close");
        state.store.threads.push(thread(3, &["new"]));
        assert!(state.save().is_err());
        drop(state);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), source);
        if broken_database {
            assert_eq!(std::fs::read_to_string(path(&file)).unwrap(), junk);
        } else {
            // Repairing the file is enough to import it on the next start.
            std::fs::write(&file, OLD).unwrap();
            assert_eq!(State::load(file).store.threads.len(), 4);
        }
    }
}

#[test]
fn damaged_rows_and_newer_versions_stop_loading() {
    for sql in [
        "UPDATE turns SET body='{'",
        "UPDATE threads SET body='{'",
        "PRAGMA user_version=99",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let file = file(&dir);
        std::fs::write(&file, OLD).unwrap();
        drop(State::load(file.clone()));
        Connection::open(path(&file))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
        let mut state = State::load(file.clone());
        assert!(state.unreadable.is_some(), "{sql}");
        assert!(state.save().is_err());
        drop(state);
        assert_eq!(count(&file, "threads"), 4);
    }
}

#[test]
fn interrupted_import_starts_over() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    std::fs::write(&file, OLD).unwrap();
    {
        // A process that died before the commit leaves its transaction behind.
        let mut db = Connection::open(path(&file)).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE threads(id INTEGER PRIMARY KEY, body TEXT NOT NULL);")
            .unwrap();
        let tx = db.transaction().unwrap();
        tx.execute("INSERT INTO threads VALUES(1,'{}')", [])
            .unwrap();
    }
    let state = State::load(file);
    assert_eq!(state.store.threads.len(), 4);
    assert!(state.get(1).is_none());
}

#[test]
fn only_changed_messages_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = State::load(file(&dir));
    state.store.threads.push(thread(1, &["a", "b"]));
    state.store.threads.push(thread(2, &["c"]));
    state.save().unwrap();
    assert!(pending(&mut state).is_empty());
    let first = state.get_mut(1).unwrap();
    first.turns.push(Turn::request("new".into(), &[], &[]));
    assert_eq!(pending(&mut state), ["turn 1/2"]);
    state.get_mut(2).unwrap().title = "Renamed".into();
    assert_eq!(pending(&mut state), ["thread 2"]);
    state.get_mut(2).unwrap().prompt = "Draft".into();
    assert_eq!(pending(&mut state), ["unsent 2"]);
    let copy = state.get(1).unwrap().turns[0].clone();
    state.get_mut(2).unwrap().turns.push(copy);
    assert_eq!(pending(&mut state), ["turn 2/1"]);
    state.get_mut(1).unwrap().turns.truncate(1);
    assert_eq!(pending(&mut state), ["truncate 1/1"]);
    state.store.threads.swap(0, 1);
    assert_eq!(pending(&mut state), ["order"]);
    state.store.threads.remove(0);
    assert_eq!(pending(&mut state), ["order", "delete 2"]);
}

#[test]
fn history_round_trips_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let mut state = State::load(file.clone());
    for id in [5, 9, 7] {
        state
            .store
            .threads
            .insert(0, thread(id, &["one", "two", "three"]));
    }
    state.store.efforts.insert("codex/a".into(), "high".into());
    state.store.last_model = Some(("codex".into(), "a".into()));
    state.save().unwrap();
    let expected = serde_json::to_value(&state.store).unwrap();
    let next = State::load(file);
    assert_eq!(serde_json::to_value(&next.store).unwrap(), expected);
}

#[test]
fn queued_writes_keep_their_order_and_survive_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let mut state = State::load(file.clone());
    state.store.threads.push(thread(1, &[]));
    for i in 0..300 {
        let t = state.get_mut(1).unwrap();
        t.title = format!("Title {i}");
        t.turns
            .push(Turn::request(format!("Message {i}"), &[], &[]));
        assert!(state.queue_save());
    }
    // An empty waiting write is a barrier behind everything queued before it.
    state.save().unwrap();
    // Copy the files as a crash would leave them, with the WAL still open.
    let crash = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let entry = entry.unwrap();
        if !entry.file_name().to_string_lossy().ends_with("-shm") {
            std::fs::copy(entry.path(), crash.path().join(entry.file_name())).unwrap();
        }
    }
    let next = State::load(crash.path().join("chat-me.json"));
    let t = next.get(1).unwrap();
    assert_eq!(t.title, "Title 299");
    assert!(
        t.turns
            .iter()
            .enumerate()
            .all(|(i, turn)| turn.text == format!("Message {i}"))
    );
    assert_eq!(t.turns.len(), 300);
}

#[test]
fn closing_writes_everything_that_is_still_queued() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let mut state = State::load(file.clone());
    state.store.threads.push(thread(1, &["a"]));
    assert!(state.queue_save());
    state.draft.prompt = "Typed just now".into();
    // Signing out replaces the state without another save.
    state = State::default();
    assert!(state.store.threads.is_empty());
    let next = State::load(file);
    assert_eq!(next.get(1).unwrap().turns.len(), 1);
    assert_eq!(next.draft.prompt, "Typed just now");
}

#[test]
fn deleting_removes_every_row_of_a_chat() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let mut state = State::load(file.clone());
    for id in [1, 2] {
        let mut t = thread(id, &["a", "b"]);
        t.prompt = "Draft".into();
        state.store.threads.push(t);
    }
    state.save().unwrap();
    assert!(state.delete_thread(1).unwrap());
    assert_eq!(count(&file, "threads"), 1);
    assert_eq!(count(&file, "turns"), 2);
    drop(state);
    let next = State::load(file);
    assert!(next.get(1).is_none());
    assert_eq!(next.get(2).unwrap().prompt, "Draft");
}

#[test]
fn a_failed_write_is_reported_and_repaired_by_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let mut state = State::load(file.clone());
    state.store.threads.push(thread(1, &["a"]));
    state.store.threads.push(thread(2, &["b"]));
    state.save().unwrap();
    let db = Connection::open(path(&file)).unwrap();
    db.execute_batch("ALTER TABLE turns RENAME TO hidden")
        .unwrap();
    let failures = state.db.as_ref().unwrap().failures();
    state
        .get_mut(1)
        .unwrap()
        .turns
        .push(Turn::request("lost?".into(), &[], &[]));
    assert!(state.queue_save());
    assert!(failures.recv_blocking().is_ok());
    // A failed deletion keeps the chat in memory as well.
    assert!(state.delete_thread(2).is_err());
    assert!(state.get(2).is_some() && state.save().is_err());
    db.execute_batch("ALTER TABLE hidden RENAME TO turns")
        .unwrap();
    state.save().unwrap();
    drop(state);
    let next = State::load(file);
    assert_eq!(next.get(1).unwrap().turns[1].text, "lost?");
    assert_eq!(next.get(2).unwrap().turns.len(), 1);
}

#[test]
fn unsent_work_returns_to_the_composer_without_starting() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let mut state = State::load(file.clone());
    let attachment = || attachments::Attachment {
        name: "notes.txt".into(),
        data: attachments::Data::Text(Arc::new("private content".into())),
    };
    let mut t = thread(1, &["Go"]);
    t.busy = true;
    t.prompt = "third".into();
    t.queued = [queued("first"), queued("second")].into();
    t.files.push(attachment());
    state.store.threads.push(t);
    let link = "https://github.com/org/app/pull/4".to_owned();
    state.draft = Thread {
        prompt: "New idea".into(),
        mode: Mode::Ask,
        full_access: true,
        provider: "claude".into(),
        model: "opus".into(),
        links: vec![link.clone()],
        project: Some(Project {
            name: "org/app".into(),
            path: "checkout".into(),
        }),
        compare_model: Some(("codex".into(), "a".into())),
        files: vec![attachment()],
        ..Default::default()
    };
    state.save().unwrap();
    drop(state);
    let bytes = std::fs::read(path(&file)).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("private content"));

    let mut next = State::load(file.clone());
    let t = next.get(1).unwrap();
    assert_eq!(t.prompt, "first\n\nsecond\n\nthird");
    assert!(t.queued.is_empty() && !t.busy && t.turns.len() == 1);
    assert!(t.notice.contains("Nothing was sent"));
    // This file belonged to the message that was running, not to the draft.
    assert!(!t.notice.contains("notes.txt"));
    let draft = &next.draft;
    assert_eq!(draft.prompt, "New idea");
    assert!(draft.mode == Mode::Ask && !draft.full_access);
    assert_eq!(draft.links, [link]);
    assert_eq!(
        (draft.provider.as_str(), draft.model.as_str()),
        ("claude", "opus")
    );
    assert_eq!(draft.project.as_ref().unwrap().name, "org/app");
    assert!(draft.compare_model.is_some());
    assert!(draft.notice.contains("notes.txt") && draft.files.is_empty());
    next.save().unwrap();
    drop(next);
    let last = State::load(file);
    assert!(last.draft.notice.is_empty() && last.get(1).unwrap().notice.is_empty());
    assert_eq!(last.get(1).unwrap().prompt, "first\n\nsecond\n\nthird");
}

#[test]
#[ignore = "local performance measurement"]
fn measure_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = State::load(file(&dir));
    let text = "A finished answer with some words. ".repeat(60);
    for id in 1..=200 {
        let texts = vec![text.as_str(); 50];
        state.store.threads.push(thread(id, &texts));
    }
    let start = std::time::Instant::now();
    let json = serde_json::to_vec(&state.store).unwrap();
    std::fs::write(dir.path().join("before.json"), &json).unwrap();
    println!(
        "before: {} MB per save in {:?}",
        json.len() >> 20,
        start.elapsed()
    );
    state.save().unwrap();
    let turn = Turn::request(text.clone(), &[], &[]);
    state.get_mut(100).unwrap().turns.push(turn);
    let start = std::time::Instant::now();
    assert!(state.queue_save());
    println!("after: one new message queued in {:?}", start.elapsed());
    let start = std::time::Instant::now();
    state.save().unwrap();
    println!("after: waiting for the commit {:?}", start.elapsed());
}

#[test]
#[ignore = "requires a desktop event loop"]
fn typing_is_saved_after_a_pause_and_failures_are_shown() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let done = Arc::new(AtomicBool::new(false));
    let finished = done.clone();
    gpui_platform::application().run(move |cx| {
        let board = cx.new(|_| Board {
            chat: State::load(file.clone()),
            ..Default::default()
        });
        cx.spawn(async move |cx| {
            let timer = cx.background_executor().clone();
            let db = Connection::open(path(&file)).unwrap();
            let saved = || -> String {
                db.query_row("SELECT body FROM unsent WHERE thread=0", [], |r| r.get(0))
                    .unwrap_or_default()
            };
            let mut texts = vec![];
            for text in ["Typ", "Typing", "Typing done"] {
                board.update(cx, |b, cx| {
                    b.chat.draft.prompt = text.into();
                    b.watch_storage(cx);
                });
                timer.timer(Duration::from_millis(150)).await;
                texts.push(saved());
            }
            timer.timer(Duration::from_millis(700)).await;
            let settled = saved();
            db.execute_batch("ALTER TABLE unsent RENAME TO hidden")
                .unwrap();
            board.update(cx, |b, cx| {
                b.chat.draft.prompt = "Fails".into();
                b.watch_storage(cx);
            });
            timer.timer(Duration::from_millis(900)).await;
            let shown = board.update(cx, |b, _| b.error == Some(SAVE_FAILED));
            db.execute_batch("ALTER TABLE hidden RENAME TO unsent")
                .unwrap();
            // The write is retried without any further input.
            timer.timer(Duration::from_millis(5500)).await;
            finished.store(
                texts.iter().all(|t| !t.contains("Typ"))
                    && settled.contains("Typing done")
                    && shown
                    && saved().contains("Fails"),
                Ordering::Relaxed,
            );
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.load(Ordering::Relaxed));
}

/// Run with `cargo test --release measure_saving -- --ignored --nocapture`.
#[test]
#[ignore = "prints timings"]
fn measure_saving() {
    let mut store = Store::default();
    for id in 1..=300 {
        store.threads.push(Thread {
            id,
            title: format!("Chat {id} about a longer topic"),
            ..Default::default()
        });
    }
    let (mut written, mut draft) = (Written::default(), Thread::default());
    written.changes(&mut store, &mut draft, false).unwrap();
    let mut times: Vec<_> = (0..200)
        .map(|_| {
            let start = std::time::Instant::now();
            let changes = written.changes(&mut store, &mut draft, false).unwrap();
            assert!(changes.is_empty());
            start.elapsed()
        })
        .collect();
    times.sort();
    println!("nothing changed in 300 chats: {:?}", times[100]);
}
