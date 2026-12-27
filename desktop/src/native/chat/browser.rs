#[cfg(windows)]
use super::*;

pub(crate) fn http_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

#[cfg(windows)]
pub(crate) use native::Browsers;

#[cfg(windows)]
mod native {
    use super::*;
    use raw_window_handle::{HasWindowHandle, WindowHandle};
    use std::{cell::RefCell, rc::Rc};
    use webview2_com::{
        CapturePreviewCompletedHandler,
        Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
    };
    use windows::Win32::{
        System::Com::{IStream, STREAM_SEEK_END, STREAM_SEEK_SET},
        UI::Shell::SHCreateMemStream,
    };
    use wry::{
        NewWindowResponse, PermissionResponse, Rect, WebContext, WebView, WebViewBuilder,
        WebViewExtWindows,
        dpi::{LogicalPosition, LogicalSize},
    };

    // WebView2 writes just the page viewport to memory, with no desktop or
    // clipboard access. The normal attachment path validates the PNG as well.
    fn read_capture(stream: &IStream) -> Option<Vec<u8>> {
        let mut size = 0;
        let mut read = 0;
        // SAFETY: The completed stream belongs to this callback. Limit the
        // allocation before casting to u32 and check for short reads.
        unsafe {
            stream.Seek(0, STREAM_SEEK_END, Some(&mut size)).ok()?;
            if !(1..=16 * 1024 * 1024).contains(&size) {
                return None;
            }
            stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
            let mut bytes = vec![0u8; size as usize];
            stream
                .Read(bytes.as_mut_ptr().cast(), size as u32, Some(&mut read))
                .ok()
                .ok()?;
            (read == size as u32).then_some(bytes)
        }
    }

    fn capture(view: &WebView) -> Option<async_channel::Receiver<Vec<u8>>> {
        let (tx, rx) = async_channel::bounded(1);
        // SAFETY: Called on WebView2's UI thread. The handler retains its
        // own stream reference until the asynchronous capture is complete.
        let stream = unsafe { SHCreateMemStream(None) }?;
        let output = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            if result.is_ok()
                && let Some(bytes) = read_capture(&output)
            {
                let _ = tx.try_send(bytes);
            }
            Ok(())
        }));
        unsafe {
            let core = view.controller().CoreWebView2().ok()?;
            core.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
            .ok()?;
        }
        Some(rx)
    }

    fn layout(view: &WebView) -> async_channel::Receiver<[u32; 4]> {
        let (tx, rx) = async_channel::bounded(1);
        // Numerical diagnostics only. No DOM text, cookies or input values.
        let _ = view.evaluate_script_with_callback(
            r#"(() => {
              if (!['localhost','127.0.0.1','[::1]'].includes(location.hostname)) return null;
              const doc = document.documentElement;
              const broken = Array.from(document.images).filter(i => i.complete && i.currentSrc && !i.naturalWidth);
              return [innerWidth, innerHeight, Math.max(0, doc.scrollWidth - doc.clientWidth), broken.length];
            })()"#,
            move |raw| {
                if let Ok(metrics) = serde_json::from_str(&raw) {
                    let _ = tx.try_send(metrics);
                }
            },
        );
        rx
    }

    #[derive(Default)]
    pub(crate) struct Browsers(RefCell<HashMap<u64, Rc<RefCell<Host>>>>);

    #[derive(Default)]
    struct Host {
        artifact: bool,
        gate: Option<Rc<RefCell<preview_server::Status>>>,
        navigate: bool,
        requested: String,
        view: Option<WebView>,
        bounds: Option<Bounds<gpui::Pixels>>,
        device_width: Option<f32>,
        active: bool,
        starting: bool,
        hidden: bool,
        navigation: u64,
        failed: bool,
    }

    impl Browsers {
        #[cfg(test)]
        pub(super) fn check_visibility(&self, hidden: bool) -> *const WebView {
            let hosts = self.0.borrow();
            let host = hosts.values().next().unwrap().borrow();
            assert_eq!(host.hidden, hidden);
            // The test inspector starts at x=0. The native window must leave
            // its full-height drag handle uncovered.
            assert!(host.bounds.unwrap().left() >= px(inspector::RESIZE_WIDTH));
            host.view.as_ref().unwrap()
        }

        pub(in crate::chat) fn style_preview(&self, id: u64, css: &str) -> bool {
            let hosts = self.0.borrow();
            let Some(host) = hosts.get(&id) else {
                return false;
            };
            let host = host.borrow();
            let Some(view) = host.view.as_ref() else {
                return false;
            };
            // Only fixed declarations and typed, validated colors and numbers.
            let value = serde_json::to_string(css).unwrap();
            view.evaluate_script(&format!(r#"(()=>{{if(!['localhost','127.0.0.1','[::1]'].includes(location.hostname))return;let s=document.querySelector('style[data-diffy-preview]')||document.createElement('style');s.dataset.diffyPreview='';s.textContent={value};document.head.append(s)}})()"#)).is_ok()
        }
        pub(crate) fn is_empty(&self) -> bool {
            self.0.borrow().is_empty()
        }
        pub(crate) fn begin_frame(&self) {
            for host in self.0.borrow().values() {
                host.borrow_mut().active = false;
            }
        }
        pub(crate) fn end_frame(&self) {
            // A native child window sits above GPUI. Release it whenever its
            // pane leaves the rendered tree, including split tabs.
            self.0.borrow_mut().retain(|_, host| host.borrow().active);
        }
    }

    fn rect(b: Bounds<gpui::Pixels>) -> Rect {
        Rect {
            position: LogicalPosition::new(f64::from(b.left()), f64::from(b.top())).into(),
            size: LogicalSize::new(f64::from(b.size.width), f64::from(b.size.height)).into(),
        }
    }

    impl Host {
        fn load(&self, view: &WebView) -> wry::Result<()> {
            if self.artifact {
                // NavigateToString uses an opaque about:blank document. Disable
                // scripting at the engine level as well as restricting resources.
                view.load_html(&format!(
                    r#"<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; form-action 'none'"><meta http-equiv="x-dns-prefetch-control" content="off">{}"#,
                    self.requested
                ))
            } else {
                view.load_url(&self.requested)
            }
        }

        fn place(
            host: &Rc<RefCell<Self>>,
            bounds: Bounds<gpui::Pixels>,
            device_width: Option<f32>,
            window: &mut Window,
            cx: &mut App,
        ) {
            let mut state = host.borrow_mut();
            if state.failed || (state.bounds == Some(bounds) && state.device_width == device_width)
            {
                return;
            }
            let reset_zoom = state.device_width.is_some();
            state.device_width = device_width;
            state.bounds = Some(bounds);
            if let Some(view) = &state.view {
                let _ = view.set_bounds(rect(bounds));
                if device_width.is_some() || reset_zoom {
                    let _ = view.zoom(
                        device_width.map_or(1., |w| f64::from(bounds.size.width) / f64::from(w)),
                    );
                }
                return;
            }
            if state.starting {
                return;
            }
            state.starting = true;
            let artifact = state.artifact;
            let handle = Window::window_handle(window);
            let weak = Rc::downgrade(host);
            // WebView2 pumps Windows messages during construction. A defer still
            // holds GPUI's App borrow, so build in a separate foreground task
            // with neither the App nor the Host borrowed.
            cx.spawn(async move |cx| {
                let Ok(parent) = handle.update(cx, |_, window, _| {
                    HasWindowHandle::window_handle(window).map(|w| w.as_raw())
                }) else {
                    return;
                };
                let Some(host) = weak.upgrade() else {
                    return;
                };
                let (tx, rx) = async_channel::bounded(1);
                let result = parent.ok().and_then(|raw| {
                    // SAFETY: GPUI just returned this live Win32 HWND on the
                    // owning UI thread. Wry reads it synchronously to create
                    // its child before pumping messages. No handle is retained here.
                    let parent = unsafe { WindowHandle::borrow_raw(raw) };
                    Self::create(&parent, bounds, tx, artifact)
                        .map_err(|err| eprintln!("WebView2 preview failed: {err}"))
                        .ok()
                });
                {
                    let mut state = host.borrow_mut();
                    state.starting = false;
                    if !state.active {
                        return;
                    }
                    if let Some(view) = result {
                        if let Some(latest) = state.bounds {
                            let _ = view.set_bounds(rect(latest));
                            if let Some(w) = state.device_width {
                                let _ = view.zoom(f64::from(latest.size.width) / f64::from(w));
                            }
                        }
                        state.failed = state.load(&view).is_err();
                        if !state.failed {
                            let _ = view.set_visible(!state.hidden);
                            state.view = Some(view);
                        }
                    } else {
                        state.failed = true;
                    }
                }
                drop(host);
                let _ = handle.update(cx, |_, window, _| window.refresh());
                while rx.recv().await.is_ok() {
                    if handle.update(cx, |_, window, _| window.refresh()).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }

        fn create(
            parent: &WindowHandle<'_>,
            bounds: Bounds<gpui::Pixels>,
            tx: async_channel::Sender<()>,
            artifact: bool,
        ) -> wry::Result<WebView> {
            let mut context =
                WebContext::new(dirs::data_local_dir().map(|p| p.join("Diffy/Preview")));
            let builder = WebViewBuilder::new_with_web_context(&mut context);
            let builder = if artifact {
                builder.with_javascript_disabled()
            } else {
                builder
            };
            builder
                .with_visible(false)
                .with_incognito(true)
                .with_focused(false)
                .with_general_autofill_enabled(false)
                .with_bounds(rect(bounds))
                .with_navigation_handler(move |s| {
                    if artifact {
                        s == "about:blank"
                    } else {
                        http_url(&s).is_some()
                    }
                })
                .with_permission_handler(|_| PermissionResponse::Deny)
                .with_download_started_handler(|_, _| false)
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_on_page_load_handler(move |_, _| {
                    let _ = tx.try_send(());
                })
                .build_as_child(parent)
        }
    }

    impl Board {
        fn capture_preview(&mut self, host: &Host, cx: &mut Context<Self>) {
            let error = "Could not capture this preview. Wait for the page to load and try again.";
            let Some(view) = host.view.as_ref() else {
                self.chat_mut().notice = error.into();
                cx.notify();
                return;
            };
            let Some(image) = capture(view) else {
                self.chat_mut().notice = error.into();
                cx.notify();
                return;
            };
            let metrics = view
                .url()
                .ok()
                .filter(|s| preview_server::local(s))
                .map(|_| layout(view));
            let owner = self.chat.file.clone();
            let t = self.conversation();
            let (id, generation) = (t.id, t.generation);
            cx.spawn(async move |this, cx| {
                let bytes = image.recv().await.ok();
                let checks = if let Some(rx) = metrics { rx.recv().await.ok() } else { None };
                let _ = this.update(cx, |b, cx| {
                    let t = b.conversation();
                    if owner != b.chat.file || t.id != id || t.generation != generation {
                        return;
                    }
                    if let Some(png) = bytes {
                        b.attach_files(vec![attachments::Source::Preview(png)], cx);
                        let t = b.chat_mut();
                        if t.notice.is_empty() && let Some([w,h,overflow,broken]) = checks {
                            t.notice = format!("Preview {w} × {h} · Horizontal overflow {overflow} px · Broken images {broken}");
                        }
                    } else {
                        b.chat_mut().notice = error.into();
                    }
                    cx.notify();
                });
            }).detach();
        }

        pub(in crate::chat) fn artifact_html(
            &self,
            t: &Thread,
            source: &str,
            cx: &mut Context<Self>,
        ) -> Div {
            self.web_surface(t, source, true, cx)
        }

        pub(in crate::chat) fn browser_preview(
            &self,
            t: &Thread,
            url: &str,
            cx: &mut Context<Self>,
        ) -> Div {
            self.web_surface(t, url, false, cx)
        }

        fn web_surface(
            &self,
            t: &Thread,
            url: &str,
            artifact: bool,
            cx: &mut Context<Self>,
        ) -> Div {
            let mut body = col().flex_1().min_h_0().min_w_0();
            let hidden = !self.panel.is_empty()
                || self.media.viewer.is_some()
                || self.notifications.open
                || !t.menu.is_empty();
            let host = {
                let mut views = self.browsers.0.borrow_mut();
                let host = views.entry(t.id).or_default();
                // Never reuse the web browser for an untrusted snippet or
                // carry its permissions/navigation history into the preview.
                if host.borrow().artifact != artifact {
                    *host = Rc::new(RefCell::new(Host {
                        artifact,
                        ..Host::default()
                    }));
                }
                host.clone()
            };
            let (address, failed) = {
                use preview_server::Status;
                let mut state = host.borrow_mut();
                state.active = true;
                if state.hidden != hidden {
                    if let Some(view) = &state.view {
                        let _ = view.set_visible(!hidden);
                    }
                    state.hidden = hidden;
                }
                if hidden {
                    return body;
                }
                if state.requested != url || state.navigation != t.inspector.navigation {
                    state.navigation = t.inspector.navigation;
                    state.requested = url.to_owned();
                    state.failed = false;
                    state.gate = if artifact {
                        None
                    } else {
                        self.tabs
                            .preview_servers(t.id)
                            .and_then(|servers| servers.watch(t, url, cx))
                    };
                    state.navigate = true;
                }
                if let Some(gate) = &state.gate {
                    let status = gate.borrow().clone();
                    if !matches!(status, Status::Ready) {
                        if let Some(view) = &state.view {
                            let _ = view.set_visible(false);
                        }
                        let mut panel = col()
                            .p(px(18.))
                            .gap(px(10.))
                            .child(
                                label("Local preview", FG, 14.).font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(label(url.to_owned(), MUTED, 12.).whitespace_normal());
                        match status {
                            Status::Checking => {
                                panel = panel.child(motion::activity("Checking server…"))
                            }
                            Status::Waiting => {
                                panel = panel.child(
                                    label("Waiting for the current agent run…", MUTED, 13.)
                                        .whitespace_normal(),
                                )
                            }
                            Status::Starting => {
                                panel =
                                    panel.child(motion::activity("Agent is starting the server…"))
                            }
                            Status::Failed(reason) => {
                                panel = panel
                                    .child(
                                        label("The local server is unavailable.", FG, 13.)
                                            .whitespace_normal(),
                                    )
                                    .child(label(reason, MUTED, 12.).whitespace_normal())
                                    .child(row().child(button("Retry").id("web-retry").on_click(
                                        cx.listener(|b, _, _, cx| {
                                            let inspector = &mut b.chat_mut().inspector;
                                            inspector.navigation =
                                                inspector.navigation.wrapping_add(1);
                                            cx.notify();
                                        }),
                                    )));
                            }
                            Status::Ready => unreachable!(),
                        }
                        return body.child(panel);
                    }
                }
                if state.navigate {
                    state.navigate = false;
                    if state.view.as_ref().is_none_or(|v| state.load(v).is_err()) {
                        state.view = None;
                        state.bounds = None;
                    } else if let Some(view) = &state.view {
                        let _ = view.set_visible(true);
                    }
                }
                if artifact {
                    (String::new(), state.failed)
                } else {
                    (
                        state
                            .view
                            .as_ref()
                            .and_then(|v| v.url().ok())
                            .and_then(|s| http_url(&s))
                            .unwrap_or_else(|| url.to_owned()),
                        state.failed,
                    )
                }
            };
            if artifact {
                if failed {
                    return body.child(
                        label(
                            "HTML preview unavailable. Choose Edit to view the source.",
                            MUTED,
                            13.,
                        )
                        .whitespace_normal()
                        .p(px(12.)),
                    );
                }
                return body
                    .child(
                        label(
                            "Static preview · Scripts and external resources disabled",
                            MUTED,
                            11.,
                        )
                        .whitespace_normal()
                        .p(px(8.)),
                    )
                    .child(surface(host, None));
            }
            let mut bar = row()
                .flex_none()
                .min_w_0()
                .gap(px(3.))
                .p(px(6.))
                .border_b_1()
                .border_color(rgb(LINE));
            for (id, glyph, tip) in [
                ("web-back", "arrow-left", "Back"),
                ("web-forward", "arrow-right", "Forward"),
                ("web-reload", "refresh", "Reload"),
            ] {
                let target = host.clone();
                bar = bar.child(
                    ghost()
                        .id(id)
                        .size(px(26.))
                        .px_0()
                        .justify_center()
                        .child(icon(glyph, MUTED))
                        .side_tip(id, self, cx, move || tooltip_label(tip, FG))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut state = target.borrow_mut();
                            if let Some(view) = &state.view {
                                let _ = match id {
                                    "web-back" => view.go_back(),
                                    "web-forward" => view.go_forward(),
                                    _ if view.url().is_ok_and(|s| s == state.requested)
                                        && preview_server::local(&state.requested) =>
                                    {
                                        state.requested.clear();
                                        Ok(())
                                    }
                                    _ => view.reload(),
                                };
                            } else {
                                state.failed = false;
                                state.bounds = None;
                            }
                            cx.notify();
                        })),
                );
            }
            let external = address.clone();
            let target = host.clone();
            bar = bar
                .child(label(address, MUTED, 12.).flex_1().min_w_0().truncate())
                .child(
                    ghost()
                        .id("web-capture")
                        .px(px(5.))
                        .child("Capture")
                        .side_tip("web-capture", self, cx, || {
                            tooltip_label("Attach a screenshot of the visible page", FG)
                        })
                        .on_click(
                            cx.listener(move |b, _, _, cx| b.capture_preview(&target.borrow(), cx)),
                        ),
                )
                .child(
                    ghost()
                        .id("web-external")
                        .size(px(26.))
                        .px_0()
                        .justify_center()
                        .child(icon("open-external", MUTED))
                        .side_tip("web-external", self, cx, || {
                            tooltip_label("Open in browser", FG)
                        })
                        .on_click(move |_, _, cx| cx.open_url(&external)),
                );
            body = body.child(bar);
            if failed {
                return body.child(label("Could not start Microsoft Edge WebView2. Reload or open the page in your browser.",MUTED,13.).whitespace_normal().p(px(16.)));
            }
            let device_width = t.inspector.device_width;
            if device_width.is_some() {
                body = body.child(components::device_buttons(
                    url,
                    "preview-devices",
                    device_width,
                    cx,
                ));
            }
            body.child(surface(host, device_width))
        }
    }

    fn surface(host: Rc<RefCell<Host>>, device_width: Option<f32>) -> impl IntoElement + use<> {
        gpui::canvas(
            move |bounds, window, cx| {
                // WebView2 does not inherit the sliding panel's GPUI clip.
                let bounds = bounds.intersect(&window.content_mask().bounds);
                if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                    return;
                }
                let host = Rc::downgrade(&host);
                window.defer(cx, move |window, cx| {
                    if let Some(host) = host.upgrade() {
                        Host::place(&host, bounds, device_width, window, cx);
                    }
                });
            },
            |_, _, _, _| {},
        )
        .flex_1()
        // WebView2 is a native child and intercepts all pointer input
        // within its bounds, even over GPUI's absolute resize handle.
        .ml(px(inspector::RESIZE_WIDTH))
        .min_h_0()
    }
}

#[test]
fn rejects_unsupported_browser_urls() {
    for href in [
        "javascript:alert(1)",
        "file:///etc/hosts",
        "data:text/html,test",
        "https://user@example.com",
    ] {
        assert!(http_url(href).is_none());
    }
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "requires a Windows desktop and the WebView2 runtime"]
fn embedded_browser_runs_local_app() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    server.set_nonblocking(true).unwrap();
    let proof = std::thread::spawn(move || {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            let Ok((mut stream, _)) = server.accept() else {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut buf = [0; 1024];
            let n = stream.read(&mut buf).unwrap_or_default();
            if n == 0 {
                continue;
            }
            let _=stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/html\r\n\r\n<script>fetch('/ready')</script>");
            if buf[..n].starts_with(b"GET /ready ") {
                return true;
            }
        }
        false
    });
    let done = Arc::new(AtomicBool::new(false));
    let finished = done.clone();
    struct Sample(gpui::Entity<Board>, String);
    impl Render for Sample {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |b, cx| {
                b.browsers.begin_frame();
                let panel = b.chat_inspector(1100., window, cx);
                b.browsers.end_frame();
                col()
                    .w(px(850.))
                    .h(px(620.))
                    .child(markdown::selectable(b, "chat-test", &self.1, None, cx))
                    .children(panel)
            })
        }
    }
    gpui_platform::application().run(move |cx| {
        let board=cx.new(|_|{
            let mut board=Board::default();
            let text=format!("```diffy\n{{\"id\":\"site\",\"title\":\"App\",\"target\":\"preview\"}}\n{{\"type\":\"web\",\"url\":\"{url}\"}}\n```");
            board.chat_mut().prompt=text;
            board
        });
        let link=format!("[**Preview öffnen**]({url}next)");
        let sample=Sample(board.clone(),link);
        // Simulate chat deltas arriving while WebView2 starts its event loop.
        let live = board.clone();
        cx.spawn(async move |cx| {
            for _ in 0..150 {
                cx.background_executor().timer(Duration::from_millis(4)).await;
                live.update(cx, |_, cx| cx.notify());
            }
        }).detach();
        let opened = cx.open_window(WindowOptions{show:true,focus:false,window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None,size(px(850.),px(620.)),cx))),..Default::default()},move |_,cx|cx.new(|_|sample));
        cx.spawn(async move |cx| {
            let handle:gpui::AnyWindowHandle = opened.await.unwrap().into();
            cx.background_executor().timer(Duration::from_millis(100)).await;
            board.update(cx,|b,_| {
                let t=b.chat_mut();
                t.inspector.update_components(&t.prompt,false);
            });
            handle.update(cx,|_,window,_|window.refresh()).unwrap();
            let loaded=cx.background_executor().spawn(async move {proof.join().unwrap()}).await;
            handle.update(cx,|_,window,cx|{
                use gpui::{MouseButton,MouseDownEvent,MouseUpEvent,PlatformInput};
                let view = board.read(cx).browsers.check_visibility(false);
                for menu in ["model", ""] {
                    board.update(cx, |b,_| b.chat_mut().menu=menu);
                    let _ = window.draw(cx);
                    assert_eq!(board.read(cx).browsers.check_visibility(!menu.is_empty()),view);
                }
                let position=gpui::point(px(12.),px(10.));
                window.dispatch_event(PlatformInput::MouseMove(gpui::MouseMoveEvent{position,pressed_button:None,modifiers:Default::default()}),cx);
                let _ = window.draw(cx);
                window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent{position,button:MouseButton::Left,first_mouse:false,click_count:1,modifiers:Default::default()}),cx);
                let _ = window.draw(cx);
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent{position,button:MouseButton::Left,click_count:1,modifiers:Default::default()}),cx);
                let clicked=board.read(cx).conversation().inspector.url.as_deref().is_some_and(|s|s.ends_with("/next"));
                eprintln!("Browser loaded: {loaded}, link clicked: {clicked}");
                finished.store(loaded && clicked,Ordering::Relaxed);
            }).unwrap();
            cx.update(|cx|cx.quit());
        }).detach();
    });
    assert!(done.load(Ordering::Relaxed));
}
