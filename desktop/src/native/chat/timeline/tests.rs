use super::*;

fn view(position: f32) -> View {
    View {
        top: 32.,
        bottom: 32.,
        height: 500.,
        position,
        overdraw: 200.,
    }
}
/// The real height of a row that was estimated at 100.
fn real(row: usize) -> f32 {
    [40., 300., 90., 700.][row % 4]
}

#[test]
fn corrections_above_the_viewport_do_not_move_visible_text() {
    let mut heights = vec![100.; 200];
    let mut known = vec![false; 200];
    let mut position = 32. + start(&heights, 120);
    let mut measured = HashSet::new();
    for _ in 0..60 {
        // The reader scrolls up in small steps.
        let before = (position - 32., heights.clone());
        let (range, next) = arrange(&mut heights, &known, &view(position), Place::Keep, |i| {
            measured.insert(i);
            real(i)
        });
        let row = |heights: &[f32], at: f32| {
            let row = (0..heights.len())
                .rfind(|&r| start(heights, r) <= at + 0.01)
                .unwrap();
            (row, at - start(heights, row))
        };
        let (old, now) = (row(&before.1, before.0), row(&heights, next - 32.));
        assert_eq!(old.0, now.0);
        if known[old.0] {
            assert!((old.1 - now.1).abs() < 0.05, "{old:?} {now:?}");
        }
        assert!(start(&heights, range.start) <= (next - 32.).max(0.) + 0.01);
        assert!(range.end == 200 || start(&heights, range.end) >= next - 32. + 500.);
        for i in range {
            known[i] = true;
        }
        position = (next - 70.).max(0.);
    }
    assert!(measured.len() < 60, "built {} rows", measured.len());
}

#[test]
fn the_end_is_exact_with_estimated_rows_above() {
    let mut heights = vec![100.; 200];
    let known = vec![false; 200];
    let (range, position) = arrange(&mut heights, &known, &view(0.), Place::End, real);
    assert!(range.end == 200 && range.start > 190);
    assert_eq!(position, 32. + total(&heights) + 32. - 500.);
    // Standing at the end stays there without another correction.
    let known: Vec<_> = (0..200).map(|i| range.contains(&i)).collect();
    let again = arrange(&mut heights, &known, &view(position), Place::Keep, real);
    assert!((again.1 - position).abs() < 0.05);
    // An outdated position below the content falls back to the end.
    let (_, clamped) = arrange(&mut heights, &known, &view(1e6), Place::Keep, real);
    assert!((clamped - position).abs() < 0.05);
}

#[test]
fn jumping_puts_an_unmeasured_prompt_at_the_top() {
    let mut heights = vec![100.; 200];
    let known = vec![false; 200];
    let place = Place::At(80, -16.);
    let (range, position) = arrange(&mut heights, &known, &view(9000.), place, real);
    assert!(range.contains(&80));
    assert!((position - (32. + start(&heights, 80) - 16.)).abs() < 0.05);
    let (_, first) = arrange(&mut heights, &known, &view(9000.), Place::At(0, -16.), real);
    assert_eq!(first, 16.);
    let (range, last) = arrange(
        &mut heights,
        &known,
        &view(0.),
        Place::At(199, -16.),
        |_| 40.,
    );
    assert_eq!(range.end, 200);
    assert_eq!(last, 32. + total(&heights) + 32. - 500.);
}

#[test]
fn short_and_empty_conversations_stay_at_the_top() {
    let mut heights = vec![50., 60.];
    for place in [Place::Keep, Place::End, Place::At(1, -16.)] {
        let (range, position) = arrange(&mut heights, &[true; 2], &view(0.), place, |i| {
            [50., 60.][i]
        });
        assert_eq!((range, position), (0..2, 0.));
    }
    assert_eq!(
        arrange(&mut [], &[], &view(0.), Place::End, |_| 0.),
        (0..0, 0.)
    );
}

fn answer(text: &str) -> Turn {
    serde_json::from_value(json!({"user":false,"text":text})).unwrap()
}
fn prompt(text: &str) -> Turn {
    Turn::request(text.into(), &[], &[])
}

#[test]
fn fork_links_follow_both_the_selected_question_and_last_answer() {
    use Row::*;
    let mut board = Board::default();
    board.chat.store.threads.push(Thread {
        id: 1,
        turns: vec![prompt("Question"), answer("Answer")],
        ..Default::default()
    });
    for end in [1, 2] {
        let mut fork = board.chat.fork_snapshot(1, end);
        fork.id = end as u64 + 1;
        board.chat.store.threads.push(fork);
    }
    assert_eq!(
        board.timeline_rows(board.chat.get(1).unwrap()),
        [Message(0), Child(2), Answer(1), Child(3)]
    );
}

#[test]
fn rows_keep_live_messages_inside_their_answer() {
    let mut board = Board::default();
    let mut live = prompt("steer");
    live.sent_at = Some((1, 0));
    let mut t = Thread {
        id: 1,
        turns: vec![prompt("a"), live.clone(), answer("b"), prompt("c"), live],
        ..Default::default()
    };
    t.queued.push_back(QueuedPrompt::default());
    let child = Thread {
        id: 2,
        parent: Some(delegation::Parent { id: 1, turn: 2 }),
        ..Default::default()
    };
    board.chat.store.threads = vec![t, child];
    let rows = |b: &Board| b.timeline_rows(b.chat.get(1).unwrap());
    use Row::*;
    assert_eq!(
        rows(&board),
        [
            Message(0),
            Answer(2),
            Child(2),
            Message(3),
            Message(4),
            Queued(0)
        ]
    );
    let t = board.chat.get_mut(1).unwrap();
    t.busy = true;
    t.cancel = Some(Default::default());
    assert_eq!(
        rows(&board),
        [
            Message(0),
            Answer(2),
            Child(2),
            Message(3),
            Answer(5),
            Queued(0)
        ]
    );
    assert_eq!(pending(&board.chat.get(1).unwrap().turns, 5), 1);
}

#[test]
fn entrance_animations_do_not_replay_after_scrolling_back() {
    let mut track = Track::default();
    let mut frame = |rows: &[Row]| -> Vec<bool> {
        track.frame += 1;
        rows.iter().map(|&row| track.settled(row)).collect()
    };
    let (a, b) = (Row::Message(1), Row::Answer(2));
    assert_eq!(frame(&[a, b]), [false, false]);
    assert_eq!(frame(&[a, b]), [false, false]);
    assert_eq!(frame(&[a]), [false]);
    assert_eq!(frame(&[a, b]), [false, true]);
    assert_eq!(frame(&[a, b]), [false, true]);
}

/// Draws the conversation like the page does, without the rest of the app.
struct Page(gpui::Entity<Board>);
const SIZE: gpui::Size<Pixels> = gpui::Size {
    width: px(900.),
    height: px(700.),
};
impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |b, cx| {
            let scroll = b.tabs.current().unwrap().scroll.clone();
            b.follow_stream(&scroll, window, cx);
            div()
                .w(SIZE.width)
                .h(SIZE.height)
                .child(
                    div()
                        .id("page")
                        .size_full()
                        .track_scroll(&scroll)
                        .overflow_y_scroll()
                        .font_family("Geist")
                        .line_height(px(20.))
                        .child(col().w_full().py(px(PAGE_TOP)).child(b.chat_page(cx))),
                )
                .when(b.active_tip.is_some(), |el| {
                    el.children(b.chat_map(&scroll, cx))
                })
        })
    }
}

fn conversation(turns: usize) -> Thread {
    let code = "fn main() {\n    println!(\"hi\");\n}\n".repeat(8);
    Thread {
        id: 17,
        turns: (0..turns)
            .map(|i| match i % 2 {
                0 => prompt(&format!("Question {i}: {}", "why? ".repeat(i % 60))),
                _ => answer(&format!(
                    "## Answer {i}\n\nSome **bold** text with `code`. {}\n\n- one\n- two\n\n| A | B |\n|---|---|\n| {i} | x |\n\n```rust\n{code}```\n\nDone.",
                    "A longer explanation follows here. ".repeat(i % 40)
                )),
            })
            .collect(),
        ..Default::default()
    }
}

/// Runs against a hidden window. The app never starts.
fn with_page(
    turns: usize,
    test: impl FnOnce(&gpui::Entity<Board>, &mut Window, &mut App) + 'static,
) {
    let done = Arc::new(AtomicBool::new(false));
    let finished = done.clone();
    gpui_platform::application().run(move |cx| {
        let board = cx.new(|_| {
            let mut b = Board::default();
            b.chat.store.threads.push(conversation(turns));
            b.tabs.chat(17, "Test".into());
            b
        });
        let page = board.clone();
        let opened = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, SIZE, cx))),
                ..Default::default()
            },
            move |_, cx| cx.new(|_| Page(page)),
        );
        cx.spawn(async move |cx| {
            let handle: gpui::AnyWindowHandle = opened.await.unwrap().into();
            handle
                .update(cx, |_, window, cx| test(&board, window, cx))
                .unwrap();
            finished.store(true, Ordering::Relaxed);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.load(Ordering::Relaxed));
}
fn draw(board: &gpui::Entity<Board>, window: &mut Window, cx: &mut App) {
    board.update(cx, |_, cx| cx.notify());
    window.refresh();
    window.draw(cx).clear(cx);
}

#[test]
#[ignore = "requires a desktop graphics session"]
fn temporary_switch_hides_project_chats_and_never_restores_drafts() {
    with_page(0, |board, window, cx| {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("temporary-test.json");
        board.update(cx, |b, cx| {
            b.chat = State::load(path.clone());
            let mut t = conversation(0);
            t.title = new_chat::EMPTY_TITLE.into();
            t.folder = Some(dir.path().into());
            b.chat.store.threads.push(t);
            b.save_chat_now();
            assert!(b.chat.chat_groups().iter().any(|g| !g.threads.is_empty()));
            b.toggle_temporary_chat(cx);
            assert!(b.conversation().temporary);
            assert!(b.chat.chat_groups().is_empty());
            assert!(b.conversation().notice.is_empty());
            assert!(b.chat.last_chat_id().is_none());
            b.toggle_temporary_chat(cx);
            assert!(!b.conversation().temporary);
            b.toggle_temporary_chat(cx);
        });
        draw(board, window, cx);
        board.update(cx, |b, cx| {
            b.chat_mut().turns.push(prompt("short question"));
            b.toggle_temporary_chat(cx);
            assert!(b.conversation().temporary);
            b.new_chat(cx);
            b.chat_mut().prompt = "previously saved draft".into();
            b.save_chat_now();
            b.toggle_temporary_chat(cx);
            b.chat_mut().prompt = "do not save".into();
            b.save_chat_now();
            b.chat = State::default();
            let state = State::load(path);
            assert!(state.store.threads.is_empty());
            assert!(state.draft.prompt.is_empty());
            assert!(!state.draft.temporary);
        });
    });
}

#[test]
#[ignore = "requires a desktop graphics session"]
fn project_facts_need_no_picker_or_save_notice() {
    with_page(0, |board, _, cx| {
        let dir = tempfile::tempdir().unwrap();
        board.update(cx, |b, cx| {
            b.chat = State::load(dir.path().join("facts.json"));
            b.chat.store.threads.push(conversation(0));
            b.chat_mut().folder = Some(dir.path().into());
            b.capture_brain("Bitte merk dir, dass wir pnpm nutzen.");
            for input in [
                "/memory facts edit 1",
                "/memory facts update 1 knowledge Wir nutzen pnpm.",
                "/memory project",
                "/memory project Use pnpm",
            ] {
                b.chat_mut().prompt = input.into();
                b.send_chat(cx);
                assert!(b.conversation().menu.is_empty());
                assert!(b.conversation().notice.is_empty());
            }
        });
    });
}

#[test]
#[ignore = "requires a desktop graphics session"]
fn local_commands_round_trip_without_contacting_a_provider() {
    with_page(2, |board, window, cx| {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("command-test.json");
        board.update(cx, |b, cx| {
            b.chat = State::load(path.clone());
            b.chat.store.threads.push(conversation(2));
            for command in [
                "/ask",
                "/web on",
                "/session on",
                "/history on",
                "/memory chat Keep the tests",
                "/tasks add Test one",
                "/artifact last",
                "/status",
                "/context",
            ] {
                b.chat_mut().prompt = command.into();
                b.send_chat(cx);
                assert!(!b.conversation().busy, "{command}");
                assert!(b.conversation().prompt.is_empty(), "{command}");
            }
            b.chat_mut().prompt = "Follow-up".into();
            b.chat_mut().reply_to = Some(1);
            b.save_chat_now();
        });
        draw(board, window, cx);
        board.update(cx, |b, _| {
            b.chat = State::default();
            b.chat = State::load(path);
            let t = b.conversation();
            assert!(t.capabilities.web && t.native_sessions && t.keep_output);
            assert_eq!(t.reply_to, Some(1));
            assert_eq!(t.prompt, "Follow-up");
            assert!(!t.artifacts.is_empty() && !t.workplan.is_empty());
            assert_eq!(t.turns.len(), 2);
        });
    });
}
fn scroll(board: &gpui::Entity<Board>, cx: &App) -> gpui::ScrollHandle {
    board.read(cx).tabs.current().unwrap().scroll.clone()
}
fn anchor(board: &gpui::Entity<Board>, turn: usize, cx: &App) -> f32 {
    let b = board.read(cx);
    let y = b.conversation().studio.anchors.borrow()[&turn];
    y + f32::from(scroll(board, cx).offset().y)
}

#[test]
#[ignore = "requires a desktop graphics session"]
fn long_conversations_scroll_jump_and_follow() {
    with_page(300, |board, window, cx| {
        for _ in 0..3 {
            draw(board, window, cx);
        }
        let handle = scroll(board, cx);
        // Opening starts at the top. Prompts and answers have jump targets.
        assert_eq!(handle.offset().y, px(0.));
        let count = board.read(cx).conversation().studio.anchors.borrow().len();
        assert_eq!(count, 300);

        // A marker leads to its prompt although nothing around it was built before.
        let go = |goal, cx: &App| {
            let track = board.read(cx).conversation().studio.track.clone();
            track.borrow_mut().go(goal);
        };
        go(Goal::Turn(160), cx);
        draw(board, window, cx);
        assert!((anchor(board, 160, cx) - 16.).abs() < 1., "jump missed");
        draw(board, window, cx);
        assert!((anchor(board, 160, cx) - 16.).abs() < 1., "jump drifted");

        // Scrolling up moves the text by exactly the wheel distance.
        for _ in 0..80 {
            let top = board
                .read(cx)
                .conversation()
                .studio
                .anchors
                .borrow()
                .iter()
                .map(|(&i, &y)| (i, y + f32::from(handle.offset().y)))
                .find(|(_, y)| *y > 0. && *y < 600.);
            handle.set_offset(handle.offset() + gpui::point(px(0.), px(90.)));
            draw(board, window, cx);
            if let Some((turn, y)) = top {
                let moved = anchor(board, turn, cx) - y;
                assert!((moved - 90.).abs() < 1.5, "moved {moved}");
            }
        }

        // Sending jumps to the end, and streaming keeps following it.
        board.update(cx, |b, _| {
            let t = b.chat.get_mut(17).unwrap();
            t.turns.push(prompt("Go"));
            t.busy = true;
            t.cancel = Some(Default::default());
            t.started = Some(Instant::now());
            b.scroll_chat_end();
        });
        draw(board, window, cx);
        let end = |cx: &App| {
            let s = scroll(board, cx);
            f32::from(s.max_offset().y + s.offset().y)
        };
        assert!(end(cx).abs() < 1.);
        draw(board, window, cx);
        for i in 0..40 {
            board.update(cx, |b, _| {
                let t = b.chat.get_mut(17).unwrap();
                t.partial.text.push_str(&format!("Paragraph {i}.\n\n"));
            });
            draw(board, window, cx);
        }
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(16));
            draw(board, window, cx);
        }
        assert!(end(cx).abs() < 1.5, "left the end by {}", end(cx));

        // Reading further up is not disturbed by new text.
        handle.set_offset(handle.offset() + gpui::point(px(0.), px(900.)));
        draw(board, window, cx);
        let before = anchor(board, 298, cx);
        for _ in 0..5 {
            board.update(cx, |b, _| {
                let t = b.chat.get_mut(17).unwrap();
                t.partial.text.push_str("More text.\n\n");
            });
            draw(board, window, cx);
        }
        assert!((anchor(board, 298, cx) - before).abs() < 0.5);
    });
}

/// Parts of a long answer are left out while they are far away. Nobody may notice.
#[test]
#[ignore = "requires a desktop graphics session"]
fn long_answers_keep_their_height_and_show_no_gaps() {
    with_page(2, |board, window, cx| {
        board.update(cx, |b, _| {
            let mut text = String::new();
            for i in 0..200 {
                text += &format!("## Part {i}\n\n{}\n\n- one\n- **two**\n\n", "Words to wrap. ".repeat(i % 30));
                if i % 3 == 0 {
                    text += "```rust\nlet a = 1;\nlet b = 2;\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n";
                }
            }
            // One text without code or tables is a single part of many blocks.
            text += &"Another paragraph.\n\n".repeat(300);
            b.chat.get_mut(17).unwrap().turns.push(answer(&text));
        });
        let handle = scroll(board, cx);
        draw(board, window, cx);
        draw(board, window, cx);
        lazy::take_gaps();
        draw(board, window, cx);
        let height = handle.max_offset().y;
        assert!(height > px(15000.), "too short: {height:?}");
        assert!(lazy::take_gaps()[0] > 10, "everything was built");
        while -handle.offset().y < height - px(1.) {
            handle.set_offset(handle.offset() - gpui::point(px(0.), px(240.)));
            draw(board, window, cx);
            assert_eq!(lazy::take_gaps()[1], 0, "gap at {:?}", handle.offset().y);
            let now = handle.max_offset().y;
            assert!(
                (now - height).abs() < px(1.),
                "height {height:?} became {now:?}"
            );
        }
        // A jump is complete one frame later.
        handle.set_offset(gpui::point(px(0.), px(-3000.)));
        draw(board, window, cx);
        lazy::take_gaps();
        draw(board, window, cx);
        assert_eq!(lazy::take_gaps()[1], 0);
    });
}

#[test]
#[ignore = "local performance measurement"]
fn measure_long_chat() {
    with_page(500, |board, window, cx| {
        let track = board.read(cx).conversation().studio.track.clone();
        for everything in [true, false] {
            track.borrow_mut().everything = everything;
            draw(board, window, cx);
            draw(board, window, cx);
            let frames = if everything { 3 } else { 60 };
            track.borrow_mut().built = 0;
            let start = Instant::now();
            for i in 0..frames {
                if everything {
                    // Before, every repaint also parsed every message again.
                    markdown::clear_cache();
                    interface::clear_cache();
                }
                let handle = scroll(board, cx);
                handle.set_offset(gpui::point(px(0.), px(-4000. - 40. * i as f32)));
                draw(board, window, cx);
            }
            println!(
                "500 turns, {}: {:?} per repaint, {} of 500 messages built",
                if everything { "before" } else { "after" },
                start.elapsed() / frames,
                track.borrow().built / frames as usize,
            );
        }
    });
}

#[test]
fn long_threads_measure_only_nearby_messages() {
    let mut heights = vec![100.; 10000];
    let known = vec![true; heights.len()];
    let mut measured = 0;
    let (visible, _) = arrange(&mut heights, &known, &view(500000.), Place::Keep, |_| {
        measured += 1;
        100.
    });
    assert!(visible.start > 4000);
    assert!(measured <= 12);
}

#[test]
#[ignore = "requires a desktop graphics session"]
fn history_hover_and_card_reply_preserve_the_draft() {
    with_page(20, |board, window, cx| {
        let dir = tempfile::tempdir().unwrap();
        board.update(cx, |b, _| {
            b.chat = State::load(dir.path().join("card.json"));
            b.chat.store.threads.push(conversation(20));
        });
        draw(board, window, cx);
        board.update(cx, |b, cx| {
            b.hover_tip("chat-map-17-0", true, cx);
            assert!(b.active_tip.is_some());
        });
        draw(board, window, cx);
        board.update(cx, |b, cx| {
            b.hover_tip("chat-map-17-0", false, cx);
            assert!(b.active_tip.is_none());
            let t = b.chat_mut();
            t.prompt = "Privater Entwurf".into();
            t.reply_to = Some(1);
            t.busy = true;
            t.followups = Some(LiveInput {
                provider: "codex".into(),
                model: "test".into(),
                effort: String::new(),
                inbox: Default::default(),
            });
            b.send_option("Jetzt umsetzen und auf main pushen", cx);
            let t = b.conversation();
            assert_eq!(
                t.pending_choice.as_ref().unwrap().prompt,
                "Jetzt umsetzen und auf main pushen"
            );
            assert_eq!(t.prompt, "Privater Entwurf");
            assert_eq!(t.reply_to, Some(1));
        });
    });
}
