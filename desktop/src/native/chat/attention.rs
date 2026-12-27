use super::*;

pub(super) struct InputNeeded(pub u64);
impl gpui::EventEmitter<InputNeeded> for Board {}

impl Thread {
    pub(super) fn new_permission(&self, next: &ai::chat_cli::Progress) -> bool {
        next.permission.as_ref().is_some_and(|request| {
            self.partial
                .permission
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old, request))
                && self
                    .cancel
                    .as_ref()
                    .is_some_and(|c| !c.load(Ordering::Relaxed))
        })
    }

    pub(super) fn waiting(&self) -> bool {
        self.pending_input
            || (self.partial.permission.is_some()
                && self
                    .cancel
                    .as_ref()
                    .is_some_and(|c| !c.load(Ordering::Relaxed)))
    }
}

impl Board {
    pub(crate) fn watch_chat_input(&mut self, window: &Window, cx: &mut Context<Self>) {
        cx.subscribe_in(
            &cx.entity(),
            window,
            |b, _, &InputNeeded(id), window, cx| {
                if !b.chat.get(id).is_some_and(Thread::waiting) {
                    return;
                }
                b.pulse.agent(id, true);
                b.notify_chat(id, toasts::Kind::Decision);
                if b.preferences.sounds.contains("agent-ask") {
                    notifications::cue("agent-ask")
                }
                #[cfg(any(windows, target_os = "macos"))]
                let hidden = std::mem::take(&mut b.backgrounded);
                #[cfg(not(any(windows, target_os = "macos")))]
                let hidden = false;
                if hidden || !window.is_window_active() {
                    // Keep dialogs and any other outstanding approval intact.
                    if b.panel.is_empty()
                        && !b.conversation().waiting()
                        && b.tabs.chat_id() != Some(id)
                    {
                        b.open_chat(id, TabMode::Foreground, cx);
                    }
                    #[cfg(windows)]
                    if hidden {
                        background::win::show(window, true);
                    }
                    #[cfg(not(windows))]
                    window.request_attention();
                    cx.activate(true);
                    window.activate_window();

                    #[cfg(windows)]
                    {
                        // ShowWindowAsync and activation run after this callback. Flash the
                        // restored taskbar button even when Windows refuses foreground focus.
                        let timer = cx
                            .background_executor()
                            .timer(std::time::Duration::from_millis(180));
                        cx.spawn_in(window, async move |this, cx| {
                            timer.await;
                            let _ =
                                this.update_in(cx, |_, window, _| background::win::flash(window));
                        })
                        .detach();
                    }
                }
                if b.tabs.chat_id() == Some(id) && b.panel.is_empty() {
                    b.scroll_chat_end();
                    cx.on_next_frame(window, move |b, _, _| {
                        if b.tabs.chat_id() == Some(id) {
                            b.scroll_chat_end();
                        }
                    });
                }
                cx.notify();
            },
        )
        .detach();
    }

    // When already working in Diffy, offer a shortcut instead of moving keyboard focus.
    pub(crate) fn input_alert(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.panel.is_empty() {
            return None;
        }
        let t = self
            .chat
            .store
            .threads
            .iter()
            .find(|t| self.tabs.chat_id() != Some(t.id) && t.waiting())?;
        let id = t.id;
        let action = if t
            .partial
            .permission
            .as_ref()
            .is_some_and(|request| request.question().is_none())
        {
            "Permission needed"
        } else {
            "Reply needed"
        };
        Some(
            div().absolute().top(px(54.)).right(px(24.)).child(
                button_base()
                    .id("waiting-chat")
                    .bg(rgb(BG))
                    .shadow_md()
                    .border_1()
                    .border_color(rgb(GOLD))
                    .hover(|s| s.bg(rgb(HOVER)))
                    .child(label(action, GOLD, 13.))
                    .child(label(t.title.clone(), FG, 13.).max_w(px(210.)).truncate())
                    .on_middle(cx, move |b, cx| b.open_chat(id, TabMode::Background, cx))
                    .on_click(cx.listener(move |b, _, window, cx| {
                        b.open_chat(id, TabMode::Foreground, cx);
                        cx.on_next_frame(window, move |b, _, _| {
                            if b.tabs.chat_id() == Some(id) {
                                b.scroll_chat_end();
                            }
                        });
                    })),
            ),
        )
    }
}

#[test]
fn only_current_decision_widgets_request_attention() {
    fn card(widget: &str) -> String {
        format!("~~~diffy\n{{\"id\":\"q\",\"title\":\"Next\"}}\n{widget}\n~~~")
    }
    let ask = card(r#"{"type":"ask","text":"Which?","options":["A","B"]}"#);
    let nested = card(r#"{"type":"columns","children":[{"type":"approval","text":"Run?"}]}"#);
    let optional = card(r#"{"type":"actions","text":"Next","items":["Review","Test"]}"#);
    for text in [&ask, &nested] {
        assert!(components::Document::parse(text, false).requests_input());
    }
    for text in [
        format!("{ask}\n\n{optional}"),
        optional,
        "Done. Anything else?".into(),
    ] {
        assert!(!components::Document::parse(&text, false).requests_input());
    }
}
