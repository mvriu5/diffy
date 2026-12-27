use super::*;

fn prompt_bubble_text(key: &str, text: &str) -> Div {
    let (ranges, urls): (Vec<_>, Vec<_>) = notes::live::prompt_links(text).unzip();
    if urls.is_empty() {
        return label(text.to_owned(), FG, 14.).whitespace_normal();
    }
    let styled = gpui::StyledText::new(text.to_owned()).with_highlights(
        ranges.iter().cloned().map(|range| {
            (
                range,
                gpui::HighlightStyle {
                    color: Some(rgb(0x79b8ff).into()),
                    ..Default::default()
                },
            )
        }),
    );
    div()
        .text_color(rgb(FG))
        .text_size(px(14.))
        .whitespace_normal()
        .child(
            gpui::InteractiveText::new(gpui::SharedString::from(format!("links-{key}")), styled)
                .on_click(ranges, move |which, _, cx| cx.open_url(&urls[which])),
        )
}
// Stored transcripts and incoming CLI events use the same activity keys.
pub(super) fn activity_label(step: &str) -> &str {
    match step {
        "Bereite Anfrage vor" => "Preparing request",
        "Denke nach" => "Thinking",
        "Komprimiere Kontext" => "Compacting context",
        "Suche im Web" => "Searching the web",
        "Erstelle Plan" => "Planning",
        "Lese Datei" => "Reading file",
        "Durchsuche Dateien" => "Searching files",
        "Bearbeite Dateien" => "Editing files",
        ai::chat_cli::COMMAND => "Running command",
        "Verwende Werkzeug" => "Using tool",
        other => other,
    }
}

fn muted(s: impl Into<gpui::SharedString>) -> Div {
    label(s, MUTED, 13.).whitespace_normal()
}
#[derive(Debug, PartialEq)]
enum Entry {
    Text(std::ops::Range<usize>),
    Activity(std::ops::Range<usize>),
    Message(usize),
}

fn timeline(text: &str, steps: &[(usize, String)], messages: &[Turn]) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut start = 0;
    let mut first = 0;
    for i in 0..=messages.len() {
        let (end, limit) = messages
            .get(i)
            .and_then(|m| m.sent_at)
            .unwrap_or((text.len(), steps.len()));
        let end = text.floor_char_boundary(end.min(text.len())).max(start);
        let limit = limit.min(steps.len()).max(first);
        while first < limit && steps[first].0 <= end {
            let offset = steps[first].0;
            let mut next = first + 1;
            while next < limit && steps[next].0 == offset {
                next += 1;
            }
            if let Some(chunk) = text.get(start..offset) {
                if !chunk.trim().is_empty() {
                    entries.push(Entry::Text(start..offset));
                }
                start = offset;
                entries.push(Entry::Activity(first..next));
            }
            first = next;
        }
        if !text[start..end].trim().is_empty() {
            entries.push(Entry::Text(start..end));
        }
        start = end;
        if i < messages.len() {
            entries.push(Entry::Message(i));
        }
    }
    entries
}

#[test]
fn live_messages_split_text_and_activity_in_send_order() {
    let mut first = Turn::request("one".into(), &[], &[]);
    first.sent_at = Some((2, 1));
    let mut second = Turn::request("two".into(), &[], &[]);
    second.sent_at = Some((2, 2));
    let steps = [
        (2, "Denke nach".into()),
        (2, ai::chat_cli::COMMAND.into()),
        (2, "Lese Datei".into()),
    ];
    use Entry::*;
    assert_eq!(
        timeline("ab", &steps[..1], &[first.clone()]),
        [Text(0..2), Activity(0..1), Message(0)]
    );
    let saved = serde_json::to_string(&[first, second]).unwrap();
    let messages: Vec<Turn> = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        timeline("abcd", &steps, &messages),
        [
            Text(0..2),
            Activity(0..1),
            Message(0),
            Activity(1..2),
            Message(1),
            Activity(2..3),
            Text(2..4)
        ]
    );
    assert_eq!(
        timeline("abcd", &steps, &[]),
        [Text(0..2), Activity(0..3), Text(2..4)]
    );
}

fn source_url(query: &str, kind: Option<bool>) -> Option<String> {
    let (repo, mut tail) = context::parse(query)?;
    if let Some(pull) = kind {
        if pull
            && let Some(number) = tail.strip_prefix("issues/")
            && query
                .trim()
                .trim_start_matches("https://github.com/")
                .starts_with(&format!("{repo}#"))
        {
            tail = format!("pull/{number}");
        }
        if !tail.starts_with(if pull { "pull/" } else { "issues/" }) {
            return None;
        }
    }
    Some(if tail.is_empty() {
        format!("https://github.com/{repo}")
    } else {
        format!("https://github.com/{repo}/{tail}")
    })
}

/// One answer, split at tables and code blocks.
enum Part {
    Text(std::ops::Range<usize>),
    Table(usize, Table),
    Code(CodeBlock),
}
impl Part {
    fn start(&self) -> usize {
        match self {
            Self::Text(range) => range.start,
            Self::Table(start, _) => *start,
            Self::Code(block) => block.span.start,
        }
    }
}
struct CodeBlock {
    span: std::ops::Range<usize>,
    lang: String,
    code: Arc<String>,
}

fn split(body: &str) -> Vec<Part> {
    use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
    let mut out = vec![];
    let mut offset = 0;
    let mut code = None;
    let mut table = Table::default();
    for (event, span) in Parser::new_ext(body, Options::ENABLE_TABLES).into_offset_iter() {
        if matches!(event, Event::Start(Tag::Table(_) | Tag::CodeBlock(_))) && span.start > offset {
            out.push(Part::Text(offset..span.start));
        }
        if let Event::Start(Tag::Table(align)) = event {
            table = Table::new(align);
            continue;
        }
        if !table.align.is_empty() {
            if matches!(event, Event::End(TagEnd::Table)) {
                offset = span.end;
                out.push(Part::Table(span.start, std::mem::take(&mut table)));
            } else {
                table.push(event);
            }
            continue;
        }
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(tag) => tag.into_string(),
                    _ => String::new(),
                };
                code = Some((lang, String::new()));
            }
            Event::Text(s) => {
                if let Some((_, code)) = &mut code {
                    code.push_str(&s);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                offset = span.end;
                let (lang, code) = code.take().unwrap_or_default();
                out.push(Part::Code(CodeBlock {
                    span,
                    lang,
                    code: Arc::new(code),
                }));
            }
            _ => {}
        }
    }
    if offset < body.len() {
        out.push(Part::Text(offset..body.len()));
    }
    out
}

type Parts = std::cell::RefCell<markdown::Cache<Vec<Part>>>;
thread_local! {
    static PARTS: Parts = std::cell::RefCell::new(markdown::Cache::new(6 << 20));
    static LIVE_PARTS: Parts = std::cell::RefCell::new(markdown::Cache::new(1 << 18));
}
fn parts(body: &str, live: bool) -> std::rc::Rc<Vec<Part>> {
    if live { &LIVE_PARTS } else { &PARTS }.with_borrow_mut(|cache| cache.get(body, split))
}
pub(crate) fn clear_cache() {
    PARTS.with_borrow_mut(markdown::Cache::clear);
    LIVE_PARTS.with_borrow_mut(markdown::Cache::clear);
}

#[test]
fn answers_split_into_text_tables_and_code() {
    let body =
        "Intro\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\nBetween\n\n```rust\nfn a() {}\n```\n\nEnd ✓";
    let parts = split(body);
    let [
        Part::Text(intro),
        Part::Table(_, table),
        Part::Text(between),
        Part::Code(code),
        Part::Text(end),
    ] = parts.as_slice()
    else {
        panic!("unexpected parts");
    };
    assert_eq!(body[intro.clone()].trim(), "Intro");
    assert_eq!(table.rows, [["A", "B"], ["1", "2"]]);
    assert_eq!(body[between.clone()].trim(), "Between");
    assert_eq!(
        (code.lang.as_str(), code.code.as_str()),
        ("rust", "fn a() {}\n")
    );
    assert_eq!(body[end.clone()].trim(), "End ✓");
    assert_eq!(end.end, body.len());
    assert!(split("").is_empty());
}

impl Board {
    pub(crate) fn dismiss_chat_popup(&mut self, cx: &mut Context<Self>) -> bool {
        if self.panel.is_empty()
            && (self.tabs.chat_id().is_some() || (self.tabs.current().is_none() && self.tab == 4))
            && matches!(
                self.conversation().menu,
                "chat-pr"
                    | "chat-issue"
                    | "context"
                    | "attached"
                    | "project"
                    | "model"
                    | "tree-editors"
                    | "recent"
                    | "chat-mode"
            )
        {
            if self.conversation().menu == "context" {
                self.chat_mut().prompt.push('@');
            }
            self.chat_mut().menu = "";
            self.autofocus = Some(Field::Prompt);
            cx.notify();
            return true;
        }
        false
    }
    pub(super) fn user_message(&self, thread: &Thread, idx: usize, cx: &mut Context<Self>) -> Div {
        let thread_id = thread.id;
        let (text, attachments, queued) = if let Some(turn) = thread.turns.get(idx) {
            (&turn.text, turn.attachment_names.as_slice(), false)
        } else {
            (
                &thread.queued[idx - thread.turns.len()].prompt,
                &[][..],
                true,
            )
        };
        let key = format!("copy-prompt-{thread_id}-{idx}-{queued}");
        let bubble = col()
            .gap(px(8.))
            .when(!attachments.is_empty(), |bubble| {
                let mut files = row().flex_wrap().gap(px(5.)).max_w_full();
                for (i, name) in attachments.iter().enumerate() {
                    let key = format!("sent-file-{}-{idx}-{i}", thread_id);
                    files = files.child(
                        row()
                            .id(gpui::SharedString::from(key.clone()))
                            .min_w_0()
                            .max_w_full()
                            .gap(px(5.))
                            .rounded(px(6.))
                            .bg(rgb(SURFACE))
                            .px(px(7.))
                            .py(px(4.))
                            .child(icon("paperclip", self.accent.light).size(px(14.)))
                            .child(
                                label(name.clone(), FG, 12.)
                                    .min_w_0()
                                    .max_w(px(220.))
                                    .truncate(),
                            )
                            .side_tip(key, self, cx, || tooltip_label(name.clone(), FG)),
                    );
                }
                bubble.child(files)
            })
            .children(self.reply_preview(
                thread,
                thread.turns.get(idx).and_then(|t| t.reply_to),
                Some(idx),
                cx,
            ))
            .child(prompt_bubble_text(&key, text))
            .when(queued, |bubble| bubble.child(muted("Queued")))
            .bg(rgb(self.accent.dark))
            .rounded(px(12.))
            .py(px(10.))
            .px(px(14.))
            .min_w_0();
        row()
            .group(format!("turn-{thread_id}-{idx}"))
            .relative()
            .children(self.mark_prompt(thread, idx))
            .justify_end()
            .items_end()
            .gap(px(5.))
            .min_w_0()
            .when(!queued, |el| el.child(self.turn_tools(thread, idx, cx)))
            .child(
                if !queued
                    && idx + 1 == thread.turns.len()
                    && !cx.reduce_motion()
                    && thread
                        .studio
                        .sent
                        .is_some_and(|at| at.elapsed().as_millis() < 280)
                {
                    motion::section(bubble, 0)
                } else {
                    bubble.into_any_element()
                },
            )
    }

    pub(super) fn response(
        &self,
        thread: &Thread,
        index: usize,
        messages: &[Turn],
        cx: &mut Context<Self>,
    ) -> Div {
        let anchor = index - messages.len();
        let key = format!("chat-{}-{anchor}", thread.id);
        let doc = thread
            .turns
            .get(index)
            .map(Turn::document)
            .unwrap_or(&thread.inspector.live_components);
        let live = index == thread.turns.len();
        let paused = live && thread.paused();
        let (text, steps, details, active) = if let Some(turn) = thread.turns.get(index) {
            (&turn.text, &turn.steps, turn.output(), false)
        } else {
            let p = &thread.partial;
            (&p.text, &p.steps, &p.details, p.active)
        };
        let action =
            if !cx.reduce_motion() && (live || index + 1 == thread.turns.len()) && thread.waiting()
            {
                pip::Action::Wait
            } else if !live
                && !thread.busy
                && !cx.reduce_motion()
                && index + 1 == thread.turns.len()
                && thread
                    .finished
                    .is_some_and(|at| at.elapsed().as_millis() < 950)
            {
                thread.final_pose()
            } else if live && paused && !cx.reduce_motion() {
                pip::Action::Sleep
            } else if live
                && !cx.reduce_motion()
                && thread
                    .started
                    .is_some_and(|t| t.elapsed().as_secs() >= 120 && t.elapsed().as_secs() % 30 < 6)
            {
                pip::Action::Coffee
            } else if live
                && !paused
                && !cx.reduce_motion()
                && !thread.waiting()
                && thread
                    .cancel
                    .as_ref()
                    .is_some_and(|c| !c.load(Ordering::Relaxed))
            {
                if thread.partial.text.matches("\x60\x60\x60").count() % 2 == 1
                    && !thread.partial.active
                {
                    pip::Action::Read
                } else {
                    pip::Action::current(&thread.partial)
                }
            } else {
                pip::Action::Still
            };
        let mut arriving = live
            && anchor == 1
            && !cx.reduce_motion()
            && thread
                .studio
                .sent
                .is_some_and(|at| at.elapsed().as_millis() < 420);
        let mut avatar = |action| {
            let face = pip::chat(self.accent, action);
            if std::mem::take(&mut arriving) {
                motion::arrive(face)
            } else {
                face.into_any_element()
            }
        };
        let group = format!("turn-{}-{index}", thread.id);
        let mut reply = col()
            .when(messages.is_empty() || text.trim().is_empty(), |el| {
                el.group(group.clone())
            })
            .min_w_0()
            .gap(px(10.));
        if live && !thread.partial.plan.is_empty() {
            reply = reply.child(self.live_plan(&thread.partial.plan, cx));
        }
        let entries = if !live
            && !thread.turns[index].interrupted
            && messages.is_empty()
            && !steps.is_empty()
        {
            let mut rows = vec![Entry::Activity(0..steps.len())];
            if !text.is_empty() {
                rows.push(Entry::Text(0..text.len()))
            }
            rows
        } else {
            timeline(text, steps, messages)
        };
        for entry in entries {
            match entry {
                Entry::Text(range) => {
                    let start = range.start;
                    let pose = if !active && range.end == text.len() {
                        action
                    } else {
                        pip::Action::Still
                    };
                    let answer = self.chat_answer(
                        &format!("{key}-{start}"),
                        &text[range.clone()],
                        start,
                        doc,
                        (range.end == text.len()).then_some((thread, index, live)),
                        cx,
                    );
                    reply = reply.child(
                        row()
                            .when(!messages.is_empty(), |el| el.group(group.clone()))
                            .items_start()
                            .min_w_0()
                            .gap(px(8.))
                            .child(avatar(pose))
                            .child(answer.flex_1()),
                    );
                }
                Entry::Message(i) => {
                    reply = reply.child(self.user_message(thread, anchor + i, cx));
                }
                Entry::Activity(range) => {
                    let running = active && range.end == steps.len();
                    let sleeping = paused && running;
                    let actions: Vec<_> = range
                        .clone()
                        .filter(|i| {
                            !matches!(steps[*i].1.as_str(), "Denke nach" | "Bereite Anfrage vor")
                                || details.contains_key(i)
                        })
                        .collect();
                    let last = range.end - 1;
                    if actions.is_empty() && !running && steps[last].1 == "Bereite Anfrage vor" {
                        continue;
                    }
                    let name = if running {
                        last
                    } else {
                        actions.first().copied().unwrap_or(last)
                    };
                    let action_name = activity_label(&steps[name].1);
                    let caption = if actions.len() > 1 {
                        if actions.iter().all(|i| steps[*i].1 == steps[name].1) {
                            format!("{action_name} ({})", actions.len())
                        } else if running {
                            format!("{action_name} ({} actions)", actions.len())
                        } else {
                            format!("{} actions", actions.len())
                        }
                    } else {
                        action_name.to_owned()
                    };
                    let caption =
                        if !live && index + 1 == thread.turns.len() && thread.live.file_count() > 0
                        {
                            let (a, d) = thread.live.summary();
                            format!("{caption} · {} files · +{a} −{d}", thread.live.file_count())
                        } else {
                            caption
                        };
                    let activity = (anchor, range.start);
                    let detailed = thread.expanded_activity.contains(&activity);
                    let open = if running {
                        thread.studio.folded_activity != Some(activity)
                    } else {
                        detailed
                    };
                    let thinking =
                        matches!(steps[last].1.as_str(), "Denke nach" | "Bereite Anfrage vor");
                    let animate = running && !sleeping && !cx.reduce_motion();
                    let id = thread.id;
                    let header = row()
                        .id(gpui::SharedString::from(format!(
                            "activity-{key}-{}",
                            range.start
                        )))
                        .gap(px(6.))
                        .min_w_0()
                        .px(px(4.))
                        .rounded(px(4.))
                        .when(animate && thinking, |el| {
                            el.child(studio::thinking_wave(self.accent.light))
                        })
                        .child(if sleeping {
                            muted(format!("Paused · {caption}"))
                        } else if animate && !thinking {
                            motion::activity(&caption)
                        } else {
                            muted(caption)
                        })
                        .when(!actions.is_empty(), |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(rgb(HOVER)))
                                .child(motion::chevron(open, MUTED))
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(t) = b.chat.get_mut(id) {
                                        if running {
                                            t.studio.folded_activity = open.then_some(activity);
                                            if open {
                                                t.expanded_activity.remove(&activity);
                                            }
                                        } else if !t.expanded_activity.remove(&activity) {
                                            t.expanded_activity.insert(activity);
                                        }
                                        cx.notify();
                                    }
                                }))
                        });
                    reply = reply.child(
                        row()
                            .gap(px(8.))
                            .when(running, |el| el.child(avatar(action)))
                            .child(header)
                            .when(running && open && !actions.is_empty(), |el| {
                                el.child(
                                    ghost()
                                        .id(gpui::SharedString::from(format!(
                                            "activity-mode-{key}-{}",
                                            range.start
                                        )))
                                        .child(if detailed { "Summary" } else { "Details" })
                                        .on_click(cx.listener(move |b, _, _, cx| {
                                            cx.stop_propagation();
                                            if let Some(t) = b.chat.get_mut(id) {
                                                if !t.expanded_activity.remove(&activity) {
                                                    t.expanded_activity.insert(activity);
                                                }
                                                cx.notify();
                                            }
                                        })),
                                )
                            }),
                    );
                    if !open || actions.is_empty() {
                        continue;
                    }
                    if running && !detailed {
                        reply = reply.child(self.activity_track(thread, &actions, last, cx));
                    } else {
                        let mut body = col()
                            .min_w_0()
                            .gap(px(6.))
                            .p(px(10.))
                            .bg(rgb(SURFACE))
                            .rounded(px(6.));
                        for i in actions {
                            if let Some(detail) = details.get(&i) {
                                body = body
                                    .child(muted(activity_label(&steps[i].1).to_owned()))
                                    .child(
                                        label(detail.replace('\t', "    "), FG, 12.)
                                            .font_family("Geist Mono")
                                            .whitespace_normal()
                                            .line_height(px(18.))
                                            .min_w_0(),
                                    );
                            } else {
                                let status = if index < thread.turns.len() {
                                    "No further details available."
                                } else {
                                    "No details received."
                                };
                                body = body.child(muted(format!(
                                    "{} · {status}",
                                    activity_label(&steps[i].1)
                                )));
                            }
                        }
                        reply = reply.child(body);
                    }
                }
            }
        }
        if !live && text.trim().is_empty() {
            reply = reply.child(self.turn_tools(thread, index, cx));
        }
        if !live && let Some(run) = &thread.turns[index].run {
            reply = reply.child(label(run.caption(), DIM, 11.).pl(px(30.)));
        }
        if !live && thread.turns[index].interrupted {
            reply = reply.child(label("Interrupted", DIM, 11.).pl(px(30.)))
        }
        if !live
            && !thread.busy
            && !cx.reduce_motion()
            && index + 1 == thread.turns.len()
            && let Some(at) = thread.finished
        {
            let progress = (at.elapsed().as_secs_f32() / 0.2).min(1.);
            if progress < 1. {
                reply = reply.relative().top(px(2. * (1. - progress).powi(2)))
            }
        }
        reply
    }
    fn chat_answer(
        &self,
        key: &str,
        body: &str,
        base: usize,
        doc: &components::Document,
        tail: Option<(&Thread, usize, bool)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let streaming = tail.is_some_and(|(_, _, live)| live);
        let mut answer = col().gap(px(10.)).min_w_0();
        let parts = parts(body, streaming);
        let build = |part: &Part, cx: &mut Context<Self>| -> gpui::AnyElement {
            match part {
                Part::Text(range) if range.end < body.len() => markdown::selectable(
                    self,
                    &format!("{key}-{}", range.start),
                    &body[range.clone()],
                    None,
                    cx,
                )
                .into_any_element(),
                Part::Text(range) => markdown::stream_text(
                    self,
                    &format!("{key}-{}", range.start),
                    &body[range.clone()],
                    None,
                    tail.filter(|(t, _, live)| *live && !t.partial.active && !cx.reduce_motion())
                        .and_then(|(t, _, _)| t.studio.delta),
                    streaming,
                    cx,
                )
                .into_any_element(),
                Part::Table(start, table) => table
                    .render(self, &format!("{key}-table-{start}"), cx)
                    .into_any_element(),
                Part::Code(block) => {
                    let start = block.span.start;
                    if block.lang == "diffy"
                        && let Some(view) =
                            doc.inline(base + start, self, &format!("{key}-component-{start}"), cx)
                    {
                        return view.into_any_element();
                    }
                    if streaming
                        && block.lang == "diffy"
                        && !body[block.span.clone()]
                            .trim_end()
                            .ends_with("\x60\x60\x60")
                    {
                        return motion::activity("Building preview…").into_any_element();
                    }
                    let id = format!("{key}-code-{start}");
                    let bar = row()
                        .justify_between()
                        .px(px(10.))
                        .bg(rgb(SURFACE))
                        .id(gpui::SharedString::from(format!("drag-{id}")))
                        .cursor(gpui::CursorStyle::OpenHand)
                        .on_drag(
                            flow::Source::Logs(
                                format!("Snippet · {}", block.lang),
                                block.code.clone(),
                            ),
                            flow::drag,
                        )
                        .child(label(block.lang.clone(), MUTED, 12.).truncate())
                        .child(self.copy_button(
                            id.clone(),
                            block.code.to_string(),
                            gpui::SharedString::from(id.clone()),
                            cx,
                        ));
                    let mut lines = col()
                        .id(gpui::SharedString::from(format!("lines-{id}")))
                        .p(px(12.))
                        .max_h(px(360.))
                        .overflow_scroll()
                        .font_family("Geist Mono")
                        .text_size(px(12.));
                    for (line_no, line) in review::code_block(&block.lang, &block.code)
                        .into_iter()
                        .enumerate()
                    {
                        let row = div()
                            .flex_none()
                            .whitespace_nowrap()
                            .min_h(px(18.))
                            .child(line);
                        lines = if streaming && !cx.reduce_motion() {
                            lines.child(motion::chip("code-line", line_no, row))
                        } else {
                            lines.child(row)
                        };
                    }
                    card().child(bar).child(lines).into_any_element()
                }
            }
        };
        // Long answers are drawn in groups, so that only the ones near the viewport are built.
        const GROUP: usize = 8;
        let last = parts.len().saturating_sub(1) / GROUP;
        for (index, group) in parts.chunks(GROUP).enumerate() {
            // Components change their size on their own, and the end is still being written.
            let fixed = index < last
                && !group
                    .iter()
                    .any(|part| matches!(part, Part::Code(block) if block.lang == "diffy"));
            if !fixed {
                answer = answer.children(group.iter().map(|part| build(part, cx)));
                continue;
            }
            let span = group[0].start()..parts[(index + 1) * GROUP].start();
            answer = answer.child(lazily(("answer", key, index), &body[span], || {
                col()
                    .gap(px(10.))
                    .min_w_0()
                    .children(group.iter().map(|part| build(part, cx)))
                    .into_any_element()
            }));
        }
        if streaming {
            if !self.conversation().partial.active {
                return answer.child(studio::cursor(
                    self.accent.light,
                    cx.reduce_motion() || self.conversation().paused(),
                ));
            }
            return answer;
        }
        answer.when_some(tail, |el, (t, i, _)| el.child(self.turn_tools(t, i, cx)))
    }
    fn dropdown(
        &self,
        name: &'static str,
        caption: String,
        glyph: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.conversation().menu == name;
        let mut face = row()
            .id(name)
            .flex_none()
            .cursor_pointer()
            .rounded(px(BUTTON_RADIUS))
            .when(open, |el| el.bg(rgb(ACTIVE)))
            .hover(|style| style.bg(rgb(HOVER)))
            .h(px(BUTTON_HEIGHT))
            .px(px(8.))
            .gap(px(6.));
        if !glyph.is_empty() {
            face = face.child(
                icon(
                    glyph,
                    match glyph {
                        "pr" => 0xb493fa,
                        "issue" => GREEN,
                        _ => MUTED,
                    },
                )
                .size(px(14.)),
            );
        }
        if name == "model" {
            let (provider, _) = self.chat_model(self.conversation());
            if !provider.is_empty() {
                face = face.child(settings::provider_mark(provider));
            }
        }
        let face = face
            .child(
                label(caption, if open { FG } else { MUTED }, 13.)
                    .max_w(px(if self.compact { 108. } else { 170. }))
                    .truncate(),
            )
            .when(name == "model", |el| {
                let (provider, model) = self.chat_model(self.conversation());
                el.when(!self.effort_levels(provider, model).is_empty(), |el| {
                    el.child(
                        label(
                            Self::effort_label(self.chat_effort(provider, model)),
                            MUTED,
                            12.,
                        )
                        .opacity(0.8),
                    )
                })
            })
            .child(motion::dropdown(open))
            .on_click(cx.listener(move |b, _, _, cx| {
                if b.just_closed(name) {
                    return;
                }
                let t = b.chat_mut();
                if t.menu == name {
                    t.menu = "";
                } else {
                    t.menu = name;
                    if name == "model" {
                        t.model_tab = "";
                        t.choosing_peer = false;
                    }
                    t.search.clear();
                    if name == "model" {
                        b.load_chat_models(cx);
                    }
                    if matches!(name, "chat-pr" | "chat-issue" | "project" | "context") {
                        b.autofocus = Some(Field::ChatSearch);
                    }
                    if matches!(name, "chat-pr" | "chat-issue") {
                        b.load_picker(cx);
                    }
                }
                cx.notify();
            }));
        let mut field = col().relative().flex_none().child(face);
        if open {
            field = field.child(self.chat_popup(name, BUTTON_HEIGHT, cx));
        }
        field
    }
    fn selected_sources(&self, name: &'static str, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .id("attached-list")
            .max_h(px(if name == "attached" { 204. } else { 96. }))
            .overflow_y_scroll();
        for (idx, link) in self
            .conversation()
            .links
            .iter()
            .enumerate()
            .filter(|(_, s)| picker::group(s) == name)
        {
            let url = link.clone();
            list = list.child(
                row()
                    .gap(px(4.))
                    .flex_none()
                    .child(
                        label(context::display(link), FG, 13.)
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .id(("open-source", idx))
                            .when(link.starts_with("https://github.com/"), |el| {
                                el.cursor_pointer().on_tab_click(cx, move |b, mode, cx| {
                                    b.open_target(&url, mode, cx)
                                })
                            }),
                    )
                    .child(
                        dismiss()
                            .id(("remove-source", idx))
                            .side_tip(format!("remove-source-{idx}"), self, cx, || {
                                tooltip_label("Remove source", FG)
                            })
                            .on_click(cx.listener(move |b, _, _, cx| {
                                let t = b.chat_mut();
                                t.links.remove(idx);
                                if name == "attached"
                                    && !t.links.iter().any(|link| picker::group(link) == name)
                                {
                                    t.menu = "";
                                }
                                b.save_chat();
                                cx.notify()
                            })),
                    ),
            );
        }
        col().child(list)
    }
    fn chat_popup(&self, name: &'static str, height: f32, cx: &mut Context<Self>) -> Div {
        let width = match name {
            "chat-mode" => 242.,
            "effort" => 186.,
            "model" => 382.,
            _ => 348.,
        };
        let content = match name {
            "attached" => self.selected_sources(name, cx),
            "project" => self.project_menu(cx),
            "model" => self.model_menu(cx),
            "effort" => self.effort_menu(cx),
            "chat-mode" => self.mode_menu(cx),
            _ => self.context_menu(name, cx),
        };
        let popup = select_list("chat-picker", width)
            .child(content)
            .on_mouse_down_out(cx.listener(move |b, _, _, cx| {
                if b.conversation().menu == name {
                    b.chat_mut().menu = "";
                    b.note_closed(name.into());
                    cx.notify()
                }
            }));
        // Anchor to the trigger so a composer at the bottom opens its menu above it.
        div().relative().h(px(0.)).child(
            gpui::deferred(
                gpui::anchored()
                    .position_mode(gpui::AnchoredPositionMode::Local)
                    .attach(
                        Bounds::new(gpui::point(px(0.), px(-height)), size(px(0.), px(height))),
                        gpui::Anchor::BottomLeft,
                    )
                    .offset(gpui::point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(motion::dialog(popup, true)),
            )
            .with_priority(2),
        )
    }
    fn context_menu(&self, name: &'static str, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let kind = match name {
            "chat-pr" => Some(true),
            "chat-issue" => Some(false),
            _ => None,
        };
        let q = t.search.trim().to_lowercase();
        let mut sources = Vec::new();
        let pasted = source_url(t.search.trim(), kind);
        let catalog = kind.and_then(|_| self.chat.catalogs.get(t.scope()));
        for item in catalog
            .into_iter()
            .flat_map(|c| c.items.iter())
            .chain(self.data.assigned.iter())
            .chain(&self.data.reviews)
            .chain(self.tabs.items())
        {
            if kind.is_some_and(|pull| pr(item) != pull) {
                continue;
            }
            let link = text(item, "url");
            if link.is_empty() {
                continue;
            }
            sources.push((
                link.to_owned(),
                text(item, "title").to_owned(),
                if pr(item) { "pr" } else { "issue" },
            ));
        }
        if kind.is_none() {
            for run in &self.runs {
                sources.push((
                    text(run, "html_url").to_owned(),
                    text(run, "display_title").to_owned(),
                    "workflow",
                ));
            }
            let repos: std::collections::BTreeSet<_> = self
                .chat
                .store
                .projects
                .iter()
                .map(|p| p.name.as_str())
                .chain(
                    self.data
                        .assigned
                        .iter()
                        .chain(&self.data.reviews)
                        .chain(self.tabs.items())
                        .map(|i| repo(i)),
                )
                .collect();
            for repo in repos {
                sources.push((
                    format!("https://github.com/{repo}"),
                    repo.to_owned(),
                    "repo",
                ));
            }
        }
        if let Some(url) = &pasted
            && !sources.iter().any(|(link, _, _)| link == url)
        {
            sources.insert(0, (url.clone(), context::display(url), "plus"));
        }
        let mut seen = HashSet::new();
        let mut list = col()
            .id("chat-source-scroll")
            .max_h(px(204.))
            .overflow_y_scroll();
        let mut hits = 0usize;
        for (url, desc, glyph) in sources {
            if url.is_empty() || t.links.contains(&url) || !seen.insert(url.clone()) {
                continue;
            }
            let display = context::display(&url);
            if !q.is_empty()
                && pasted.as_ref() != Some(&url)
                && !format!("{display} {desc} {url}")
                    .to_lowercase()
                    .contains(&q)
            {
                continue;
            }
            let mut lines = col()
                .flex_1()
                .min_w_0()
                .child(label(desc.clone(), FG, 13.).truncate());
            if desc != display {
                lines = lines.child(label(display, MUTED, 12.).truncate());
            }
            list = list.child(
                select_option(("chat-source", hits), false)
                    .h(px(46.))
                    .child(icon(glyph, MUTED))
                    .child(lines)
                    .on_click(cx.listener(move |b, _, _, cx| b.attach(url.clone(), cx))),
            );
            hits += 1;
        }
        if catalog.is_some_and(|c| c.loading) {
            list = list.child(muted("Loading from GitHub…").p(px(8.)));
        } else if catalog.is_some_and(|c| c.failed) {
            list = list.child(muted("Could not load more from GitHub. Reopen to retry.").p(px(8.)));
        } else if hits == 0 {
            let empty = match kind {
                Some(true) => "No pull requests found. Paste a PR URL.",
                Some(false) => "No issues found. Paste an issue URL.",
                None => "No matching sources.",
            };
            list = list.child(muted(empty).p(px(8.)));
        }
        col()
            .child(div().p(px(4.)).child(self.input(Field::ChatSearch)))
            .when(
                kind.is_some() && t.links.iter().any(|s| picker::group(s) == name),
                |el| {
                    el.child(self.selected_sources(name, cx))
                        .child(div().h(px(1.)).bg(rgb(LINE)))
                },
            )
            .child(list)
    }
    fn project_menu(&self, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let q = t.search.trim().to_lowercase();
        let mut choices = col().id("repo-choices").max_h(px(148.)).overflow_y_scroll();
        let mut hits = 0;
        for (i, p) in self.chat.store.projects.iter().enumerate() {
            let path = p.path.display().to_string();
            if !p.name.to_lowercase().contains(&q) && !path.to_lowercase().contains(&q) {
                continue;
            }
            let project = p.clone();
            let selected = t.project.as_ref() == Some(p);
            choices = choices.child(
                select_option(("local-repo", i), selected)
                    .h(px(46.))
                    .child(icon("repo", MUTED))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(label(p.name.clone(), FG, 13.).truncate())
                            .child(label(path, MUTED, 12.).truncate()),
                    )
                    .when(selected, |el| el.child(icon("check", self.accent.light)))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let t = b.chat_mut();
                        if t.project.as_ref() != Some(&project) {
                            t.base.clear();
                        }
                        t.folder = None;
                        t.project = Some(project.clone());
                        t.project_from_folder = false;
                        t.menu = "";
                        b.save_chat();
                        cx.notify()
                    })),
            );
            hits += 1;
        }
        if hits == 0 && t.folder.is_none() {
            choices = choices.child(
                muted(if self.chat.store.projects.is_empty() {
                    "Choose a local folder or connect a GitHub repository."
                } else {
                    "No matching repositories."
                })
                .p(px(8.)),
            );
        }
        col()
            .child(div().p(px(4.)).child(self.input(Field::ChatSearch)))
            .when_some(t.folder.as_ref(), |el, path| {
                el.child(
                    col()
                        .p(px(8.))
                        .gap(px(4.))
                        .child(
                            label("Local folder · Agent edits files directly", GOLD, 12.)
                                .whitespace_normal(),
                        )
                        .child(label(path.display().to_string(), FG, 12.).whitespace_normal()),
                )
            })
            .child(choices)
            .when(t.tree.is_none(), |el| {
                el.child(
                    select_option("change-folder", false)
                        .child(icon("folder", MUTED))
                        .child(if t.project_from_folder {
                            "Change folder…"
                        } else {
                            "Choose folder…"
                        })
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.chat_mut().menu = "";
                            b.choose_chat_folder(cx);
                            cx.notify();
                        })),
                )
            })
            .when(t.project.is_some(), |el| {
                el.child(div().p(px(4.)).child(self.input(Field::BaseBranch)))
            })
            .when(t.project.is_some() || t.folder.is_some(), |el| {
                el.child(
                    select_option("no-project", false)
                        .child(icon("close", DIM))
                        .child(if t.project_from_folder {
                            "Clear folder"
                        } else {
                            "Clear repository"
                        })
                        .on_click(cx.listener(|b, _, _, cx| {
                            let t = b.chat_mut();
                            t.project = None;
                            t.folder = None;
                            t.project_from_folder = false;
                            t.use_plain_chat();
                            t.base.clear();
                            t.menu = "";
                            b.save_chat();
                            cx.notify()
                        })),
                )
            })
    }
    fn mode_menu(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col();
        for (idx, mode) in [Mode::Ask, Mode::Plan, Mode::Agent].into_iter().enumerate() {
            let t = self.conversation();
            if mode == Mode::Agent && (t.researcher || t.schedule.is_some() || t.temporary) {
                continue;
            }
            let selected = self.conversation().mode == mode;
            list = list.child(
                select_option(("mode-option", idx), selected)
                    .child(label(format!("{mode:?}"), FG, 13.).flex_1())
                    .when(selected, |el| el.child(icon("check", self.accent.light)))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let t = b.chat_mut();
                        t.mode = mode;
                        if mode != Mode::Agent {
                            t.compare_model = None;
                        }
                        t.menu = "";
                        b.save_chat();
                        b.autofocus = Some(Field::Prompt);
                        cx.notify()
                    })),
            );
        }
        self.permission_menu(list, cx)
    }
    pub(super) fn effort_levels(&self, provider: &str, model: &str) -> &[V] {
        nodes(&self.settings["options"][provider])
            .iter()
            .find(|m| {
                if model.is_empty() {
                    m["is_default"] == true
                } else {
                    m["id"] == model || m["alias"] == model
                }
            })
            .map(|m| nodes(&m["efforts"]))
            .unwrap_or_default()
    }

    pub(super) fn chat_effort(&self, provider: &str, model: &str) -> &str {
        self.chat
            .store
            .efforts
            .get(&format!("{provider}/{model}"))
            .filter(|level| {
                self.effort_levels(provider, model)
                    .iter()
                    .any(|v| v.as_str() == Some(level.as_str()))
            })
            .map(String::as_str)
            .unwrap_or_default()
    }

    fn effort_label(level: &str) -> String {
        match level {
            "" => "Auto".into(),
            "xhigh" => "Extra high".into(),
            _ => {
                let mut label = level.replace('_', " ");
                if let Some(first) = label.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                label
            }
        }
    }

    fn set_effort(&mut self, index: usize, cx: &mut Context<Self>) {
        let (provider, model) = self.chat_model(self.conversation());
        let value = if index == 0 {
            ""
        } else if let Some(value) = self
            .effort_levels(provider, model)
            .get(index - 1)
            .and_then(V::as_str)
        {
            value
        } else {
            return;
        };
        if value == self.chat_effort(provider, model) {
            return;
        }
        let key = format!("{provider}/{model}");
        if value.is_empty() {
            self.chat.store.efforts.remove(&key);
        } else {
            let value = value.to_owned();
            self.chat.store.efforts.insert(key, value);
        }
        self.save_chat();
        cx.notify();
    }

    pub(super) fn effort_menu(&self, cx: &mut Context<Self>) -> Div {
        let (provider, model) = self.chat_model(self.conversation());
        let current = self.chat_effort(provider, model);
        let levels = self.effort_levels(provider, model);
        let count = levels.len() + 1;
        let selected = levels
            .iter()
            .position(|v| v.as_str() == Some(current))
            .map_or(0, |i| i + 1);
        let mut slider = row()
            .relative()
            .h(px(30.))
            .id("effort-options")
            .cursor_pointer()
            .on_drag(EffortDrag, |_, _, _, cx| cx.new(|_| EffortDrag))
            .on_drag_move(
                cx.listener(move |b, e: &gpui::DragMoveEvent<EffortDrag>, _, cx| {
                    let x = f32::from(e.event.position.x - e.bounds.origin.x);
                    b.set_effort(effort_stop(x, f32::from(e.bounds.size.width), count), cx);
                }),
            )
            .child(EffortTrack {
                count,
                selected,
                accent: self.accent,
            });
        for (i, level) in std::iter::once("")
            .chain(levels.iter().filter_map(V::as_str))
            .enumerate()
        {
            let title = Self::effort_label(level);
            slider = slider.child(
                div()
                    .flex_1()
                    .h_full()
                    .id(("effort-level", i))
                    .side_tip(format!("effort-level-{i}"), self, cx, move || {
                        tooltip_label(title.clone(), FG)
                    })
                    .on_click(cx.listener(move |b, _, _, cx| b.set_effort(i, cx))),
            );
        }
        col()
            .flex_none()
            .p(px(8.))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .justify_between()
                    .child(label("Reasoning effort", MUTED, 12.))
                    .child(label(Self::effort_label(current), self.accent.light, 13.)),
            )
            .child(slider)
            .child(
                row()
                    .justify_between()
                    .child(label("Auto", MUTED, 11.))
                    .child(label(
                        Self::effort_label(levels.last().and_then(V::as_str).unwrap_or_default()),
                        MUTED,
                        11.,
                    )),
            )
    }

    pub(super) fn select_chat_model(&mut self, provider: &str, model: &str) {
        self.chat.store.last_model = Some((provider.into(), model.into()));
        let t = self.chat_mut();
        if t.compare_model
            .as_ref()
            .is_some_and(|(p, m)| p == provider && m == model)
        {
            t.compare_model = None;
        }
        if !t.provider.is_empty() && t.provider != provider {
            t.full_access = false;
            t.grants = Default::default();
            t.native_session = None;
            t.capabilities = Default::default();
            t.notice = format!(
                "Switched to {provider}. Your next message shares this chat’s context and selected sources. Chat-specific permissions reset."
            );
        }
        t.provider = provider.into();
        t.model = model.into();
        t.menu = "";
    }

    pub(super) fn chat_model<'a>(&'a self, t: &'a Thread) -> (&'a str, &'a str) {
        // Live follow-ups and queued messages belong to the running thread.
        if t.provider.is_empty()
            && !t.busy
            && let Some((provider, model)) = &self.chat.store.last_model
        {
            return (provider, model);
        }
        if t.provider.is_empty() {
            let p = text(&self.settings, "active");
            (p, text(&self.settings["models"], p))
        } else {
            (&t.provider, &t.model)
        }
    }
    pub(crate) fn full_access_panel(&self, cx: &mut Context<Self>) -> Div {
        let warning = "The agent can run commands outside the worktree and access files, network services and credentials, including Git publishing. Only continue with trusted code and context. This applies to future Agent messages in this chat until you turn it off using the shield.";
        let panel = dialog_card()
            .w(px(480.))
            .child(heading("Full access for this chat"))
            .child(muted(warning))
            .child(
                dialog_footer()
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel-full")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        button_base()
                            .child("Allow")
                            .id("allow-full")
                            .text_color(rgb(0xffffff))
                            .bg(rgb(0x902d2a))
                            .hover(|s| s.bg(rgb(0xb13734)))
                            .on_click(cx.listener(|b, _, _, cx| b.allow_chat_access(cx))),
                    ),
            );
        centered_dialog(panel, cx)
    }
    pub(crate) fn chat_footer(
        &self,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if self.tabs.chat_id().is_some() && self.conversation().id == 0 {
            return div();
        }
        let show_jump = self.conversation().studio.scroll.get().is_none()
            && self
                .tabs
                .current()
                .is_some_and(|p| p.scroll.max_offset().y + p.scroll.offset().y > px(1.));
        div()
            .relative()
            .when(show_jump, |el| {
                el.child(
                    row()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(-42.))
                        .justify_center()
                        .child(
                            button_base()
                                .size(px(34.))
                                .px_0()
                                .rounded_full()
                                .bg(rgb(SURFACE))
                                .border_1()
                                .border_color(rgb(CONTROL_LINE))
                                .shadow_md()
                                .hover(|s| s.bg(rgb(HOVER)))
                                .id("jump-to-latest")
                                .child(icon("arrow-down", FG))
                                .side_tip("jump-to-latest", self, cx, || {
                                    tooltip_label("Jump to latest", FG)
                                })
                                .on_click(cx.listener(|b, _, _, cx| {
                                    b.scroll_chat_end();
                                    cx.notify()
                                })),
                        ),
                )
            })
            .flex_none()
            .pl(px(24.))
            .pr(px(38.))
            .pb(px(16.))
            .pt(px(6.))
            .child(
                div()
                    .w_full()
                    .max_w(px(820.))
                    .mx_auto()
                    .child(self.composer(height, window, cx)),
            )
    }
    fn context_bar(&self, t: &Thread, cx: &mut Context<Self>) -> Div {
        // Tuck the bottom edge behind the composer, inset from its rounded corners.
        let mut bar = row()
            .flex_wrap()
            .flex_none()
            .mx(px(18.))
            .rounded_t(px(17.))
            .bg(rgb(HOVER))
            .px(px(8.))
            .pt(px(3.))
            .pb(px(13.))
            .mb(px(-10.))
            .gap(px(2.));
        if let Some(tree) = &t.tree {
            bar = bar.child(
                row()
                    .gap(px(6.))
                    .px(px(8.))
                    .child(icon("repo", MUTED))
                    .child(
                        label(
                            format!(
                                "{} / {}",
                                t.folder_name().as_deref().unwrap_or(&tree.project.name),
                                tree.branch
                            ),
                            MUTED,
                            13.,
                        )
                        .max_w(px(190.))
                        .truncate(),
                    ),
            );
        } else if let Some(name) = t.folder_name() {
            bar = bar.child(self.dropdown("project", name, "folder", cx));
            if t.folder.is_some() && t.mode == Mode::Agent {
                bar = bar.child(label("Edits in place", GOLD, 12.));
            }
        } else if let Some(project) = &t.project {
            let name = project.name.rsplit('/').next().unwrap_or(&project.name);
            bar = bar.child(self.dropdown("project", name.into(), "repo", cx));
        } else {
            bar = bar
                .when(!self.local_profile(), |bar| {
                    bar.child(self.dropdown("project", "Repo".into(), "repo", cx))
                })
                .child(
                    ghost()
                        .id("chat-folder")
                        .px(px(8.))
                        .child(icon("folder", MUTED))
                        .child(label("Folder", MUTED, 13.))
                        .side_tip("chat-folder", self, cx, || {
                            tooltip_label(
                                "Choose a folder · Agent edits non-GitHub folders directly",
                                FG,
                            )
                        })
                        .on_click(cx.listener(|b, _, _, cx| b.choose_chat_folder(cx))),
                );
        }
        for (name, title, glyph) in [
            ("chat-pr", "PR", "pr"),
            ("chat-issue", "Issue", "issue"),
            ("attached", "Sources", "folder"),
        ] {
            if self.local_profile() && name != "attached" {
                continue;
            }
            let count = t
                .links
                .iter()
                .filter(|link| picker::group(link) == name)
                .count();
            if name == "attached" && count == 0 {
                continue;
            }
            let caption = if count == 0 {
                title.into()
            } else {
                format!("{title} ({count})")
            };
            bar = bar.child(self.dropdown(name, caption, glyph, cx));
        }
        let (caption, glyph) = if t.mode == Mode::Agent {
            let access = if t.full_access || self.preferences.agent_full_access {
                "Full access"
            } else {
                "Restricted"
            };
            (format!("Agent · {access}"), "shield")
        } else {
            (format!("{:?}", t.mode), "")
        };
        bar.child(self.dropdown("chat-mode", caption, glyph, cx))
    }
    fn composer(&self, height: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let mut area = col().gap(px(6.)).children(self.chat_tools(t, cx));
        area = area
            .child(self.attachment_controls(t, cx))
            .children(self.workplan_controls(t, cx));
        if t.busy
            && t.tree.is_some()
            && let Some((path, plus, minus)) = t.live.current_file(&t.partial.details)
        {
            let path = path.to_owned();
            area = area.child(
                ghost()
                    .id("live-file")
                    .child(
                        label(
                            format!("{path}   +{plus} −{minus}   ·   View changes ↗"),
                            self.accent.light,
                            12.,
                        )
                        .truncate(),
                    )
                    .on_middle(cx, {
                        let path = path.clone();
                        let id = t.id;
                        move |b, _| b.background_changes(id, Some(&path))
                    })
                    .on_click(cx.listener(move |b, _, _, cx| b.open_changes(Some(&path), cx))),
            );
        }
        if let Some((p, m)) = &t.compare_model {
            area = area.child(self.compare_preview(t, p, m, cx));
        }
        let mut chips = row().flex_wrap().gap(px(6.));
        if t.pending_files > 0 {
            let message = format!("Preparing attachments ({})…", t.pending_files);
            chips = chips.child(if cx.reduce_motion() {
                muted(message)
            } else {
                motion::activity(&message)
            });
        }
        for (index, file) in t.files.iter().enumerate() {
            let preview = file.preview(self.accent.light);
            chips = chips.child(motion::chip(
                "file-chip",
                index,
                row()
                    .flex_none()
                    .gap(px(4.))
                    .px(px(5.))
                    .rounded(px(8.))
                    .bg(rgb(ACTIVE))
                    .child(preview)
                    .when(!t.busy, |el| {
                        el.child(
                            dismiss()
                                .size(px(22.))
                                .id(("detach-file", index))
                                .side_tip(format!("detach-file-{index}"), self, cx, || {
                                    tooltip_label("Remove attachment", FG)
                                })
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.chat_mut().files.remove(index);
                                    cx.notify()
                                })),
                        )
                    }),
            ));
        }
        for (idx, source) in t.links.iter().enumerate() {
            let link = source.clone();
            chips = chips.child(motion::chip(
                "link-chip",
                idx,
                row()
                    .gap(px(4.))
                    .rounded(px(7.))
                    .bg(rgb(self.accent.dark))
                    .px(px(6.))
                    .child(
                        self.attachment_label(t, source)
                            .max_w(px(280.))
                            .truncate()
                            .id(("attached", idx))
                            .when(source.starts_with("https://github.com/"), |el| {
                                el.cursor_pointer()
                                    .hover(|s| s.underline())
                                    .on_tab_click(cx, move |b, mode, cx| {
                                        b.open_target(&link, mode, cx)
                                    })
                            }),
                    )
                    .when(!t.busy, |el| {
                        el.child(
                            dismiss()
                                .size(px(22.))
                                .id(("detach", idx))
                                .side_tip(format!("detach-{idx}"), self, cx, || {
                                    tooltip_label("Remove attachment", FG)
                                })
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.chat_mut().links.remove(idx);
                                    b.save_chat();
                                    cx.notify()
                                })),
                        )
                    }),
            ));
        }
        let (provider, model) = self.chat_model(t);
        let title = self.model_label(provider, model);
        let mut controls = row().flex_1().min_w_0().flex_wrap().gap(px(2.));
        if !t.busy || t.followups.is_some() {
            controls = controls.child(
                ghost()
                    .size(px(28.))
                    .px_0()
                    .id("add-files")
                    .child(icon("plus", MUTED))
                    .side_tip("add-files", self, cx, || {
                        tooltip_label("Attach files or images", FG)
                    })
                    .on_click(cx.listener(|b, _, _, cx| b.choose_source(cx))),
            );
        } else if t.cancel.is_none() {
            controls = controls.child(motion::activity("Running Git…"))
        }
        controls = controls
            .children(self.restore_draft_button(t, cx))
            .child(div().flex_1())
            .child(self.dropdown("model", title, "", cx));
        let accent = self.accent;
        let mut compose = col()
            .relative()
            .id("chat-composer")
            .when(!t.busy || t.followups.is_some(), |el| {
                el.on_drag_move(
                    cx.listener(|b, e: &gpui::DragMoveEvent<flow::Source>, _, cx| {
                        b.chat_mut().studio.file_drag = None;
                        b.magnet(e, cx)
                    }),
                )
                .on_drag_move(cx.listener(
                    |b, e: &gpui::DragMoveEvent<gpui::ExternalPaths>, _, cx| {
                        b.chat_mut().studio.file_drag = e
                            .bounds
                            .contains(&e.event.position)
                            .then(|| attachments::FileDrag::from_paths(e.drag(cx).paths()))
                            .flatten();
                        b.magnet(e, cx)
                    },
                ))
                .on_drag_move(cx.listener(
                    |b, e: &gpui::DragMoveEvent<tabs::TabDrag>, _, cx| {
                        b.chat_mut().studio.file_drag = None;
                        b.magnet(e, cx)
                    },
                ))
            })
            .when(!t.busy, |el| {
                el.drag_over(move |s, _: &flow::Source, _, _| {
                    s.border_color(rgb(accent.light))
                        .bg(rgb(accent.dark))
                        .top(px(-3.))
                })
                .drag_over(move |s, _: &tabs::TabDrag, _, _| {
                    s.border_color(rgb(accent.light))
                        .bg(rgb(accent.dark))
                        .top(px(-3.))
                })
                .on_drop(cx.listener(|b, source: &flow::Source, _, cx| {
                    cx.stop_propagation();
                    b.drop_source(None, source, cx)
                }))
                .on_drop(cx.listener(|b, tab: &tabs::TabDrag, _, cx| {
                    cx.stop_propagation();
                    if let Some(source) = b.tabs.drag_context(tab.id) {
                        b.drop_source(None, &source, cx)
                    }
                }))
            })
            .when(!t.busy || t.followups.is_some(), |el| {
                el.drag_over(move |style, _: &gpui::ExternalPaths, _, _| {
                    style
                        .border_color(rgb(accent.light))
                        .bg(rgb(accent.dark))
                        .top(px(-3.))
                })
                .on_file_drop_exit(cx.listener(|b, _, _, cx| {
                    if b.chat_mut().studio.file_drag.take().is_some() {
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(|b, paths: &gpui::ExternalPaths, _, cx| {
                    cx.stop_propagation();
                    b.chat_mut().studio.file_drag = None;
                    let files = paths
                        .paths()
                        .iter()
                        .cloned()
                        .map(attachments::Source::File)
                        .collect();
                    b.attach_files(files, cx);
                }))
            })
            .flex_none()
            .gap(px(6.))
            .p(px(9.))
            .bg(rgb(SURFACE))
            .rounded(px(18.))
            .border_1()
            .border_color(rgb(CONTROL_LINE))
            .when(
                !t.busy && cx.has_active_drag() && self.pulse.pull.0 > 0.,
                |el| {
                    let (s, x, y) = self.pulse.pull;
                    el.border_color(motion::blend(CONTROL_LINE, accent.light, s))
                        .when(!cx.reduce_motion(), |el| el.left(px(x)).top(px(y)))
                },
            )
            .when(
                !t.busy && (t.pending_files > 0 || !t.files.is_empty() || !t.links.is_empty()),
                |el| {
                    el.child(
                        div()
                            .id("attached-files")
                            .max_h(px(60.))
                            .overflow_y_scroll()
                            .child(chips),
                    )
                },
            )
            .children(self.prompt_previews(t))
            .child(
                col()
                    .px(px(7.))
                    .pt(px(5.))
                    .when(!t.prompt.is_empty(), |el| el.pb(px(8.)))
                    .id("chat-input")
                    .capture_action(
                        cx.listener(|b, _: &textfield::Up, _, cx| b.recall_key(false, cx)),
                    )
                    .capture_action(
                        cx.listener(|b, _: &textfield::Down, _, cx| b.recall_key(true, cx)),
                    )
                    .capture_action(cx.listener(Self::paste_files))
                    .child(self.input(Field::Prompt)),
            );
        let mut footer = row().gap(px(5.)).child(controls);
        if let Some(live) = &t.followups {
            let awaiting = live.inbox.unconfirmed_count();
            if awaiting > 0 {
                area = area.child(muted(format!("Awaiting delivery · {awaiting}")));
            }
            if !t.prompt.trim().is_empty() {
                if !t.queued.is_empty()
                    && t.provider == live.provider
                    && t.model == live.model
                    && !t.prompt.trim_start().starts_with('/')
                {
                    footer = footer.child(
                        ghost()
                            .id("steer-before-queue")
                            .child("Before queue")
                            .on_click(cx.listener(|b, _, _, cx| {
                                if b.chat_command(cx) {
                                    return;
                                }
                                b.chat_mut().steer_before_queue();
                                b.save_chat();
                                b.scroll_chat_end();
                                cx.notify();
                            })),
                    );
                }
                footer = footer.child(
                    ghost()
                        .id("pause-live")
                        .child(if t.paused() { "Resume" } else { "Pause" })
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.chat_mut().toggle_pause();
                            b.save_chat();
                            cx.notify();
                        })),
                );
            }
        }
        if t.busy && t.cancel.is_some() {
            footer = footer.child(
                ghost()
                    .id("stop-live")
                    .child(if t.stopping() { "Stopping…" } else { "Stop" })
                    .on_click(cx.listener(|b, _, _, cx| {
                        if let Some(cancel) = &b.conversation().cancel {
                            cancel.store(true, Ordering::Relaxed);
                        }
                        cx.notify();
                    })),
            );
        }
        if !t.busy || t.followups.is_some() {
            #[cfg(windows)]
            {
                footer = footer.child(self.microphone(window, cx));
            }
            if t.followups.is_some() && !t.prompt.trim().is_empty() {
                footer = footer.child(
                    ghost()
                        .id("queue-next")
                        .px(px(6.))
                        .child("Queue")
                        .on_click(cx.listener(|b, _, _, cx| b.enqueue(cx))),
                );
            }
            footer = footer.child(self.send_control(t, window, cx));
        }
        compose = compose.child(footer).children(self.composer_signal(t, cx));
        if cx.has_active_drag()
            && let Some(drag) = &t.studio.file_drag
        {
            compose = compose.child(drag.overlay(
                t.free_attachment_slots(),
                self.accent.light,
                cx.reduce_motion(),
            ));
        }
        if let Some(request) = &t.partial.permission {
            area = area.child(self.permission_card(request, cx));
        }
        if let Some(next) = t.queued.front() {
            let model = self.model_label(&next.provider, &next.model);
            area = area.child(muted(format!(
                "Queued ({}) · {model} · Effort · {}",
                t.queued.len(),
                Self::effort_label(&next.effort)
            )));
        }
        if t.temporary {
            area = area.child(muted(
                "Temporary · kept in Diffy until exit or profile change",
            ));
        }
        if let Some(job) = &t.schedule {
            area = area.child(muted(job.summary(t)));
        }
        if t.pending_input {
            area = area.child(muted("Waiting for your answer · queue on hold"));
        }
        if !t.notice.is_empty() {
            area = area.child(muted(t.notice.clone()));
        }
        if let Some(start) = t.shake
            && !cx.reduce_motion()
        {
            let progress = start.elapsed().as_secs_f32() / 0.18;
            if progress < 1. {
                let offset = 4. * (1. - progress) * (progress * std::f32::consts::TAU * 2.).sin();
                compose = compose.relative().left(px(offset));
                window.request_animation_frame();
            }
        }
        area = area
            .children(self.command_choices(t, cx))
            .children(self.smart_context(t, cx))
            .children(self.selection_prompt(t, cx))
            .children(self.reply_preview(t, t.reply_to, None, cx))
            .child(
                col()
                    .when(!t.busy, |el| el.child(self.context_bar(t, cx)))
                    .when(t.busy, |el| {
                        el.when_some(t.folder_name(), |el, name| {
                            el.child(
                                row()
                                    .gap(px(6.))
                                    .px(px(12.))
                                    .py(px(4.))
                                    .child(icon("folder", MUTED))
                                    .child(label(name, FG, 13.).truncate()),
                            )
                        })
                    })
                    .child(compose),
            );
        col().child(
            div()
                .id("composer-height")
                .max_h(px((height - 110.).max(176.)))
                .overflow_y_scroll()
                .child(area),
        )
    }
    fn permission_card(
        &self,
        request: &Arc<ai::chat_cli::permissions::Prompt>,
        cx: &mut Context<Self>,
    ) -> Div {
        use ai::chat_cli::permissions::Decision;
        if request.answered() {
            return muted("Sending decision…");
        }
        if let Some(question) = request.question() {
            return self.native_question_card(request, question, cx);
        }
        let mut actions = row().gap(px(6.)).flex_wrap();
        for (i, (title, decision)) in [
            (request.allow_label(), Decision::Once),
            ("Allow command for this chat", Decision::Chat),
            ("Deny", Decision::Deny),
            ("Full access for this chat", Decision::FullAccess),
        ]
        .into_iter()
        .enumerate()
        {
            if !request.bash() && matches!(decision, Decision::FullAccess | Decision::Chat) {
                continue;
            }
            let prompt = request.clone();
            actions = actions.child(
                (if i == 0 {
                    submit(title, self.accent, false)
                } else {
                    button(title)
                })
                .when(decision == Decision::FullAccess, |el| {
                    el.text_color(rgb(RED))
                })
                .id(("bash-permission", i))
                .on_click(cx.listener(move |b, _, _, cx| {
                    let thread = b.conversation();
                    if thread
                        .partial
                        .permission
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(p, &prompt))
                        && thread
                            .cancel
                            .as_ref()
                            .is_some_and(|c| !c.load(Ordering::Relaxed))
                    {
                        if prompt.answer(decision) && decision == Decision::FullAccess {
                            b.chat_mut().full_access = true;
                            b.save_chat();
                        }
                        cx.notify();
                    }
                })),
            );
        }
        let mut options = request.input.clone();
        let options = options.as_object_mut().unwrap();
        let command = if request.bash() {
            options.remove("description");
            options
                .remove("command")
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        } else {
            let text = serde_json::to_string_pretty(&options).unwrap_or_default();
            options.clear();
            text
        };
        let code = command.chars().fold(String::new(), |mut s, ch| {
            if (ch.is_control() && !matches!(ch, '\n' | '\t'))
                || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                s.extend(ch.escape_unicode());
            } else {
                s.push(ch);
            }
            s
        });
        col().flex_none().gap(px(7.)).p(px(12.)).rounded(px(CARD_RADIUS))
            .border_1().border_color(rgb(GOLD)).bg(rgb(SURFACE))
            .child(heading(request.title.clone()).whitespace_normal())
            .child(muted(request.cwd.display().to_string()))
            .child(div().id(gpui::SharedString::from(format!("permission-command-{}", request.id))).max_h(px(150.)).overflow_scroll()
                .font_family("Geist Mono").text_size(px(13.)).line_height(px(19.))
                .child(code))
            .when(!options.is_empty(), |el| el.child(muted(json!(options).to_string())))
            .when(request.bash(), |el| el.child(muted("Command approval covers these exact options here until Diffy closes. Full access allows all commands immediately, including access to files outside the worktree, credentials, network and Git publishing. It stays on until you turn it off with the shield.").whitespace_normal()))
            .child(actions)
    }

    pub(super) fn scroll_chat_end(&self) {
        if let Some(page) = self.tabs.current() {
            let scroll = &page.scroll;
            self.conversation()
                .studio
                .track
                .borrow_mut()
                .go(timeline::Goal::End);
            scroll.set_offset(gpui::point(px(0.), -scroll.max_offset().y));
            scroll.scroll_to_bottom()
        }
    }
    fn recent_chat_row(&self, chat: &Thread, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = chat.id;
        let agent =
            chat.mode == Mode::Agent || chat.tree.as_ref().is_some_and(|tree| !tree.direct());
        let has_work = agent || chat.tree.is_some();
        let mut info = col().flex_1().min_w_0().gap(px(5.)).child(
            row()
                .gap(px(8.))
                .min_w_0()
                .child(label(chat.title.clone(), FG, 14.).min_w_0().truncate())
                .when(agent, |el| {
                    el.child(badge(self.accent.light, "Agent".into()).flex_none())
                })
                .when(has_work && !self.compact, |el| {
                    el.child(chat.status_label())
                }),
        );
        if has_work {
            if self.compact {
                info = info.child(chat.status_label());
            }
            if let Some(repo) = chat.worktree_label() {
                info = info.child(
                    label(repo.clone(), MUTED, 12.)
                        .font_family("Geist Mono")
                        .truncate()
                        .id(("recent-project", id))
                        .side_tip(format!("recent-project-{id}"), self, cx, || {
                            tooltip_panel().child(label(repo, FG, 13.)).when_some(
                                chat.tree.as_ref(),
                                |el, tree| {
                                    el.child(
                                        label(tree.path.display().to_string(), MUTED, 12.)
                                            .whitespace_normal(),
                                    )
                                },
                            )
                        }),
                );
            }
            if let Some(step) = chat.agent_activity() {
                info = info.child(
                    label(activity_label(step).to_owned(), self.accent.light, 12.).truncate(),
                );
            }
        }
        row()
            .id(("recent", id))
            .on_drag(flow::Source::Chat(id), flow::drag)
            .p(px(12.))
            .gap(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(HOVER)))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                    b.chat.menu_position = e.position;
                    b.chat.target_id = id;
                    b.chat.draft.menu = "recent";
                    cx.stop_propagation();
                    cx.notify()
                }),
            )
            .child(icon("discussion", MUTED))
            .child(info)
            .when(!has_work, |el| {
                el.when(chat.busy, |el| el.child(dot(self.accent.light)))
                    .when_some(chat.worktree_label(), |el, name| {
                        el.child(label(name, DIM, 12.).max_w(px(180.)).truncate())
                    })
            })
            .when_some(chat.tree.as_ref(), |el, tree| {
                el.child(self.changes_button(id, tree, "View changes", cx))
            })
            .child(icon("right", DIM))
            .on_tab_click(cx, move |b, mode, cx| b.open_chat(id, mode, cx))
    }

    fn recent_menu(&self, chat: &Thread, cx: &mut Context<Self>) -> Div {
        let id = chat.id;
        let mut menu = context_list("recent-menu").on_mouse_down_out(cx.listener(|b, _, _, cx| {
            if b.chat.draft.menu == "recent" {
                b.chat.draft.menu = "";
                cx.notify();
            }
        }));
        for (key, caption, url) in [
            ("issue", "Open issue", &chat.origin_issue),
            ("pr", "Open PR", &chat.pr),
        ] {
            if !url.is_empty() {
                let url = url.clone();
                menu = menu.child(
                    context_option(key, key, caption)
                        .on_middle(cx, {
                            let url = url.clone();
                            move |b, cx| b.open_target(&url, TabMode::Background, cx)
                        })
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.chat.draft.menu = "";
                            b.open_target(&url, TabMode::Foreground, cx);
                            cx.notify();
                        })),
                );
            }
        }
        for (key, glyph, caption) in [
            ("rename", "pencil", "Rename"),
            ("delete", "trash", "Delete"),
        ] {
            let disabled = key == "delete" && chat.busy;
            menu = menu.child(
                context_option(key, glyph, caption)
                    .when(disabled, |el| el.opacity(0.45).cursor_default())
                    .when(!disabled, |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| b.chat_action(id, key, cx)))
                    }),
            );
        }
        context_popup(self.chat.menu_position, menu)
    }
    fn chat_action(&mut self, id: u64, action: &str, cx: &mut Context<Self>) {
        self.chat_mut().menu = "";
        self.chat.target_id = id;
        let Some(t) = self.chat.get_mut(id) else {
            return;
        };
        match action {
            "delete" if !t.busy => {
                self.panel = "delete-chat".into();
            }
            "rename" => {
                self.chat.rename = t.title.clone();
                self.panel = "rename-chat".into();
                self.autofocus = Some(Field::ChatTitle);
            }
            _ => {}
        }
        cx.notify();
    }
    pub(crate) fn confirm_chat_name(&mut self, cx: &mut Context<Self>) {
        let name = title(&self.chat.rename);
        if self.panel != "rename-chat" || name.is_empty() {
            return;
        }
        let id = self.chat.target_id;
        if let Some(t) = self.chat.get_mut(id) {
            t.title = name.clone();
            self.tabs.rename_chat(id, name);
            self.save_chat();
        }
        self.action("close", cx);
    }
    pub(crate) fn rename_chat_panel(&self, cx: &mut Context<Self>) -> Div {
        let panel = dialog_card()
            .w(px(440.))
            .child(heading("Rename chat"))
            .child(self.input(Field::ChatTitle))
            .child(
                dialog_footer()
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel-name")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        submit("Save", self.accent, false)
                            .id("save-name")
                            .when(self.chat.rename.trim().is_empty(), |el| {
                                el.opacity(0.45).cursor_default()
                            })
                            .on_click(cx.listener(|b, _, _, cx| b.confirm_chat_name(cx))),
                    ),
            );
        centered_dialog(panel, cx)
    }
    pub(crate) fn delete_chat_panel(&self, cx: &mut Context<Self>) -> Div {
        let id = self.chat.target_id;
        let Some(t) = self.chat.get(id) else {
            return div();
        };
        let panel = dialog_card()
            .w(px(440.))
            .child(heading("Delete chat?"))
            .child(label(t.title.clone(), FG, 14.).truncate())
            .child(muted(
                "This permanently deletes the local conversation history.",
            ))
            .when_some(t.tree.as_ref().filter(|tree| !tree.direct()), |el, tree| {
                el.child(muted(format!(
                    "Diffy will remove the worktree if clean and backed up. The local branch stays. Worktree: {}",
                    tree.path.display()
                )))
            })
            .child(
                dialog_footer()
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel-delete-chat")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        button_base().child("Delete chat")
                            .id("confirm-delete-chat")
                            .text_color(rgb(0xffffff))
                            .bg(rgb(0x902d2a))
                            .hover(|s| s.bg(rgb(0xb13734)))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                if b.panel != "delete-chat" || b.chat.target_id != id {
                                    return;
                                }
                                b.action("close", cx);
                                b.delete_chat_with_worktree(id, cx);
                                cx.notify()
                            })),
                    ),
            );
        centered_dialog(panel, cx)
    }
    pub(super) fn chat_icon(
        &self,
        key: &'static str,
        glyph: &'static str,
        title: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        ghost()
            .size(px(28.))
            .px_0()
            .id(key)
            .child(icon(glyph, MUTED).size(px(15.)))
            .side_tip(key, self, cx, || tooltip_label(title, FG))
            .on_click(cx.listener(move |b, _, _, cx| {
                let id = b.conversation().id;
                b.hover_tip(key, false, cx);
                b.chat_action(id, key, cx);
            }))
    }
    pub(crate) fn chat_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        let mut page = col().w_full().max_w(px(820.)).mx_auto().gap(px(16.));
        if let Some(message) = self.chat.unreadable {
            page = page.child(error_notice(message));
        }
        if self.tabs.chat_id().is_some() && t.id == 0 {
            return page.child(muted(
                "This conversation is unavailable. Open Chat to start another.",
            ));
        }
        if t.id == 0 {
            page = page.child(
                col()
                    .items_center()
                    .mt(px(56.))
                    .gap(px(12.))
                    .child(pip::welcome(
                        self.accent,
                        !t.prompt.is_empty(),
                        !t.files.is_empty() || !t.links.is_empty(),
                        cx.reduce_motion(),
                    ))
                    .child(
                        label("How can I help?", FG, 24.)
                            .line_height(px(32.))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(muted("Type / for commands")),
            );
            let mut examples = row().gap(px(8.)).flex_wrap().justify_center();
            for (i, (caption, prompt)) in [
                (
                    "Explore",
                    "Explain how this code works and highlight the important dependencies.",
                ),
                ("Build", "Implement the following change: "),
                (
                    "Review",
                    "Identify risks and missing tests in the selected code.",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let symbol = ["review-tab", "pencil", "shield"][i];
                examples = examples.child(motion::section(
                    div().child(
                        button_base()
                            .border_1()
                            .border_color(rgb(LINE))
                            .bg(rgb(SURFACE))
                            .hover(|s| {
                                s.bg(rgb(self.accent.dark))
                                    .border_color(rgb(self.accent.light))
                            })
                            .id(("sample", i))
                            .child(icon(symbol, self.accent.light).size(px(14.)))
                            .child(caption)
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.chat_mut().mode = if i == 1 { Mode::Agent } else { Mode::Ask };
                                if i != 1 {
                                    b.chat_mut().compare_model = None;
                                }
                                b.chat_mut().prompt = prompt.into();
                                b.autofocus = Some(Field::Prompt);
                                cx.notify();
                            })),
                    ),
                    i + 1,
                ));
            }
            page = page.child(examples);
            let threads = &self.chat.store.threads;
            if !threads.is_empty() {
                page = page.child(section_title("Recent chats", threads.len()).mt(px(18.)));
                let mut list = card();
                for chat in threads {
                    list = list.child(self.recent_chat_row(chat, cx));
                }
                page = page.child(list);
            }
            if t.menu == "recent"
                && let Some(chat) = self.chat.get(self.chat.target_id)
            {
                page = page.child(self.recent_menu(chat, cx));
            }
            return page;
        }
        page.child(self.timeline(t, cx))
    }
}

#[test]
fn chat_sources_are_filtered_by_picker() {
    assert_eq!(
        source_url("org/issues#12", Some(true)).as_deref(),
        Some("https://github.com/org/issues/pull/12")
    );
    assert_eq!(
        source_url("https://github.com/a/r/actions/runs/10#summary", None).as_deref(),
        Some("https://github.com/a/r/actions/runs/10")
    );
    assert_eq!(
        source_url("a/r/commit/abcdef1#diff-123", None).as_deref(),
        Some("https://github.com/a/r/commit/abcdef1")
    );
    assert!(source_url("a/r/issues/12#issuecomment-1", Some(true)).is_none());
    assert_eq!(
        source_url("a/r#12", Some(true)).as_deref(),
        Some("https://github.com/a/r/pull/12")
    );
    assert_eq!(
        source_url("a/r#12", Some(false)).as_deref(),
        Some("https://github.com/a/r/issues/12")
    );
    assert!(source_url("https://github.com/a/r/issues/12", Some(true)).is_none());
    assert!(source_url("https://github.com/a/r/pull/12", Some(false)).is_none());
    assert!(source_url("a/r", Some(true)).is_none());
    assert!(source_url("a/r/actions/runs/10", None).is_some());
}

#[derive(Default)]
struct Table {
    align: Vec<pulldown_cmark::Alignment>,
    rows: Vec<Vec<String>>,
    cell: String,
    link: Option<String>,
}
pub(super) fn component_table(
    board: &Board,
    key: &str,
    columns: &[String],
    rows: impl Iterator<Item = Vec<String>>,
    cx: &mut Context<Board>,
) -> Div {
    let mut table = Table::new(vec![pulldown_cmark::Alignment::None; columns.len()]);
    table.rows.push(columns.to_vec());
    table.rows.extend(rows);
    table.render(board, key, cx)
}

impl Table {
    fn new(align: Vec<pulldown_cmark::Alignment>) -> Self {
        Self {
            align,
            ..Self::default()
        }
    }
    fn push(&mut self, event: pulldown_cmark::Event<'_>) {
        use pulldown_cmark::{Event, Tag, TagEnd};
        match event {
            Event::Start(Tag::TableHead | Tag::TableRow) => self.rows.push(vec![]),
            Event::Start(Tag::TableCell) => self.cell.clear(),
            Event::Start(Tag::Link { dest_url, .. }) => {
                self.link = Some(dest_url.into_string());
                self.cell.push('[');
            }
            Event::End(TagEnd::Link) => {
                if let Some(url) = self.link.take() {
                    self.cell.push_str(&format!("]({url})"));
                }
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = self.rows.last_mut() {
                    row.push(std::mem::take(&mut self.cell))
                }
            }
            Event::Text(text) => self.cell.push_str(&text),
            Event::Code(text) => self.cell.push_str(&format!("`{text}`")),
            Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) => self.cell.push_str("**"),
            Event::Start(Tag::Emphasis) | Event::End(TagEnd::Emphasis) => self.cell.push('*'),
            Event::SoftBreak | Event::HardBreak => self.cell.push('\n'),
            Event::InlineHtml(tag) if matches!(tag.as_ref(), "<br>" | "<br/>" | "<br />") => {
                self.cell.push('\n')
            }
            _ => {}
        }
    }
    fn render(&self, board: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        use pulldown_cmark::Alignment;
        let mut grid = col()
            .min_w(px(140. * self.align.len() as f32))
            .w_full()
            .flex_none();
        for (i, cells) in self.rows.iter().enumerate() {
            let mut line = div()
                .flex()
                .flex_none()
                .items_stretch()
                .when(i == 0, |el| {
                    el.bg(rgb(SURFACE)).font_weight(FontWeight::SEMIBOLD)
                })
                .when(i > 0, |el| el.border_t_1().border_color(rgb(LINE)));
            for (j, align) in self.align.iter().enumerate() {
                let content = cells.get(j).map(String::as_str).unwrap_or_default();
                let cell = col()
                    .min_w_0()
                    .flex_1()
                    .px(px(10.))
                    .py(px(7.))
                    .whitespace_normal()
                    .when(j > 0, |el| el.border_l_1().border_color(rgb(LINE)))
                    .when(*align == Alignment::Center, |el| el.text_center())
                    .when(*align == Alignment::Right, |el| el.text_right())
                    .child(markdown::selectable(
                        board,
                        &format!("{key}-{i}-{j}"),
                        content,
                        None,
                        cx,
                    ));
                line = line.child(cell);
            }
            grid = if cx.reduce_motion() || i > 20 {
                grid.child(line)
            } else {
                grid.child(motion::row_entry(i, line))
            };
        }
        card().min_w_0().w_full().child(
            div()
                .id(gpui::SharedString::from(key.to_owned()))
                .overflow_x_scroll()
                .child(grid),
        )
    }
}
#[test]
fn markdown_table_keeps_headers_empty_cells_and_escaped_pipes() {
    use pulldown_cmark::{Options, Parser};
    let mut table = Table::default();
    for event in Parser::new_ext(
        "| A | B |\n|---|---:|\n| a\\|b | |\n| `x` | 2 |",
        Options::ENABLE_TABLES,
    ) {
        table.push(event);
    }
    assert_eq!(table.rows, [["A", "B"], ["a|b", ""], ["`x`", "2"]]);
}

struct EffortDrag;
impl gpui::Render for EffortDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn effort_stop(x: f32, width: f32, count: usize) -> usize {
    ((x / width.max(1.) * count as f32) as usize).min(count - 1)
}

#[test]
fn effort_slider_snaps_and_clamps() {
    for count in [2, 5, 8] {
        assert_eq!(effort_stop(-20., 320., count), 0);
        for i in 0..count {
            assert_eq!(
                effort_stop((i as f32 + 0.5) * 320. / count as f32, 320., count),
                i
            );
        }
        assert_eq!(effort_stop(340., 320., count), count - 1);
    }
}

#[derive(IntoElement)]
struct EffortTrack {
    count: usize,
    selected: usize,
    accent: settings::Accent,
}
impl RenderOnce for EffortTrack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::{cell::Cell, time::Instant};
        let target = self.selected as f32 / (self.count - 1).max(1) as f32;
        let now = Instant::now();
        let state = window.use_state(cx, |_, _| Cell::new((target, target, now)));
        let state = state.read(cx);
        let (from, to, start) = state.get();
        let t = (now.duration_since(start).as_secs_f32() / 0.15).min(1.);
        let progress = if cx.reduce_motion() {
            target
        } else {
            to + (from - to) * (1. - t).powi(3)
        };
        if to != target {
            state.set((progress, target, now));
        }
        if progress != target {
            window.request_animation_frame();
        }
        let color = motion::blend(MUTED, self.accent.light, progress);
        let inset = gpui::relative(0.5 / self.count as f32);
        let radius = 6. + 2. * progress;
        let mut track = div()
            .absolute()
            .left(inset)
            .right(inset)
            .top(px(13.))
            .h(px(4.))
            .rounded_full()
            .bg(rgb(CONTROL_LINE))
            .child(
                div()
                    .h_full()
                    .w(gpui::relative(progress))
                    .rounded_full()
                    .bg(color),
            );
        for i in 0..self.count {
            let pos = i as f32 / (self.count - 1).max(1) as f32;
            track = track.child(
                div()
                    .absolute()
                    .left(gpui::relative(pos))
                    .ml(px(-4.))
                    .top(px(-2.))
                    .size(px(8.))
                    .rounded_full()
                    .bg(if pos <= progress { color } else { rgb(DIM) }),
            );
        }
        track.child(
            div()
                .absolute()
                .left(gpui::relative(progress))
                .ml(px(-radius))
                .top(px(2. - radius))
                .size(px(2. * radius))
                .rounded_full()
                .border_2()
                .border_color(rgb(FG))
                .bg(color),
        )
    }
}
