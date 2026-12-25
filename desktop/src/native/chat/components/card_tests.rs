use super::*;

fn parse(item: &str) -> Option<Page> {
    Page::decode(
        &format!("{{\"id\":\"demo\",\"title\":\"Demo\"}}\n{item}"),
        false,
    )
}

#[test]
fn rejects_broken_cards_and_unsafe_resources() {
    for item in [
        r##"{"type":"palette","colors":["#ghi000"]}"##,
        r##"{"type":"controls","radius":33,"spacing":0,"color":"#000000","dark":true}"##,
        r#"{"type":"form","fields":[]}"#,
        r#"{"type":"architecture","items":[{"label":"A","detail":"x","links":[1]}]}"#,
        r#"{"type":"codeexplorer","items":[{"label":"A","detail":"x","path":"../file","line":1}]}"#,
        r#"{"type":"database","tables":[]}"#,
        r#"{"type":"datagrid","columns":["x"],"rows":[[1,2]]}"#,
        r#"{"type":"api","method":"GET","url":"https://a:b@example.org"}"#,
        r#"{"type":"package","name":"x","manager":"shell","version":"2","description":"x","license":"MIT"}"#,
        r#"{"type":"filetree","items":[{"path":"../main.rs"}]}"#,
        r#"{"type":"graph","labels":["a","b"],"series":[{"label":"x","values":[1]}]}"#,
        r#"{"type":"graph","kind":"pie","labels":["a","b"],"series":[{"label":"x","values":[-1,2]}]}"#,
        r#"{"type":"graph","kind":"donut","labels":["a","b"],"series":[{"label":"x","values":[0,0]}]}"#,
        r#"{"type":"image","path":"../secret.png"}"#,
        r#"{"type":"image","path":"https://example.org/a.png"}"#,
        r#"{"type":"image","path":"a.svg"}"#,
        r#"{"type":"devicepreview","url":"file:///home"}"#,
        r#"{"type":"issue","repo":"../x","number":1,"title":"Title","state":"open"}"#,
        r#"{"type":"progress","label":"Build","value":2,"total":1}"#,
        r#"{"type":"checklist","text":"Pick","items":["A"],"checked":[1]}"#,
        r#"{"type":"sequence","actors":["A","B"],"items":[{"from":0,"to":2,"label":"ping"}]}"#,
        r#"{"type":"gitgraph","items":[{"hash":"abcd","label":"Root","branch":"dev","parents":["abcd"]}]}"#,
        r#"{"type":"accordion","items":[{"label":"Blank","children":[]}]}"#,
    ] {
        assert!(parse(item).is_none(), "{item}");
    }
}

fn examples() -> Vec<String> {
    let mut items: Vec<_> = GUIDE
        .lines()
        .filter(|l| l.starts_with("{\"type\""))
        .map(str::to_owned)
        .collect();
    for kind in [
        "line",
        "bar",
        "stacked",
        "scatter",
        "pie",
        "donut",
        "heatmap",
        "step",
        "waterfall",
    ] {
        items.push(json!({"type":"graph","kind":kind,"labels":["A","B","C"],"series":[{"label":"Values","values":[4,0,9]}]}).to_string());
    }
    items
}
#[test]
fn examples_stream_before_the_next_object_is_complete() {
    for example in examples() {
        let s = format!("{{\"id\":\"a\",\"title\":\"Live\"}}\n{example}\n{{\"type\":");
        let p = Page::decode(&s, true).unwrap();
        assert!(p.incomplete && p.parts.len() == 1);
        assert!(Page::decode(&s, false).is_none());
    }
}

#[test]
#[ignore = "requires a desktop graphics session"]
fn render_card_catalog() {
    struct Sample(gpui::Entity<Board>, Page);
    impl Render for Sample {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            col()
                .w(px(380.))
                .h(px(640.))
                .line_height(px(20.))
                .child(self.0.update(cx, |b, cx| self.1.render(b, "catalog", cx)))
        }
    }
    let done = Arc::new(AtomicBool::new(false));
    let finished = done.clone();
    gpui_platform::application().run(move |cx| {
        let board = cx.new(|_| Board::default());
        let sample = Sample(
            board.clone(),
            parse(r#"{"type":"progress","label":"Start","value":1,"total":1}"#).unwrap(),
        );
        let opened = cx.open_window(
            WindowOptions {
                show: true,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(380.), px(640.)),
                    cx,
                ))),
                ..Default::default()
            },
            move |_, cx| cx.new(|_| sample),
        );
        cx.spawn(async move |cx| {
            let handle = opened.await.unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
            let mut ok = true;
            for item in examples() {
                handle
                    .update(cx, |view, window, cx| {
                        view.1 = parse(&item).unwrap();
                        window.refresh();
                        cx.notify();
                    })
                    .unwrap();
                let any: gpui::AnyWindowHandle = handle.into();
                any.update(cx, |_, window, cx| {
                    use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
                    let _ = window.draw(cx);
                    let data: Value = serde_json::from_str(&item).unwrap();
                    let kind = data["type"].as_str().unwrap();
                    if !matches!(kind, "approval" | "multiselect" | "graph") {
                        return;
                    }
                    if matches!(data["kind"].as_str(), Some("pie" | "donut")) {
                        return;
                    }
                    let position = if kind == "graph" {
                        gpui::point(px(150.), px(160.))
                    } else {
                        gpui::point(px(44.), px(95.))
                    };
                    window.dispatch_event(
                        PlatformInput::MouseMove(gpui::MouseMoveEvent {
                            position,
                            pressed_button: None,
                            modifiers: Default::default(),
                        }),
                        cx,
                    );
                    let _ = window.draw(cx);
                    if kind == "graph" {
                        let cursor = &board.read(cx).conversation().inspector.graph_cursor;
                        eprintln!("{} {cursor:?}", data["kind"]);
                        ok &= cursor.is_some();
                        return;
                    }
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            position,
                            button: MouseButton::Left,
                            first_mouse: false,
                            click_count: 1,
                            modifiers: Default::default(),
                        }),
                        cx,
                    );
                    let _ = window.draw(cx);
                    window.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            position,
                            button: MouseButton::Left,
                            click_count: 1,
                            modifiers: Default::default(),
                        }),
                        cx,
                    );
                    let t = board.read(cx).conversation();
                    if kind == "approval" {
                        eprintln!("draft {:?}", t.prompt);
                        ok &= t.prompt == "Approved — Run the migration?" && t.turns.is_empty();
                    } else {
                        eprintln!("checks {:?}", t.inspector.selections);
                        ok &= t.inspector.selections.values().any(|set| set.contains(&0));
                    }
                })
                .unwrap();
            }
            finished.store(ok, Ordering::Relaxed);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.load(Ordering::Relaxed));
}
