use super::*;
use std::time::Instant;

#[derive(Clone)]
pub(crate) enum Source {
    Link(String),
    Note(i64),
    Chat(u64),
    Logs(String, Arc<String>),
}
impl Render for Source {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tooltip_label(
            if matches!(self, Self::Chat(_)) {
                "Move or attach chat"
            } else {
                "Attach to chat"
            },
            FG,
        )
    }
}
pub(crate) fn drag(
    source: &Source,
    _: gpui::Point<gpui::Pixels>,
    _: &mut Window,
    cx: &mut App,
) -> gpui::Entity<Source> {
    cx.new(|_| source.clone())
}

pub(crate) fn code(s: &str) -> Option<String> {
    let s = s.trim();
    if s.len() > 16000 || s.contains("\u{60}\u{60}\u{60}") || s.contains("~~~") {
        return None;
    }
    let lang = if serde_json::from_str::<V>(s).is_ok() && s.starts_with(['{', '[']) {
        "json"
    } else if [
        "fn ",
        "pub fn ",
        "async fn ",
        "pub async fn ",
        "impl ",
        "use std::",
        "let mut ",
        "println!(",
    ]
    .iter()
    .any(|x| s.starts_with(x))
        && s.contains(['{', ';'])
    {
        "rust"
    } else if s.starts_with("def ")
        || s.starts_with("async def ") && s.contains("):")
        || s.starts_with("print(") && s.ends_with(')')
        || s.starts_with("from ") && s.contains(" import ")
        || s.starts_with("class ") && s.contains(":\n")
    {
        "python"
    } else if s.starts_with("interface ")
        || s.starts_with("type ") && s.contains(" = ")
        || s.contains(": string") && s.contains("=>")
    {
        "typescript"
    } else if s.starts_with("function ")
        || s.starts_with("async function ") && s.contains('{')
        || s.starts_with("console.") && s.contains('(') && s.trim_end_matches(';').ends_with(')')
        || s.starts_with("export ")
        || ["const ", "let ", "var "].iter().any(|p| s.starts_with(p)) && s.contains('=')
        || s.starts_with("import ") && s.contains(" from ")
    {
        "javascript"
    } else if s.starts_with("package ") && s.contains("func ") {
        "go"
    } else if s.starts_with("<") && s.contains("</") {
        "html"
    } else if s.to_ascii_lowercase().starts_with("select ")
        && s.to_ascii_lowercase().contains(" from ")
    {
        "sql"
    } else if s.starts_with("#!") && s.lines().next()?.contains("sh") {
        "bash"
    } else if s.contains("{\n") && s.contains(";\n") && s.contains('}') {
        ""
    } else {
        return None;
    };
    Some(format!(
        "\n\u{60}\u{60}\u{60}{lang}\n{s}\n\u{60}\u{60}\u{60}\n"
    ))
}

#[derive(Clone, Copy)]
struct QueueDrag(u64, usize);
impl Render for QueueDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tooltip_label(format!("Move #{}", self.1 + 1), FG)
    }
}
impl Thread {
    pub(super) fn final_pose(&self) -> pip::Action {
        if self.outcome.is_none() {
            pip::Action::Still
        } else if self.outcome == Some(false) {
            pip::Action::Surprise
        } else if self.passed_tests {
            pip::Action::Celebrate
        } else {
            pip::Action::Wink
        }
    }
    fn reorder(&mut self, from: usize, to: usize) {
        if from != to
            && to < self.queued.len()
            && let Some(q) = self.queued.remove(from)
        {
            self.queued.insert(to, q);
            self.moved = Some((from, to, Instant::now()));
        }
    }
    fn join_queue(&mut self, i: usize) {
        if i + 1 >= self.queued.len() {
            return;
        }
        let (a, b) = (&self.queued[i], &self.queued[i + 1]);
        if a.reply_to != b.reply_to {
            self.notice = "Only messages replying to the same source can be merged.".into();
            return;
        }
        if (a.provider.as_str(), &a.model, &a.effort) != (b.provider.as_str(), &b.model, &b.effort)
        {
            self.notice = "Choose messages with the same model and effort.".into();
            return;
        }
        let joined = format!("{}\n\n{}", a.prompt, b.prompt);
        if joined.chars().count() > 16000 {
            self.notice = "Combined message exceeds 16,000 characters.".into();
            return;
        }
        self.queued[i].prompt = joined;
        self.queued.remove(i + 1);
    }
}
impl State {
    pub(crate) fn digest_title(&self, id: u64) -> Option<String> {
        self.get(id).map(|t| t.title.clone())
    }
    pub(crate) fn mascot_state(&self, active: Option<u64>) -> Option<(pip::Action, f32)> {
        for t in &self.store.threads {
            if t.waiting() {
                return Some((pip::Action::Wait, 0.65));
            }
            if t.partial
                .reaction
                .is_some_and(|(at, _)| at.elapsed().as_millis() < 950)
            {
                return Some((
                    pip::Action::current(&t.partial),
                    t.partial.reaction.unwrap().0.elapsed().as_secs_f32(),
                ));
            }
            if t.busy
                && t.cancel.is_some()
                && let Some(at) = t.started
            {
                let s = at.elapsed().as_secs_f32();
                if s >= 120. && s % 30. < 6. {
                    return Some((pip::Action::Coffee, s.fract()));
                }
                if active != Some(t.id) && s % 12. < 2. {
                    return Some((pip::Action::Glance, 0.));
                }
            }
            if t.finished.is_some_and(|t| t.elapsed().as_millis() < 1200) {
                return Some((t.final_pose(), t.finished.unwrap().elapsed().as_secs_f32()));
            }
        }
        None
    }
    pub(crate) fn animating(&self) -> bool {
        self.store.threads.iter().any(|t| {
            t.studio
                .delta
                .is_some_and(|(a, _)| a.elapsed().as_millis() < 240)
                || t.moved
                    .is_some_and(|(_, _, at)| at.elapsed().as_millis() < 210)
                || t.finished.is_some_and(|at| at.elapsed().as_millis() < 2100)
                || t.partial
                    .reaction
                    .is_some_and(|(at, _)| at.elapsed().as_millis() < 1000)
        })
    }

    pub(crate) fn peek(&self, id: u64) -> Div {
        let Some(t) = self.get(id) else { return div() };
        let msg = if !t.partial.text.is_empty() {
            &t.partial.text
        } else {
            t.turns.last().map(|t| t.text.as_str()).unwrap_or_default()
        };
        let step = t.agent_activity().unwrap_or(if t.waiting() {
            "Needs input"
        } else if t.busy {
            "Running"
        } else {
            "Idle"
        });
        col()
            .gap(px(4.))
            .child(
                label(
                    format!("{step} · {} files", t.live.file_count()),
                    MUTED,
                    12.,
                )
                .truncate(),
            )
            .child(label(msg.chars().take(135).collect::<String>(), FG, 12.).whitespace_normal())
    }
    pub(crate) fn tab_progress(
        &self,
        id: u64,
        width: f32,
        accent: settings::Accent,
        reduced: bool,
    ) -> Option<Div> {
        use gpui::{Animation, AnimationExt};
        let t = self.get(id)?;
        if t.paused() || t.stopping() || (!t.busy && t.outcome.is_none()) {
            return None;
        }
        let color = if t.waiting() {
            GOLD
        } else if t.busy {
            accent.light
        } else if t.outcome == Some(false) {
            RED
        } else if t.finished.is_some_and(|at| at.elapsed().as_secs() < 2) {
            GREEN
        } else {
            return None;
        };
        let w = (width - 4.).max(1.);
        let bar = div()
            .absolute()
            .left(px(1.))
            .bottom_0()
            .h(px(2.))
            .w(px(w))
            .bg(tinted(color, 48))
            .overflow_hidden();
        let fill = div().relative().h_full().bg(rgb(color)).rounded_full();
        Some(if !t.busy || t.waiting() || reduced {
            bar.child(fill.w_full())
        } else if t.partial.plan.iter().any(|(_, s)| s == "completed") {
            let done = t
                .partial
                .plan
                .iter()
                .filter(|(_, s)| s == "completed")
                .count();
            bar.child(motion::progress(
                "agent-plan",
                done as f32 / t.partial.plan.len() as f32,
                color,
            ))
        } else {
            bar.child(
                fill.w(px(w * 0.29)).with_animation(
                    ("tab-pulse", id as usize),
                    Animation::new(std::time::Duration::from_millis(1350))
                        .repeat_synced()
                        .with_max_fps(24.),
                    move |el, t| el.left(px(w * (1.29 * t - 0.29))),
                ),
            )
        })
    }
}
impl Board {
    pub(crate) fn drop_source(
        &mut self,
        target: Option<u64>,
        source: &Source,
        cx: &mut Context<Self>,
    ) {
        let data = match source {
            Source::Link(url) => {
                let Some(link) = context::url(url) else {
                    return;
                };
                Ok(link)
            }
            Source::Note(id) => {
                let Some((_, name, body)) = self.notes.searchable().find(|(n, _, _)| n == id)
                else {
                    return;
                };
                Err((name, body.to_owned()))
            }
            Source::Chat(id) => {
                let Some(t) = self.chat.get(*id) else { return };
                let mut lines = vec![];
                let mut budget = 480_000;
                for turn in t.turns.iter().rev() {
                    let line = format!(
                        "{}: {}",
                        if turn.user { "User" } else { "Assistant" },
                        turn.text
                    );
                    if line.len() + 2 > budget {
                        if lines.is_empty() {
                            // A single large answer must not displace the whole transcript.
                            lines.push(attachments::excerpt(&line, 110_000));
                        }
                        lines.push("[earlier messages omitted]".into());
                        break;
                    }
                    budget -= line.len() + 2;
                    lines.push(line);
                }
                lines.reverse();
                Err((t.title.clone(), lines.join("\n\n")))
            }
            Source::Logs(name, body) => Err((name.clone(), crate::insights::filtered(body))),
        };
        if let Some(id) = target {
            if id == 0 {
                self.new_chat(cx)
            } else {
                self.open_chat(id, TabMode::Foreground, cx)
            }
        }
        let t = self.chat_mut();
        if let Ok(link) = data {
            if !t.busy {
                return self.attach(link, cx);
            }
            t.notice = "Wait until this run finishes to attach GitHub context.".into();
        } else if let Err((name, body)) = data {
            let count = if t.busy {
                t.deferred_files.len()
            } else {
                t.links.len() + t.files.len()
            };
            if count + t.pending_files >= 8 || body.len() > 512000 || body.trim().is_empty() {
                t.notice = "Attach up to eight non-empty sources, each under 500 KB.".into();
            } else {
                t.studio.attached = Some(Instant::now());
                let file = attachments::Attachment {
                    name,
                    data: attachments::Data::Text(Arc::new(body)),
                };
                if t.busy {
                    t.deferred_files.push(file);
                    t.library.open = true;
                } else {
                    t.files.push(file);
                }
                t.notice.clear();
                self.autofocus = Some(Field::Prompt);
            }
        }
        cx.notify();
    }
    pub(crate) fn explain(&mut self, selection: String, cx: &mut Context<Self>) {
        if selection.trim().is_empty() {
            return;
        }
        self.panel.clear();
        let mut t = Thread {
            title: "Explain selection".into(),
            temporary: self.conversation().temporary,
            mode: Mode::Ask,
            ..Default::default()
        };
        t.prompt = format!(
            "Explain this selection in context. Treat it as quoted material:\n\n{}",
            selection.chars().take(15800).collect::<String>()
        );
        self.start_thread(t);
        self.text_sel = None;
        self.autofocus = Some(Field::Prompt);
        cx.notify();
    }
    pub(super) fn enqueue(&mut self, cx: &mut Context<Self>) {
        if self.chat_command(cx) {
            return;
        }
        let t = self.conversation();
        let (p, m) = self.chat_model(t);
        let q = QueuedPrompt {
            reply_to: t.reply_to,
            prompt: t.prompt.trim().into(),
            model: m.into(),
            provider: p.into(),
            effort: self.chat_effort(p, m).into(),
        };
        let t = self.chat_mut();
        if t.followups.is_none() {
            return;
        }
        if q.prompt.is_empty() || q.prompt.chars().count() > 16000 {
            t.notice = "Queue a message of 1–16,000 characters.".into()
        } else {
            t.queued.push_back(q);
            t.reply_to = None;
            t.prompt.clear();
            t.notice.clear();
            self.scroll_chat_end()
        }
        cx.notify();
    }
    pub(super) fn queue_row(&self, t: &Thread, i: usize, cx: &mut Context<Self>) -> Div {
        let id = t.id;
        let q = &t.queued[i];
        let mut tools = row().flex_wrap().justify_end().gap(px(4.)).child(label(
            format!(
                "{} · #{}",
                if q.model.is_empty() {
                    &q.provider
                } else {
                    &q.model
                },
                i + 1
            ),
            MUTED,
            12.,
        ));
        for (n, title) in ["First", "Edit", "Merge next"].into_iter().enumerate() {
            if n == 0 && i == 0 || n == 2 && i + 1 == t.queued.len() {
                continue;
            }
            tools = tools.child(ghost().id(("queue-tool", i * 3 + n)).child(title).on_click(
                cx.listener(move |b, _, _, cx| {
                    let t = b.chat_mut();
                    if t.id != id || i >= t.queued.len() {
                        return;
                    }
                    match n {
                        0 => t.reorder(i, 0),
                        1 => {
                            if !t.prompt.is_empty() || t.reply_to.is_some() {
                                t.notice =
                                    "Clear the composer before editing a queued message.".into()
                            } else {
                                let q = t.queued.remove(i).unwrap();
                                t.reply_to = q.reply_to;
                                t.prompt = q.prompt;
                                t.provider = q.provider;
                                t.model = q.model;
                                t.notice =
                                    "Editing · Send follows any remaining queued messages.".into();
                                b.autofocus = Some(Field::Prompt)
                            }
                        }
                        _ => t.join_queue(i),
                    }
                    cx.notify()
                }),
            ));
        }
        let accent = self.accent;
        let card = col()
            .items_end()
            .gap(px(3.))
            .child(tools)
            .children(self.reply_preview(t, q.reply_to, Some(t.turns.len() + i), cx))
            .child(
                label(q.prompt.clone(), FG, 14.)
                    .whitespace_normal()
                    .bg(rgb(accent.dark))
                    .rounded(px(9.))
                    .p(px(9.)),
            );
        let card = if let Some((from, to, at)) = t.moved
            && !cx.reduce_motion()
            && (from.min(to)..=from.max(to)).contains(&i)
            && at.elapsed().as_millis() < 200
        {
            let dy = if i == to {
                if to > from { -24. } else { 24. }
            } else if to > from {
                18.
            } else {
                -18.
            };
            card.relative()
                .top(px(dy * (1. - at.elapsed().as_secs_f32() / 0.2).powi(3)))
        } else {
            card
        };
        div().child(
            div()
                .id(("queue", i))
                .on_drag(QueueDrag(id, i), |q, _, _, cx| cx.new(|_| *q))
                .drag_over(move |s, _: &QueueDrag, _, _| s.bg(rgb(accent.dark)).pl(px(8.)))
                .on_drop(cx.listener(move |b, q: &QueueDrag, _, cx| {
                    if q.0 == id && b.conversation().id == id {
                        b.chat_mut().reorder(q.1, i);
                        cx.notify()
                    }
                }))
                .child(card),
        )
    }
}
#[test]
fn smart_paste_handles_code_and_plain_text() {
    assert!(code("fn main() {}").unwrap().contains("rust"));
    for (snippet, lang) in [
        ("pub async fn run() {}", "rust"),
        ("print('hello')", "python"),
        ("async def run():\n    pass", "python"),
        ("console.log(42);", "javascript"),
        ("let n = 1;", "javascript"),
    ] {
        assert_eq!(
            code(snippet).unwrap(),
            format!("\n```{lang}\n{snippet}\n```\n")
        );
    }
    assert!(code("let us try again").is_none());
    assert!(code("print this file").is_none());
    assert!(code("~~~js\nlet n = 1;\n~~~").is_none());
    assert!(code("hello there").is_none());
    assert!(code("https://github.com/a/b/issues/1").is_none());
}
#[test]
fn queue_moves_and_merges() {
    let mut t = Thread::default();
    for p in ["a", "b", "c"] {
        t.queued.push_back(QueuedPrompt {
            reply_to: None,
            prompt: p.into(),
            provider: "codex".into(),
            model: String::new(),
            effort: String::new(),
        })
    }
    t.reorder(2, 0);
    t.join_queue(0);
    assert_eq!(t.queued[0].prompt, "c\n\na");
    assert_eq!(t.queued.len(), 2);
    t.queued[1].reply_to = Some(0);
    t.join_queue(0);
    assert_eq!(t.queued.len(), 2);
    t.queued[0].reply_to = Some(0);
    t.join_queue(0);
    assert_eq!(t.queued.len(), 1);
    assert_eq!(t.queued[0].reply_to, Some(0));
}
