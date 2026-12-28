use super::*;
impl Board {
    pub(crate) fn tab_key(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        let cmd = k.modifiers.control || k.modifiers.platform;
        let tabs = &mut self.tabs;
        if tabs.pages.is_empty() {
            return false;
        }
        match k.key.as_str() {
            "w" if cmd && tabs.active.is_some() && tabs.chat_id().is_none() => {
                tabs.close(tabs.active.unwrap())
            }
            "tab" if cmd => {
                let ids: Vec<_> = tabs.strip_pages().map(|p| p.id).collect();
                let len = ids.len();
                if len == 0 {
                    return false;
                }
                let i = ids.iter().position(|id| Some(*id) == tabs.active);
                let next = if k.modifiers.shift {
                    (i.unwrap_or(0) + len - 1) % len
                } else {
                    i.map_or(0, |i| (i + 1) % len)
                };
                tabs.visit(Some(ids[next]));
            }
            "left" | "right" if k.modifiers.alt => tabs.navigate(k.key == "right"),
            "r" if tabs.active.is_some() => self.reload_page(cx),
            "escape" if tabs.active.is_some() && tabs.review().selected.is_none() => {
                tabs.navigate(false)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    pub(crate) fn tab_header(&self, header: Div, cx: &mut Context<Self>) -> Div {
        if self.tabs.strip_pages().next().is_none() || !self.panel.is_empty() {
            return header;
        }
        header
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|b, e: &gpui::MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    b.tabs.menu_tab = None;
                    b.tabs.menu_position = Some(e.position);
                    cx.notify();
                }),
            )
            .when_some(self.tabs.menu_position, |el, position| {
                let menu = context_list("tab-actions")
                    .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                        b.tabs.menu_position = None;
                        cx.notify();
                    }))
                    .when_some(self.tabs.menu_tab, |menu, id| {
                        menu.child(
                            context_option("close-tab-here", "close", "Close tab").on_click(
                                cx.listener(move |b, _, _, cx| {
                                    cx.stop_propagation();
                                    b.tabs.close(id);
                                    cx.notify();
                                }),
                            ),
                        )
                        .when(
                            self.tabs.strip_pages().count() > 1,
                            |menu| {
                                menu.child(
                                    context_option("close-other-tabs", "close", "Close other tabs")
                                        .on_click(cx.listener(move |b, _, _, cx| {
                                            cx.stop_propagation();
                                            b.tabs.close_except(Some(id));
                                            cx.notify();
                                        })),
                                )
                            },
                        )
                    })
                    .child(
                        context_option("close-all-tabs", "close", "Close all tabs").on_click(
                            cx.listener(|b, _, _, cx| {
                                cx.stop_propagation();
                                b.tabs.close_all();
                                cx.notify();
                            }),
                        ),
                    );
                el.child(context_popup(position, menu))
            })
    }

    pub(crate) fn tab_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let viewport = f32::from(window.viewport_size().width);
        let now = std::time::Instant::now();
        let hovered = self
            .tip_hover
            .as_ref()
            .and_then(|(key, _)| key.strip_prefix("peek-")?.parse().ok());
        let positions = self.tabs.positions(hovered, window, cx);
        let n = self.tabs.strip_pages().count() as f32;
        // Interpolate the slot count so existing tabs resize smoothly even at full width.
        let count = self
            .tabs
            .count
            .get_or_insert_with(|| Slide::at(n, now))
            .progress(n, now, motion::FOLD_MS, window, cx);
        let exit = self.tabs.exiting.as_ref().map_or(1., |(_, _, start)| {
            (now.duration_since(*start).as_secs_f32() * 1000. / motion::FOLD_MS as f32).min(1.)
        });
        if cx.reduce_motion() || exit >= 1. {
            self.tabs.exiting = None;
        } else {
            window.request_animation_frame();
        }
        let tabs = &self.tabs;
        if n == 0. && tabs.exiting.is_none() {
            return None;
        }
        #[cfg(windows)]
        let viewport = strip_width(viewport, count);
        let mut bar = row()
            .w(px(viewport))
            .h(px(TAB_BAR_HEIGHT))
            // Balance the inset above the main panel when centering the tabs.
            .when(cfg!(windows), |bar| bar.pt(px(CONTENT_INSET)))
            .flex_none()
            .px(px(8.))
            .gap(px(3.))
            .bg(rgb(SURFACE));
        for (forward, name, disabled) in [
            (false, "left", tabs.back.is_empty()),
            (true, "right", tabs.forward.is_empty()),
        ] {
            bar = bar.child(
                ghost()
                    .px_0()
                    .w(px(25.))
                    .id(name)
                    .child(icon(name, MUTED))
                    .when(disabled, |el| el.opacity(0.35).cursor_default())
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.tabs.navigate(forward);
                        cx.notify()
                    })),
            );
        }
        let (width, gap) = tab_geometry(viewport, count);
        let mut list = row()
            .flex_1()
            .min_w_0()
            .gap(px(gap))
            .id("tabs")
            .relative()
            .h(px(30.))
            .overflow_hidden()
            .on_drag_move(
                cx.listener(move |b, event: &gpui::DragMoveEvent<TabDrag>, _, cx| {
                    if event.bounds.contains(&event.event.position) {
                        let x = f32::from(event.event.position.x - event.bounds.origin.x);
                        b.tabs.preview(event.drag(cx).id, x, width, gap);
                    } else {
                        b.tabs.drag = None
                    }
                    cx.notify();
                }),
            )
            .on_drop(cx.listener(|b, drag: &TabDrag, _, cx| {
                b.tabs.drop_tab(drag.id);
                cx.notify()
            }));
        // Only retain a paint-only label during exit. The page and its handlers
        // are removed immediately, including when a background tab is closed.
        if let Some((index, title, _)) = &tabs.exiting {
            list = list.child(
                row()
                    .absolute()
                    .left(px(*index as f32 * (width + gap)))
                    .top(px(6. * exit))
                    .h(px(30.))
                    .w(px(width * (1. - exit)))
                    .overflow_hidden()
                    .rounded(px(7.))
                    .bg(rgb(ACTIVE))
                    .opacity((1. - exit).powi(2))
                    .child(label(title.clone(), MUTED, 13.).ml(px(8.)).truncate()),
            );
        }
        // A pair shares one frame but occupies two slots for drag hit testing.
        let mut group = None;
        for (index, page) in tabs.strip_pages().enumerate() {
            let id = page.id;
            let frame = &positions[&id];
            let shift = (frame.position - index as f32) * (width + gap);
            let highlighted = tabs.drag.as_ref().is_some_and(|drag| drag.highlights(id));
            let pair = tabs.pair(id);
            let mixed = pair.is_some() && tabs.strip_pair(id).is_none();
            let paired = pair.is_some();
            let span = if mixed { width } else { width * 2. + gap };
            let button = (span * 0.22).min(22.);
            let width = if paired {
                ((span - 2. * button - 7.) / if mixed { 1. } else { 2. }).max(0.)
            } else {
                width
            };
            let active = tabs.active == Some(id);
            let (glyph, tint) = if page.target.note_id().is_some() {
                ("note", self.accent.light)
            } else if page.review.is_some() {
                ("review-tab", self.accent.light)
            } else {
                page.target.symbol()
            };
            let title = page.tab_label();
            let compact = width < 112.;
            let source = tabs.group_source(id);
            let show_close = width >= 86. || (active && width >= 50.);
            let show_title = width >= 64. && (!show_close || width >= 86.);
            let working = page
                .target
                .changes_id()
                .is_some_and(|id| self.chat.working(id));
            let done = page
                .target
                .changes_id()
                .is_some_and(|id| self.chat.completed.contains(&id));
            let item = row()
                .id(("tab", id))
                .side_tip(format!("peek-{id}"), self, cx, || {
                    let mut tip = tooltip_panel()
                        .w(px(298.))
                        .gap(px(5.))
                        .child(label(page.title(), FG, 13.).truncate());
                    if let Some(thread) = page.target.changes_id() {
                        tip = tip.child(self.chat.peek(thread))
                    } else if let Some(v) = page.value.as_ref().filter(|v| pr(v)) {
                        let checks = text(
                            &v["commits"]["nodes"][0]["commit"]["statusCheckRollup"],
                            "state",
                        );
                        for (name, value) in [
                            ("Checks", checks),
                            ("Review", text(v, "reviewDecision")),
                            ("Merge", text(v, "mergeStateStatus")),
                        ] {
                            tip = tip.child(label(
                                format!("{name} · {}", if value.is_empty() { "—" } else { value }),
                                MUTED,
                                12.,
                            ))
                        }
                    } else if let Some(id) = page.target.note_id()
                        && let Some((_, _, s)) = self.notes.searchable().find(|(n, _, _)| *n == id)
                    {
                        tip = tip.child(
                            label(s.chars().take(120).collect::<String>(), MUTED, 12.)
                                .whitespace_normal(),
                        )
                    }
                    tip
                })
                .on_drag(
                    TabDrag {
                        id,
                        title: title.clone(),
                        owner: cx.weak_entity(),
                    },
                    |drag, _, _, cx| cx.new(|_| drag.clone()),
                )
                .h(px(if paired { 26. } else { 30. }))
                .w(px(width))
                .when(!paired, |el| el.flex_none())
                .min_w_0()
                .overflow_hidden()
                .px(px(if width < 50. {
                    0.
                } else if compact {
                    3.
                } else {
                    6.
                }))
                .gap(px(if compact { 3. } else { 6. }))
                .justify_center()
                .rounded(px(7.))
                .bg(motion::blend(
                    if active { ACTIVE } else { SURFACE },
                    if active { ACTIVE } else { HOVER },
                    frame.hover,
                ))
                .opacity(frame.appear)
                .top(px(6. * (1. - frame.appear)))
                .when(!paired && width >= 6., |el| {
                    el.border_1().border_color(motion::blend(
                        if active { LINE } else { SURFACE },
                        CONTROL_LINE,
                        frame.hover,
                    ))
                })
                .cursor_pointer()
                .relative()
                .when(!paired, |el| el.left(px(shift)))
                .when(paired, |el| {
                    el.rounded(px(5.)).bg(motion::blend(
                        if active { self.accent.dark } else { BG },
                        HOVER,
                        frame.hover,
                    ))
                })
                .when(!paired && highlighted, |el| {
                    el.border_color(rgb(self.accent.light))
                        .bg(rgb(self.accent.dark))
                        .hover(|s| s.border_color(rgb(self.accent.light)))
                })
                .when(
                    highlighted && tabs.drag.as_ref().is_some_and(Preview::grouping),
                    |el| el.border_2(),
                )
                .when_some(
                    page.target.changes_id().and_then(|id| {
                        self.chat
                            .tab_progress(id, width, self.accent, cx.reduce_motion())
                    }),
                    |el, bar| el.child(bar),
                )
                .when(!working && active && width >= 32. && !highlighted, |el| {
                    el.child(motion::tab_light(
                        id,
                        (width * 0.46).min(68.),
                        self.accent.light,
                    ))
                })
                .when(done && width >= 18., |el| {
                    el.child(
                        dot(0x54a7ff)
                            .absolute()
                            .top(px(2.))
                            .right(px(2.))
                            .size(px(7.)),
                    )
                })
                .when(width >= 18., |el| {
                    if working && !show_title {
                        el.child(Refresh::loading(16.))
                    } else {
                        el.child(icon(glyph, tint).size(px(14.)))
                    }
                })
                .when(width < 18., |el| {
                    el.bg(rgb(if working {
                        self.accent.light
                    } else if done {
                        0x54a7ff
                    } else if active {
                        self.accent.light
                    } else {
                        CONTROL_LINE
                    }))
                })
                .when(show_title, |el| {
                    if working {
                        let available = (width - if show_close { 58. } else { 30. }).max(14.);
                        let mut short = title
                            .chars()
                            .take((available / 7.) as usize)
                            .collect::<String>();
                        if short.len() < title.len() {
                            short.pop();
                            short.push('…');
                        }
                        el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(motion::activity(&short)),
                        )
                    } else {
                        el.child(
                            label(title, if active { FG } else { MUTED }, 13.)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                    }
                })
                .when(show_close, |el| {
                    el.child(
                        dismiss()
                            .size(px(20.))
                            .opacity(if active { 1. } else { frame.hover })
                            .focus_visible(|s| s.opacity(1.))
                            .id(("close-tab", id))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                cx.stop_propagation();
                                b.tabs.close(id);
                                cx.notify()
                            })),
                    )
                })
                .on_mouse_up(
                    gpui::MouseButton::Right,
                    cx.listener(move |b, e: &gpui::MouseUpEvent, _, cx| {
                        cx.stop_propagation();
                        b.hover_tip(&format!("peek-{id}"), false, cx);
                        b.tabs.menu_tab = Some(id);
                        b.tabs.menu_position = Some(e.position);
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    gpui::MouseButton::Middle,
                    cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        b.tabs.close(id);
                        cx.notify()
                    }),
                )
                .on_click(cx.listener(move |b, event: &gpui::ClickEvent, _, cx| {
                    if let Some(from) =
                        source.filter(|_| event.modifiers().control || event.modifiers().platform)
                    {
                        b.tabs.join(from, id);
                    } else {
                        b.tabs.visit(Some(id));
                    }
                    cx.notify()
                }));
            match pair {
                None => list = list.child(item),
                Some(_) if mixed => {
                    list = list.child(
                        row()
                            .relative()
                            .left(px(shift))
                            .w(px(span))
                            .h(px(30.))
                            .flex_none()
                            .overflow_hidden()
                            .rounded(px(7.))
                            .border_1()
                            .p(px(1.))
                            .border_color(rgb(if tabs.split() == pair {
                                self.accent.light
                            } else {
                                CONTROL_LINE
                            }))
                            .bg(rgb(BG))
                            .child(item)
                            .child(self.pair_actions(id, button, cx)),
                    );
                }
                Some([first, _]) if first == id => {
                    let focused = tabs.split() == pair;
                    group = Some(
                        row()
                            .relative()
                            .left(px(shift))
                            .w(px(span))
                            .h(px(30.))
                            .flex_none()
                            .overflow_hidden()
                            .rounded(px(7.))
                            .border_1()
                            .p(px(1.))
                            .border_color(rgb(if focused || highlighted {
                                self.accent.light
                            } else {
                                CONTROL_LINE
                            }))
                            .bg(rgb(BG))
                            .child(item)
                            .child(div().w(px(1.)).h(px(15.)).bg(rgb(CONTROL_LINE))),
                    );
                }
                Some([first, _]) => {
                    if let Some(frame) = group.take() {
                        list = list.child(
                            frame
                                .child(item)
                                .child(self.pair_actions(first, button, cx)),
                        );
                    }
                }
            }
        }
        let bar = bar.child(list);
        #[cfg(not(windows))]
        let bar = self.tab_header(bar, cx);
        Some(bar)
    }
}
