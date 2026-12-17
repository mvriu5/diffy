use super::*;

pub(super) fn named(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 1024
}
pub(super) fn valid_items<T>(items: &[T], valid: impl Fn(&T) -> bool) -> bool {
    (1..=64).contains(&items.len()) && items.iter().all(valid)
}
pub(super) fn stack() -> Div {
    col().gap(px(7.)).flex_none().min_w_0()
}
pub(super) fn tile() -> Div {
    stack()
        .gap(px(8.))
        .rounded(px(10.))
        .bg(rgb(SURFACE))
        .p(px(12.))
}
pub(super) fn line() -> Div {
    row().min_w_0().gap(px(7.)).flex_none()
}
pub(super) fn title(s: impl Into<gpui::SharedString>) -> Div {
    label(s, FG, 13.)
        .font_weight(FontWeight::MEDIUM)
        .flex_1()
        .min_w_0()
        .whitespace_normal()
}
pub(super) fn caption(s: impl Into<gpui::SharedString>) -> Div {
    label(s, MUTED, 12.).whitespace_normal()
}
pub(super) fn badge(s: impl Into<gpui::SharedString>, color: u32) -> Div {
    label(s, color, 11.)
        .px(px(6.))
        .py(px(2.))
        .rounded_full()
        .bg(tinted(color, 24))
        .max_w_full()
        .truncate()
}
pub(super) fn fold(
    key: String,
    head: Div,
    body: Div,
    board: &Board,
    cx: &mut Context<Board>,
) -> Div {
    let closed = board.conversation().inspector.collapsed.contains(&key);
    stack()
        .gap(px(3.))
        .child(
            line()
                .id(element_id(&key))
                .cursor_pointer()
                .rounded(px(4.))
                .hover(|s| s.bg(rgb(HOVER)))
                .child(label(if closed { "▸" } else { "▾" }, MUTED, 13.))
                .child(head.flex_1().min_w_0())
                .on_click(cx.listener(move |b, _, _, cx| {
                    toggle(&mut b.chat_mut().inspector.collapsed, &key);
                    cx.notify();
                })),
        )
        .when(!closed, |s| s.child(body.pl(px(12.))))
}

#[derive(Deserialize)]
pub(super) struct FileEntry {
    path: String,
    status: Option<FileStatus>,
    added: Option<u32>,
    removed: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}
fn parts(path: &str) -> impl Iterator<Item = &str> {
    path.split(['/', '\\'])
}
pub(super) fn valid_files(items: &[FileEntry]) -> bool {
    let mut paths = HashSet::new();
    valid_items(items, |f| {
        named(&f.path)
            && parts(&f.path).count() <= 16
            && parts(&f.path).all(|p| named(p) && !matches!(p, "." | "..") && !p.contains(':'))
    }) && items
        .iter()
        .all(|f| paths.insert(f.path.replace('\\', "/")))
}
#[derive(Default)]
struct Folder<'a> {
    dirs: BTreeMap<&'a str, Folder<'a>>,
    files: BTreeMap<&'a str, &'a FileEntry>,
}
impl Folder<'_> {
    fn view(&self, key: &str, b: &Board, cx: &mut Context<Board>) -> Div {
        let mut out = stack().gap(px(4.));
        for (name, dir) in &self.dirs {
            let k = format!("{key}/{name}");
            out = out.child(fold(
                k.clone(),
                line()
                    .child(icon("folder", b.accent.light))
                    .child(label(name.to_string(), FG, 13.).truncate()),
                dir.view(&k, b, cx)
                    .ml(px(7.))
                    .border_l_1()
                    .border_color(rgb(LINE)),
                b,
                cx,
            ));
        }
        for (name, f) in &self.files {
            let mut r = line().pl(px(12.)).child(
                title(name.to_string())
                    .font_family("Geist Mono")
                    .text_size(px(12.)),
            );
            if let Some(n) = f.added {
                r = r.child(label(format!("+{n}"), GREEN, 11.));
            }
            if let Some(n) = f.removed {
                r = r.child(label(format!("−{n}"), RED, 11.));
            }
            if let Some(status) = &f.status {
                let (s, c) = match status {
                    FileStatus::Added => ("A", GREEN),
                    FileStatus::Deleted => ("D", RED),
                    FileStatus::Modified => ("M", GOLD),
                    FileStatus::Renamed => ("R", b.accent.light),
                };
                r = r.child(badge(s, c));
            }
            out = out.child(r);
        }
        out
    }
}
pub(super) fn files(items: &[FileEntry], b: &Board, key: &str, cx: &mut Context<Board>) -> Div {
    let mut root = Folder::default();
    for f in items {
        let mut dir = &mut root;
        let mut path = parts(&f.path).peekable();
        while let Some(p) = path.next() {
            if path.peek().is_none() {
                dir.files.insert(p, f);
                break;
            }
            dir = dir.dirs.entry(p).or_default();
        }
    }
    tile()
        .child(
            line()
                .child(title("Files"))
                .child(badge(items.len().to_string(), b.accent.light)),
        )
        .child(root.view(key, b, cx))
}

#[derive(Deserialize)]
pub(super) struct TestResult {
    pub(super) name: String,
    state: TestState,
    error: Option<String>,
}
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum TestState {
    Passed,
    Failed,
    Skipped,
    Running,
    Pending,
}
impl TestState {
    fn style(self) -> (&'static str, u32) {
        match self {
            Self::Passed => ("Passed", GREEN),
            Self::Failed => ("Failed", RED),
            Self::Skipped => ("Skipped", GOLD),
            Self::Running => ("Running", 0x65aaff),
            Self::Pending => ("Pending", DIM),
        }
    }
}
pub(super) fn tests_view(
    items: &[TestResult],
    b: &Board,
    key: &str,
    cx: &mut Context<Board>,
) -> Div {
    let mut counts = line().flex_wrap();
    let mut bar = row().h(px(5.)).rounded_full().overflow_hidden();
    for state in [
        TestState::Passed,
        TestState::Failed,
        TestState::Skipped,
        TestState::Running,
        TestState::Pending,
    ] {
        let n = items.iter().filter(|t| t.state == state).count();
        if n == 0 {
            continue;
        }
        let (s, c) = state.style();
        counts = counts.child(badge(format!("{n} {s}"), c));
        bar = bar.child(
            div()
                .h_full()
                .bg(rgb(c))
                .w(gpui::relative(n as f32 / items.len() as f32)),
        );
    }
    let completed = items
        .iter()
        .filter(|t| !matches!(t.state, TestState::Running | TestState::Pending))
        .count();
    let mut out = tile()
        .child(
            line()
                .child(title("Tests"))
                .child(caption(format!("{completed} / {}", items.len())))
                .when(completed < items.len(), |el| {
                    el.child(Refresh::loading(14.))
                }),
        )
        .child(bar)
        .child(counts);
    for (i, t) in items.iter().enumerate() {
        let (s, c) = t.state.style();
        let head = line()
            .when(t.state == TestState::Passed, |el| {
                el.child(motion::tick(GREEN))
            })
            .when(t.state != TestState::Passed, |el| el.child(dot(c)))
            .child(title(t.name.clone()))
            .child(label(s, c, 11.));
        out = out.child(if let Some(e) = &t.error {
            fold(
                format!("{key}-error-{i}"),
                head,
                caption(e.clone()).font_family("Geist Mono"),
                b,
                cx,
            )
        } else {
            head
        });
    }
    out
}
#[derive(Deserialize)]
pub(super) struct Diagnostic {
    pub(super) path: String,
    pub(super) line: Option<u32>,
    pub(super) column: Option<u32>,
    severity: Severity,
    pub(super) message: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Severity {
    Info,
    Warning,
    Error,
}
pub(super) fn diagnostics(
    items: &[Diagnostic],
    b: &Board,
    key: &str,
    cx: &mut Context<Board>,
) -> Div {
    let mut out = stack();
    for (i, d) in items.iter().enumerate() {
        let (s, c) = match d.severity {
            Severity::Info => ("Info", b.accent.light),
            Severity::Warning => ("Warning", GOLD),
            Severity::Error => ("Error", RED),
        };
        let mut pos = d.path.clone();
        for n in [d.line, d.column].into_iter().flatten() {
            pos.push_str(&format!(":{n}"));
        }
        let copy = format!("{key}-location-{i}");
        out = out.child(
            tile()
                .border_l_2()
                .border_color(rgb(c))
                .child(
                    line()
                        .child(badge(s, c))
                        .child(caption(pos.clone()).flex_1().min_w_0())
                        .child(b.copy_button(copy.clone(), pos, element_id(&copy), cx)),
                )
                .child(caption(d.message.clone()).text_color(rgb(FG))),
        );
    }
    out
}
#[derive(Deserialize)]
pub(super) struct Dependency {
    pub(super) name: String,
    pub(super) current: String,
    pub(super) latest: String,
    #[serde(default)]
    breaking: bool,
}
pub(super) fn dependencies(items: &[Dependency]) -> Div {
    let mut out = stack();
    for d in items {
        let (s, c) = if d.current == d.latest {
            ("Current", GREEN)
        } else if d.breaking {
            ("Breaking", RED)
        } else {
            ("Update", GOLD)
        };
        out = out.child(
            tile()
                .child(line().child(title(d.name.clone())).child(badge(s, c)))
                .child(
                    caption(if d.current == d.latest {
                        d.current.clone()
                    } else {
                        format!("{}  →  {}", d.current, d.latest)
                    })
                    .font_family("Geist Mono"),
                ),
        );
    }
    out
}
#[derive(Deserialize)]
pub(super) struct Benchmark {
    label: String,
    before: f64,
    after: f64,
    #[serde(default)]
    unit: String,
    #[serde(default)]
    higher_is_better: bool,
}
impl Benchmark {
    pub(super) fn valid(&self) -> bool {
        named(&self.label)
            && self.unit.len() <= 32
            && [self.before, self.after]
                .iter()
                .all(|v| (0.0..=1e15).contains(v))
    }
    fn change(&self) -> Option<f64> {
        let delta = (self.after / self.before - 1.) * 100.;
        delta.is_finite().then_some(delta)
    }
}
pub(super) fn benchmarks(items: &[Benchmark]) -> Div {
    let mut out = stack();
    for m in items {
        let c = if m.before == m.after {
            MUTED
        } else if (m.after > m.before) == m.higher_is_better {
            GREEN
        } else {
            RED
        };
        let max = m.before.max(m.after);
        let mut section = tile().child(
            line().child(title(m.label.clone())).child(badge(
                m.change()
                    .map_or_else(|| "—".into(), |v| format!("{v:+.1}%")),
                c,
            )),
        );
        for (name, v, color) in [("Before", m.before, DIM), ("After", m.after, c)] {
            section = section.child(
                line()
                    .child(label(name, MUTED, 11.).w(px(40.)))
                    .child(progress(if max > 0. { (v / max) as f32 } else { 0. }, color).flex_1())
                    .child(
                        label(format!("{v}{}", m.unit), color, 12.)
                            .max_w_full()
                            .truncate(),
                    ),
            );
        }
        out = out.child(section);
    }
    out
}
