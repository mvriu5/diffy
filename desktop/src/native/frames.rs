//! Cost of drawing the complete window, the work behind every click, key and animation frame.
use super::*;
use std::time::{Duration, Instant};

fn pull(id: usize) -> Arc<V> {
    let state = ["SUCCESS", "FAILURE", "PENDING"][id % 3];
    Arc::new(json!({
        "id": format!("P{id}"), "number": id, "__typename": "PullRequest",
        "title": format!("Improve the loading of page {id} and keep its position"),
        "url": format!("https://github.com/org/r{}/pull/{id}", id % 6),
        "updatedAt": "2026-12-01T10:00:00Z", "author": {"login": "someone"},
        "repository": {"nameWithOwner": format!("org/r{}", id % 6)},
        "assignees": {"nodes": [{"login": "me"}]},
        "reviewRequests": {"nodes": [{"requestedReviewer": {"login": "reviewer"}}]},
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": state}}}]},
        "projectItems": {"nodes": [{"status": {"name": "In progress", "color": "YELLOW"}}]}
    }))
}

fn run(id: usize) -> V {
    let conclusion = ["success", "failure", "cancelled"][id % 3];
    json!({
        "id": id, "name": "Desktop", "display_title": format!("Improve the loading of page {id}"),
        "status": "completed", "conclusion": conclusion, "event": "push", "head_branch": "main",
        "run_number": id, "head_sha": format!("{id:040}"), "run_attempt": 1,
        "html_url": format!("https://github.com/org/r/actions/runs/{id}"),
        "created_at": "2026-12-01T10:00:00Z", "updated_at": "2026-12-01T10:05:00Z",
        "run_started_at": "2026-12-01T10:00:00Z", "actor": {"login": "me"},
        "repository": {"full_name": format!("org/r{}", id % 6)}
    })
}

fn board(items: usize, cx: &mut Context<Board>) -> Board {
    let mut b = Board {
        focus: Some(cx.focus_handle()),
        api: Some(Arc::new(api::test_backend("test"))),
        data: Arc::new(Overview {
            viewer: json!({"login": "me"}),
            assigned: (0..items).map(pull).collect(),
            ..Default::default()
        }),
        ..Default::default()
    };
    b.init_fields(cx);
    b
}

#[derive(Clone, Copy, Debug)]
enum Change {
    /// A click or key: everything may look different.
    Board,
    /// Hovering or scrolling the page.
    Page,
    /// An animation outside the page.
    Animation,
}

async fn draw(
    window: gpui::WindowHandle<Board>,
    change: Change,
    cx: &mut gpui::AsyncApp,
) -> Duration {
    // Views hear about the change once this update ends.
    window
        .update(cx, |b, _, cx| match change {
            Change::Board => cx.notify(),
            _ => b.parts(cx).animate(matches!(change, Change::Page), cx),
        })
        .unwrap();
    let window: gpui::AnyWindowHandle = window.into();
    window
        .update(cx, |_, window, cx| {
            let start = Instant::now();
            window.draw(cx).clear(cx);
            start.elapsed()
        })
        .unwrap()
}

fn summary_line(line: &str) {
    if let Some(path) = std::env::var_os("GITHUB_STEP_SUMMARY") {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(file, "{line}").unwrap();
    }
}

/// Median and p95 of 100 frames after the entrance animations ended.
/// `DIFFY_BENCH=chat,home` limits the run to the cases whose name contains one of these.
async fn measure(name: &str, window: gpui::WindowHandle<Board>, cx: &mut gpui::AsyncApp) {
    if std::env::var("DIFFY_BENCH").is_ok_and(|only| !only.split(',').any(|s| name.contains(s))) {
        return;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        draw(window, Change::Board, cx).await;
    }
    for change in [Change::Board, Change::Page, Change::Animation] {
        let mut times = vec![];
        for _ in 0..100 {
            times.push(draw(window, change, cx).await);
        }
        times.sort_unstable();
        println!(
            "{name}, {change:?}: median {:?}, 95 % {:?}",
            times[50], times[94]
        );
        summary_line(&format!(
            "| {name} ({change:?}) | {} | {} |",
            times[50].as_micros(),
            times[94].as_micros()
        ));
    }
}

/// The files of a pull request, each with a long diff.
fn review(lines: usize, files: usize) -> Vec<V> {
    let mut patch = format!("@@ -1,{0} +1,{0} @@ fn main() {{", lines / 3 * 2);
    for i in 0..lines / 3 {
        patch += &format!(
            "\n     let value_{i} = compute(\"text\", {i});\n-    if value_{i} > 10 {{ return; }}\n+    if value_{i} > 20 {{ return Err(value_{i}); }}"
        );
    }
    (0..files)
        .map(|i| json!({"filename": format!("src/module_{i}/lib.rs"), "status": "modified", "additions": lines / 3, "deletions": lines / 3, "patch": patch}))
        .collect()
}

/// Animations beside the page must not build it again, and changes must still reach it.
#[test]
#[ignore = "opens a window"]
fn page_is_only_built_for_its_own_changes() {
    gpui_platform::application().run(|cx| {
        let size = size(px(1200.), px(800.));
        let opened = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| board(10, cx)),
        );
        cx.spawn(async move |cx| {
            let window = opened.await.unwrap();
            let view = window.update(cx, |_, _, cx| cx.entity()).unwrap();
            let any: gpui::AnyWindowHandle = window.into();
            any.update(cx, |_, window, _| window.resize(size)).unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(1200) {
                draw(window, Change::Board, cx).await;
            }
            let rows = |cx: &mut gpui::AsyncApp| view.read_with(cx, |b, _| b.rows.borrow().len());
            assert_eq!(rows(cx), 10);

            // Only a page that is built again registers its rows again.
            view.update(cx, |b, _| b.rows.get_mut().clear());
            draw(window, Change::Animation, cx).await;
            assert_eq!(rows(cx), 0, "an animation rebuilt the page");
            draw(window, Change::Board, cx).await;
            assert_eq!(rows(cx), 10, "a change did not reach the page");

            // The options of an open menu have to survive every frame.
            view.update(cx, |b, _| {
                b.nav.get_mut().picks.push(std::rc::Rc::new(|_, _| {}));
                b.rows.get_mut().clear();
            });
            draw(window, Change::Animation, cx).await;
            assert_eq!(rows(cx), 10, "a page with an open menu was reused");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The embedded browser is a native window: it has to live exactly as long as its pane.
#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop and the WebView2 runtime"]
fn browser_stays_while_its_pane_is_drawn() {
    gpui_platform::application().run(|cx| {
        let size = size(px(1500.), px(800.));
        let opened = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| {
                    let mut b = board(3, cx);
                    b.tab = 4;
                    b.chat.sample_preview("http://127.0.0.1:9/");
                    b
                })
            },
        );
        cx.spawn(async move |cx| {
            let window = opened.await.unwrap();
            let view = window.update(cx, |_, _, cx| cx.entity()).unwrap();
            let any: gpui::AnyWindowHandle = window.into();
            any.update(cx, |_, window, _| window.resize(size)).unwrap();
            for change in [Change::Board, Change::Animation, Change::Page] {
                for _ in 0..20 {
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                    draw(window, change, cx).await;
                    let gone = view.read_with(cx, |b, _| b.browsers.is_empty());
                    assert!(!gone, "{change:?} closed the browser");
                }
            }
            view.update(cx, |b, _| b.tab = 0);
            draw(window, Change::Board, cx).await;
            let gone = view.read_with(cx, |b, _| b.browsers.is_empty());
            assert!(gone, "the browser outlived its pane");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// Network-free workload for hosted CI runners without a GPU or a desktop session.
#[test]
#[ignore = "release performance measurements"]
fn measure_core() {
    fn bench(name: &str, mut work: impl FnMut()) {
        work();
        let mut micros = Vec::with_capacity(31);
        for _ in 0..31 {
            let at = Instant::now();
            work();
            micros.push(at.elapsed().as_micros());
        }
        micros.sort_unstable();
        let line = format!("| {name} | {} | {} |", micros[15], micros[29]);
        println!("{line}");
        summary_line(&line);
    }
    let files = V::Array(review(900, 150));
    bench("PR context (150 files)", || {
        let excerpt = std::hint::black_box(compose::context(&files));
        assert!(excerpt.contains("module_149/"));
        assert!(excerpt.chars().count() <= 24000);
    });
    let mut palette = palette::sample(10000);
    bench("Search (10,000 entries)", || {
        assert_eq!(std::hint::black_box(palette.measure_filter()), 10000);
    });
    bench("REST pagination (2,000 rows)", || {
        let mut calls = 0;
        let result = pagination::list("/user/repos", None, |_| {
            calls += 1;
            Ok(if calls <= 20 {
                json!(vec!["org/repo"; 100])
            } else {
                json!([])
            })
        })
        .unwrap();
        assert_eq!(nodes(&result).len(), 2000);
        assert_eq!(calls, 21);
    });
}

/// Runs against a hidden window without network access or saved data.
#[test]
#[ignore = "local performance measurement"]
fn measure_frames() {
    summary_line(
        "### Window draw time (Windows)\n\n| View | Median (µs) | p95 (µs) |\n| --- | ---: | ---: |",
    );
    gpui_platform::application().run(|cx| {
        let size = size(px(1900.), px(1000.));
        let opened = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| board(0, cx)),
        );
        cx.spawn(async move |cx| {
            let handle = opened.await.unwrap();
            let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
            let any: gpui::AnyWindowHandle = handle.into();
            // Hidden windows only get their real size after a resize.
            any.update(cx, |_, window, _| window.resize(size)).unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let viewport = any
                .update(cx, |_, window, _| window.viewport_size())
                .unwrap();
            assert!(viewport.width > px(1000.), "unusable size {viewport:?}");
            measure("empty home", handle, cx).await;
            view.update(cx, |b, _| {
                b.panel = "issue".into();
                b.options_open = true;
                b.choices.names = (0..10000).map(|i| format!("org/repo-{i}")).collect();
            });
            measure("dropdown, 10000 repositories", handle, cx).await;
            view.update(cx, |b, _| {
                b.panel.clear();
                b.options_open = false;
                b.choices = Default::default();
            });
            for items in [30, 80, 300] {
                view.update(cx, |b, _| {
                    b.data = Arc::new(Overview {
                        viewer: json!({"login": "me"}),
                        assigned: (0..items).map(pull).collect(),
                        ..Default::default()
                    })
                });
                measure(&format!("home, {items} items"), handle, cx).await;
            }
            view.update(cx, |b, _| {
                b.chat.sample(17, 300);
                b.tabs.sample("chat:17", None, vec![]);
            });
            measure("chat, 300 messages", handle, cx).await;
            for size in [5, 50] {
                view.update(cx, |b, _| {
                    let text = "Some **bold** words with `code` and a [link](https://example.com).\n\n```rust\nlet value = compute(1);\n```\n\n";
                    b.chat.sample_answer(size as u64, &text.repeat(size * 1024 / text.len()));
                    b.tabs.sample(&format!("chat:{size}"), None, vec![]);
                });
                measure(&format!("running answer, {size} kB"), handle, cx).await;
            }
            for files in [1, 40, 300] {
                view.update(cx, |b, _| {
                    let item = pull(files);
                    let url = text(&item, "url").to_owned();
                    b.tabs.sample(&url, Some(item), review(3000, files));
                });
                measure(&format!("diff, {files} files"), handle, cx).await;
            }
            for size in [5, 50] {
                view.update(cx, |b, _| {
                    let line =
                        "- [ ] Some **bold** text with `code` and a [link](https://example.com)\n";
                    let id = b.notes.sample(&line.repeat(size * 1024 / line.len()));
                    b.tabs.sample(&format!("note:{id}"), None, vec![]);
                });
                measure(&format!("note, {size} kB"), handle, cx).await;
            }
            view.update(cx, |b, _| {
                b.tabs = Default::default();
                for _ in 0..200 {
                    b.notes.sample("Some **bold** text\n\n- [ ] with a task\n- and `code`");
                }
                b.tab = 5;
            });
            measure("notes overview, 200", handle, cx).await;
            view.update(cx, |b, _| {
                b.runs = (0..150).map(run).collect();
                b.tab = 2;
            });
            measure("workflows, 150 runs", handle, cx).await;
            view.update(cx, |b, _| {
                b.tab = 0;
                b.panel = "settings".into();
            });
            measure("settings", handle, cx).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
