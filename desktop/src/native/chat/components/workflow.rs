use super::*;
use gpui::{PathBuilder, canvas, fill, point, relative};
use graph::COLORS;

#[derive(Deserialize)]
pub(super) struct Progress {
    label: String,
    value: f64,
    total: f64,
}
impl Progress {
    pub(super) fn valid(&self) -> bool {
        named(&self.label) && self.total > 0. && (0.0..=self.total).contains(&self.value)
    }
    pub(super) fn render(&self, b: &Board, _: &str, _: &mut Context<Board>) -> Div {
        let f = (self.value / self.total) as f32;
        tile()
            .child(
                line()
                    .child(title(self.label.clone()))
                    .child(caption(format!("{} / {}", self.value, self.total)))
                    .child(badge(format!("{:.0}%", 100. * f), b.accent.light)),
            )
            .child(progress(f, b.accent.light))
    }
}
#[derive(Deserialize)]
pub(super) struct Kanban {
    columns: Vec<Lane>,
}
#[derive(Deserialize)]
struct Lane {
    label: String,
    items: Vec<String>,
}
impl Kanban {
    pub(super) fn valid(&self) -> bool {
        (1..=8).contains(&self.columns.len())
            && self.columns.iter().map(|l| l.items.len()).sum::<usize>() <= 64
            && self
                .columns
                .iter()
                .all(|l| named(&l.label) && l.items.iter().all(|s| named(s)))
    }
    pub(super) fn render(&self, _: &Board, key: &str, _: &mut Context<Board>) -> Div {
        let mut board = line()
            .items_start()
            .id(element_id(key))
            .overflow_x_scroll()
            .pb(px(6.));
        for (i, l) in self.columns.iter().enumerate() {
            let mut lane = stack().min_w(px(144.)).flex_1().child(
                line()
                    .child(dot(COLORS[i]))
                    .child(title(l.label.clone()))
                    .child(badge(l.items.len().to_string(), MUTED)),
            );
            for s in &l.items {
                lane = lane.child(tile().child(caption(s.clone()).text_color(rgb(FG))));
            }
            board = board.child(lane);
        }
        stack().child(board)
    }
}
#[derive(Deserialize)]
pub(super) struct Sequence {
    actors: Vec<String>,
    items: Vec<Arrow>,
}
#[derive(Deserialize)]
struct Arrow {
    from: usize,
    to: usize,
    label: String,
}
impl Sequence {
    pub(super) fn valid(&self) -> bool {
        (2..=8).contains(&self.actors.len())
            && self.actors.iter().all(|a| named(a))
            && valid_items(&self.items, |a| {
                a.from < self.actors.len() && a.to < self.actors.len() && named(&a.label)
            })
    }
    pub(super) fn render(&self, _: &Board, key: &str, _: &mut Context<Board>) -> Div {
        let n = self.actors.len() as f32;
        let mut heads = row();
        for (i, name) in self.actors.iter().enumerate() {
            heads = heads.child(
                row()
                    .w(relative(1. / n))
                    .justify_center()
                    .child(badge(name.clone(), COLORS[i])),
            );
        }
        let mut diagram = col().min_w(px(n * 110.)).child(heads);
        for a in &self.items {
            let c = COLORS[a.from];
            let mut r = div().relative().pt(px(10.)).pb(px(8.));
            for i in 0..self.actors.len() {
                r = r.child(
                    div()
                        .absolute()
                        .h_full()
                        .top_0()
                        .left(relative((i as f32 + 0.5) / n))
                        .w(px(1.))
                        .bg(rgb(CONTROL_LINE)),
                );
            }
            let left = (a.from.min(a.to) as f32 + if a.from == a.to { 0. } else { 0.5 }) / n;
            let width = a.from.abs_diff(a.to).max(1) as f32 / n;
            let mut arrow = row();
            if a.from == a.to {
                arrow = arrow.justify_center().child(label("↻", c, 14.));
            } else {
                if a.from > a.to {
                    arrow = arrow.child(label("◀", c, 10.));
                }
                arrow = arrow.child(div().flex_1().h(px(1.5)).bg(rgb(c)));
                if a.from < a.to {
                    arrow = arrow.child(label("▶", c, 10.));
                }
            }
            diagram = diagram.child(
                r.child(
                    col()
                        .relative()
                        .ml(relative(left))
                        .w(relative(width))
                        .child(caption(a.label.clone()).text_center().bg(rgb(SURFACE)))
                        .child(arrow),
                ),
            );
        }
        tile().child(div().id(element_id(key)).overflow_x_scroll().child(diagram))
    }
}

#[derive(Deserialize)]
pub(super) struct RepoCard {
    repo: String,
    detail: Option<String>,
}

fn valid_repo(repo: &str) -> bool {
    projects::valid(repo)
        && repo
            .split('/')
            .all(|s| !matches!(s, "." | "..") && named(s))
}

fn github_tile(
    key: &str,
    path: String,
    detail: Option<&str>,
    header: Div,
    cx: &mut Context<Board>,
) -> Div {
    let url = format!("https://github.com/{path}");
    let mut body = tile().gap(px(5.)).child(header);
    if let Some(text) = detail {
        body = body.child(caption(text.to_owned()));
    }
    col().child(
        body.id(element_id(key))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(HOVER)))
            .on_click(cx.listener(move |b, _, _, cx| {
                if cfg!(windows) {
                    b.chat_mut().inspector.open_url(url.clone());
                    cx.notify();
                } else {
                    cx.open_url(&url);
                }
            })),
    )
}

impl RepoCard {
    pub(super) fn valid(&self) -> bool {
        valid_repo(&self.repo)
    }
    pub(super) fn render(&self, key: &str, cx: &mut Context<Board>) -> Div {
        let header = line()
            .child(badge("Repo", MUTED))
            .child(title(self.repo.clone()))
            .child(icon("open-external", DIM));
        github_tile(key, self.repo.clone(), self.detail.as_deref(), header, cx)
    }
}

#[derive(Deserialize)]
pub(super) struct Github {
    repo: String,
    number: u64,
    title: String,
    state: String,
    detail: Option<String>,
}
impl Github {
    pub(super) fn valid(&self) -> bool {
        self.number > 0 && named(&self.title) && named(&self.state) && valid_repo(&self.repo)
    }
    pub(super) fn render(
        &self,
        kind: &Widget,
        _: &Board,
        key: &str,
        cx: &mut Context<Board>,
    ) -> Div {
        let (name, path) = if matches!(kind, Widget::Issue(_)) {
            ("Issue", "issues")
        } else {
            ("PR", "pull")
        };
        let color = match self.state.as_str() {
            "open" => GREEN,
            "merged" => COLORS[1],
            "closed" => RED,
            _ => MUTED,
        };
        let header = stack()
            .gap(px(5.))
            .child(
                line()
                    .child(badge(format!("{name} #{}", self.number), color))
                    .child(
                        label(self.repo.clone(), MUTED, 12.)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(badge(self.state.clone(), color))
                    .child(icon("open-external", DIM)),
            )
            .child(title(self.title.clone()).flex_none());
        github_tile(
            key,
            format!("{}/{path}/{}", self.repo, self.number),
            self.detail.as_deref(),
            header,
            cx,
        )
    }
}

#[derive(Deserialize)]
pub(super) struct Activity {
    items: Vec<EventItem>,
}
#[derive(Deserialize)]
struct EventItem {
    label: String,
    detail: Option<String>,
    state: Option<Phase>,
    log: Option<String>,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
    Stopped,
}
impl Activity {
    pub(super) fn valid(&self) -> bool {
        valid_items(&self.items, |e| {
            named(&e.label) && e.log.as_ref().is_none_or(|s| s.lines().count() <= 500)
        })
    }
    pub(super) fn render(
        &self,
        kind: &Widget,
        b: &Board,
        key: &str,
        cx: &mut Context<Board>,
    ) -> Div {
        let mut out = stack();
        let connected = matches!(kind, Widget::Timeline(_) | Widget::Pipeline(_));
        let name = match kind {
            Widget::Agentstatus(_) => "Agents",
            Widget::Docker(_) => "Docker",
            Widget::Pipeline(_) => "Pipeline",
            _ => "Timeline",
        };
        let done = self
            .items
            .iter()
            .filter(|e| matches!(e.state, Some(Phase::Done)))
            .count();
        out = out.child(
            line()
                .child(title(name))
                .child(badge(self.items.len().to_string(), MUTED)),
        );
        if matches!(kind, Widget::Pipeline(_)) {
            out = out.child(progress(done as f32 / self.items.len() as f32, GREEN));
        }
        for (i, e) in self.items.iter().enumerate() {
            let (s, c) = match e.state {
                Some(Phase::Pending) => ("Pending", DIM),
                Some(Phase::Running) => (
                    "Running",
                    if matches!(kind, Widget::Docker(_)) {
                        GREEN
                    } else {
                        b.accent.light
                    },
                ),
                Some(Phase::Done) => ("Done", GREEN),
                Some(Phase::Failed) => ("Failed", RED),
                Some(Phase::Skipped) => ("Skipped", GOLD),
                Some(Phase::Stopped) => ("Stopped", DIM),
                None => ("", b.accent.light),
            };
            let mut head = line().child(dot(c)).child(title(e.label.clone()));
            if !s.is_empty() {
                head = head.child(badge(s, c));
            }
            let mut body = stack();
            if let Some(detail) = &e.detail {
                body = body.child(caption(detail.clone()));
            }
            if let Some(log) = &e.log {
                let k = format!("{key}-log-{i}");
                if !b.conversation().inspector.collapsed.contains(&k) {
                    body = body.child(
                        Widget::Code {
                            text: log.clone(),
                            language: "Log".into(),
                        }
                        .render(b, &format!("{k}-code"), cx),
                    );
                }
                body = fold(k, head, body, b, cx);
            } else {
                body = stack().child(head).child(body);
            }
            out = out.child(if connected {
                body.border_l_2().border_color(tinted(c, 128)).pl(px(10.))
            } else {
                tile().child(body)
            });
        }
        out
    }
}

#[derive(Deserialize)]
pub(super) struct History {
    items: Vec<Revision>,
}
#[derive(Deserialize)]
struct Revision {
    hash: String,
    label: String,
    branch: String,
    #[serde(default)]
    parents: Vec<String>,
}
impl History {
    pub(super) fn valid(&self) -> bool {
        let mut seen = HashSet::new();
        let mut branches = HashSet::new();
        let hash =
            |s: &str| (4..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit());
        !self.items.is_empty()
            && self.items.len() <= 64
            && self.items.iter().all(|r| {
                branches.insert(&r.branch);
                hash(&r.hash)
                    && named(&r.label)
                    && named(&r.branch)
                    && seen.insert(&r.hash)
                    && r.parents.len() <= 8
                    && r.parents.iter().all(|p| hash(p) && !seen.contains(p))
            })
            && branches.len() <= 8
    }
    pub(super) fn render(&self, _: &Board, key: &str, _: &mut Context<Board>) -> Div {
        let mut branches = vec![];
        let mut nodes = vec![];
        let mut rows = col().min_w(px(180.)).flex_1();
        for r in &self.items {
            let lane = branches
                .iter()
                .position(|v| *v == &r.branch)
                .unwrap_or_else(|| {
                    branches.push(&r.branch);
                    branches.len() - 1
                });
            nodes.push(lane);
            rows = rows.child(
                col()
                    .h(px(52.))
                    .justify_center()
                    .child(
                        line().child(badge(r.branch.clone(), COLORS[lane])).child(
                            label(r.hash[..r.hash.len().min(8)].to_owned(), MUTED, 11.)
                                .font_family("Geist Mono"),
                        ),
                    )
                    .child(label(r.label.clone(), FG, 12.).truncate()),
            );
        }
        let mut edges = vec![];
        for (i, r) in self.items.iter().enumerate() {
            for parent in &r.parents {
                let to = self.items.iter().position(|r| &r.hash == parent);
                edges.push((i, to));
            }
        }
        let count = nodes.len();
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let at =
                    |lane: usize, y: f32| bounds.origin + point(px(10. + lane as f32 * 17.), px(y));
                let y = |i: usize| 26. + 52. * i as f32;
                for &(i, to) in &edges {
                    let mut path = PathBuilder::stroke(px(2.));
                    path.move_to(at(nodes[i], y(i)));
                    let lane = to.map_or(nodes[i], |j| nodes[j]);
                    path.line_to(at(lane, y(i) + 24.));
                    path.line_to(at(lane, to.map_or(count as f32 * 52., y)));
                    if let Ok(p) = path.build() {
                        window.paint_path(p, tinted(COLORS[lane], 175));
                    }
                }
                for (i, &lane) in nodes.iter().enumerate() {
                    for (r, c) in [(7., SURFACE), (5., COLORS[lane]), (2., SURFACE)] {
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    at(lane, y(i)) - point(px(r), px(r)),
                                    size(px(2. * r), px(2. * r)),
                                ),
                                rgb(c),
                            )
                            .corner_radii(px(r)),
                        );
                    }
                }
            },
        )
        .w(px(17. * branches.len() as f32 + 4.))
        .h(px(count as f32 * 52.))
        .flex_none();
        tile().child(
            line()
                .id(element_id(key))
                .overflow_x_scroll()
                .child(plot)
                .child(rows),
        )
    }
}
