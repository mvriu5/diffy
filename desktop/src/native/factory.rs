use super::*;
use chat::factory::{Action, Agent};
use std::time::{Duration, Instant};
mod avatars;
mod office;
use avatars::NAMES;

const COLORS: [u32; 8] = [
    0xffaa70, 0x93e895, 0xdfa6ff, 0xf5c4db, 0xffdb79, 0x93caff, 0x79f0db, 0xb7afff,
];
fn action_color(action: Action) -> u32 {
    match action {
        Action::Wait => GOLD,
        Action::Error => RED,
        Action::Idle => DIM,
        _ => GREEN,
    }
}
fn agent_popover(a: &Agent, title: String, color: u32, demo: bool) -> Div {
    // Side tips are measured with MaxContent. Give wrapped text a definite width
    // during measurement as well as paint, and keep each entry in its own bounds.
    let mut panel = tooltip_panel()
        .w(px(380.))
        .py(px(9.))
        .gap(px(5.))
        .child(
            label(title, color, 14.)
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
        .child(
            label(a.title.clone(), FG, 13.)
                .w_full()
                .flex_none()
                .line_height(px(18.))
                .whitespace_normal()
                .line_clamp(2),
        );
    if let Some((current, previous)) = a.steps.split_last() {
        panel = panel.child(
            label(current.clone(), action_color(a.action), 12.)
                .w_full()
                .flex_none()
                .line_height(px(18.))
                .whitespace_normal()
                .line_clamp(3),
        );
        if !previous.is_empty() {
            panel = panel.child(div().h(px(1.)).bg(rgb(CONTROL_LINE))).children(
                previous.iter().rev().take(5).map(|step| {
                    label(step.clone(), MUTED, 12.)
                        .w_full()
                        .flex_none()
                        .line_height(px(17.))
                        .truncate()
                }),
            );
        }
    }
    panel.when(!demo, |el| {
        el.child(label("Double-click to open chat", MUTED, 11.))
    })
}

// A logical unit is two pixels at the default zoom. Keep rasterized artwork
// between animation frames, independently of the changing agent positions.
type RoomKey = (i32, i32, bool, Option<bool>);

#[derive(Default)]
struct Artwork {
    room: Option<(RoomKey, image::RgbaImage)>,
    sprites: HashMap<String, image::RgbaImage>,
}

fn rasterize(svg: &str) -> image::RgbaImage {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("factory artwork");
    let size = tree.size().to_int_size();
    let mut pixels = tiny_skia::Pixmap::new(2 * size.width(), 2 * size.height()).unwrap();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(2., 2.),
        &mut pixels.as_mut(),
    );
    // resvg uses premultiplied alpha, image::overlay expects straight RGBA.
    for pixel in pixels.data_mut().as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        if alpha != 0 && alpha != 255 {
            for value in &mut pixel[..3] {
                *value = (*value as u16 * 255 / alpha as u16) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(pixels.width(), pixels.height(), pixels.take()).unwrap()
}

struct Canvas<'a>(image::RgbaImage, &'a mut HashMap<String, image::RgbaImage>);
impl Canvas<'_> {
    fn blit(&mut self, x: i32, y: i32, texture: &image::RgbaImage) {
        image::imageops::overlay(&mut self.0, texture, i64::from(x * 2), i64::from(y * 2));
    }
    fn sprite(&mut self, x: i32, y: i32, svg: &str) {
        if !self.1.contains_key(svg) {
            self.1.insert(svg.into(), rasterize(svg));
        }
        image::imageops::overlay(
            &mut self.0,
            &self.1[svg],
            i64::from(x * 2),
            i64::from(y * 2),
        );
    }
    fn pixel(&mut self, x: i32, y: i32, color: u32) {
        self.rect(x, y, 1, 1, color)
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let (x, y, w, h) = (2 * x, 2 * y, 2 * w, 2 * h);
        let width = self.0.width() as i32;
        let x0 = x.max(0);
        let x1 = (x + w).min(width);
        if x1 <= x0 {
            return;
        }
        let [_, r, g, b] = color.to_be_bytes();
        let bottom = (y + h).min(self.0.height() as i32);
        let bytes = self.0.as_mut();
        for row in y.max(0)..bottom {
            let start = ((row * width + x0) * 4) as usize;
            let end = ((row * width + x1) * 4) as usize;
            for pixel in bytes[start..end].as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&[r, g, b, 255])
            }
        }
    }
}

#[derive(Clone)]
struct Seat {
    index: usize,
    kind: usize,
    x: i32,
    y: i32,
    person: (i32, i32),
}
struct Scene {
    canvas: image::RgbaImage,
    seats: Vec<Seat>,
}
fn kind(agent: &Agent) -> usize {
    agent.id.parse::<usize>().unwrap_or_else(|_| {
        agent
            .id
            .bytes()
            .fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize))
    }) % 8
}

#[derive(Default)]
struct Cast {
    finished: HashMap<String, u64>,
    kinds: HashMap<String, usize>,
}

impl Cast {
    fn update(&mut self, agents: &[Agent], tick: u64) {
        self.finished.retain(|id, _| {
            agents
                .iter()
                .any(|a| &a.id == id && a.action == Action::Done)
        });
        self.kinds
            .retain(|id, _| agents.iter().any(|a| &a.id == id));
        let mut used: HashSet<_> = self.kinds.values().copied().collect();
        for a in agents {
            if a.action == Action::Done {
                self.finished.entry(a.id.clone()).or_insert(tick);
            }
            self.kinds.entry(a.id.clone()).or_insert_with(|| {
                let first = kind(a);
                (0..8)
                    .map(|i| (first + i) % 8)
                    .find(|k| used.insert(*k))
                    .unwrap_or(first)
            });
        }
    }
}

// Keep a full keyboard and monitor between neighbors. At a typical laptop
// width this fits the eight demo desks in two rows, including their labels.
fn desk_columns(width: i32) -> usize {
    ((width - 12) / 122).max(1) as usize
}

fn scene(
    agents: &[Agent],
    (w, h): (i32, i32),
    tick: u64,
    night: bool,
    ci: Option<bool>,
    cast: &Cast,
    art: &mut Artwork,
) -> Scene {
    let finished = &cast.finished;
    let key = (w, h, night, ci);
    if art.room.as_ref().is_none_or(|(k, _)| *k != key) {
        art.room = Some((key, office::room(w, h, night, ci)));
    }
    let mut c = Canvas(art.room.as_ref().unwrap().1.clone(), &mut art.sprites);
    let columns = desk_columns(w);
    let rows = agents.len().div_ceil(columns).max(2);
    let mut seats = Vec::new();
    for (index, a) in agents.iter().enumerate() {
        let k = cast.kinds[&a.id];
        let start = index / columns * columns;
        let count = (agents.len() - start).min(columns) as i32;
        let x =
            w / 2 + ((index % columns) as i32 * 2 + 1 - count) * (w - 12) / (2 * columns as i32);
        let y = 72 + (2 * (index / columns) as i32 + 1) * (h - 72) / (2 * rows as i32) - 3;
        seats.push(Seat {
            index,
            kind: k,
            x,
            y,
            person: (x, y),
        });
    }
    for seat in &seats {
        if let Some(parent) = &agents[seat.index].parent
            && let Some(p) = seats.iter().find(|p| agents[p.index].id == *parent)
        {
            let color = COLORS[p.kind];
            let line = seat.y - 48;
            for x in (p.x.min(seat.x)..p.x.max(seat.x)).step_by(4) {
                c.rect(x, line, 2, 1, color)
            }
            for y in (line.min(p.y - 48)..line.max(p.y - 48)).step_by(4) {
                c.pixel(p.x, y, color)
            }
            c.rect(p.x - 2, p.y - 50, 5, 5, color);
            c.rect(seat.x - 1, line - 1, 3, 3, color);
            c.rect(seat.x, line, 1, 5, color);
        }
    }
    let mut coffee = 0;
    for seat in &mut seats {
        let Seat {
            x,
            y,
            kind: k,
            index,
            ..
        } = *seat;
        let a = &agents[index];
        let phase = tick + k as u64 * 5;
        let elapsed = finished
            .get(&a.id)
            .map(|t| tick.saturating_sub(*t))
            .unwrap_or(0);
        let leave = a.action == Action::Done && elapsed > 12;
        office::chair(&mut c, x, y);
        if !leave {
            avatars::draw(&mut c, x, y, k, a.action, phase, false);
        }
        office::desk(
            &mut c,
            x,
            y,
            k,
            phase,
            !matches!(a.action, Action::Done | Action::Error | Action::Idle),
        );
        if !leave {
            avatars::draw_paws(&mut c, x, y, k, a.action, phase);
        } else {
            let dest = (w - 52 - (coffee % 4) * 32, 83 + (coffee / 4) * 24);
            coffee += 1;
            let t = (elapsed - 12).min(42) as i32;
            // Walk around the desk, up the aisle and along the back wall.
            let aisle = x + 61;
            seat.person = match t {
                0..=7 => (x + 61 * t / 7, y),
                8..=24 => (aisle, y + (dest.1 - y) * (t - 7) / 17),
                _ => (aisle + (dest.0 - aisle) * (t - 24) / 18, dest.1),
            };
        }
    }
    for s in &seats {
        if s.person != (s.x, s.y) {
            let walking = tick.saturating_sub(finished[&agents[s.index].id]) < 54;
            avatars::draw(
                &mut c,
                s.person.0,
                s.person.1,
                s.kind,
                Action::Idle,
                tick,
                walking,
            );
        }
    }
    Scene { canvas: c.0, seats }
}

fn demo_agents() -> Vec<Agent> {
    use Action::*;
    [
        (
            "diffy",
            "Implement tab groups",
            Write,
            "Editing tabs.rs",
            None,
        ),
        (
            "diffy",
            "Review tab history",
            Read,
            "Reading split.rs",
            Some("0"),
        ),
        (
            "diffy",
            "Add regression tests",
            Test,
            "Running cargo test",
            Some("0"),
        ),
        (
            "payload-cms",
            "Update icon picker",
            Think,
            "Planning changes",
            None,
        ),
        (
            "diffy",
            "Refactor sidebar",
            Wait,
            "Waiting for approval",
            None,
        ),
        (
            "diffy",
            "Polish notifications",
            Run,
            "Running cargo check",
            None,
        ),
        (
            "payload-cms",
            "Prepare release",
            Spawn,
            "Starting subagent",
            None,
        ),
        (
            "payload-cms",
            "Check dependencies",
            Done,
            "Completed",
            Some("6"),
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (repo, title, action, step, parent))| Agent {
        id: i.to_string(),
        chat: i as u64,
        diff: match i {
            0 => Some((84, 16)),
            2 => Some((37, 2)),
            5 => Some((23, 8)),
            7 => Some((6, 3)),
            _ => None,
        },
        parent: parent.map(String::from),
        repo: repo.into(),
        title: title.into(),
        action,
        steps: vec!["Read project structure".into(), step.into()],
    })
    .collect()
}

#[derive(Default)]
pub(super) struct State {
    pub(super) demo: bool,
    zoom: i32,
    start: Option<Instant>,
    pending: bool,
    cast: Cast,
    latest: HashMap<String, String>,
    feed: std::collections::VecDeque<String>,
    frame: Option<CachedFrame>,
    art: Artwork,
}

type CachedFrame = (u64, i32, i32, Arc<gpui::RenderImage>, Vec<Seat>);

fn grouped(mut agents: Vec<Agent>) -> Vec<Agent> {
    agents.sort_by_key(|a| (a.repo.clone(), a.chat));
    let mut result = Vec::new();
    while !agents.is_empty() {
        let index = agents.iter().position(|a| a.parent.is_none()).unwrap_or(0);
        result.push(agents.remove(index));
        let mut i = result.len() - 1;
        while i < result.len() {
            let id = result[i].id.clone();
            while let Some(j) = agents.iter().position(|a| a.parent.as_ref() == Some(&id)) {
                result.push(agents.remove(j));
            }
            i += 1;
        }
    }
    result
}

#[test]
fn factory_refreshes_the_wall_display_without_moving_agents() {
    let mut agents = demo_agents();
    agents[0].action = Action::Error;
    let mut cast = Cast::default();
    cast.update(&agents, 0);
    let mut art = Artwork::default();
    let mut frame = |ci| scene(&agents, (460, 426), 0, true, Some(ci), &cast, &mut art);
    let passing = frame(true);
    let failing = frame(false);
    assert_eq!(passing.canvas.dimensions(), (920, 852));
    assert_eq!(passing.seats.len(), agents.len());
    assert!(passing.canvas != failing.canvas);
    // At 2x, the first 156 pixels contain the windows, build display and cabinetry.
    let floor = 156 * 920 * 4;
    assert!(passing.canvas.as_raw()[floor..] == failing.canvas.as_raw()[floor..]);
}

#[test]
fn factory_keeps_characters_and_walks_finished_agents_to_coffee() {
    let mut agents = demo_agents();
    agents[1].id = "8".into();
    let mut cast = Cast::default();
    cast.update(&agents, 10);
    assert_eq!(cast.kinds.values().collect::<HashSet<_>>().len(), 8);
    let original = cast.kinds["8"];
    agents.remove(0);
    cast.update(&agents, 20);
    assert_eq!(cast.kinds["8"], original);
    let mut art = Artwork::default();
    let mut position = |tick| {
        let frame = scene(&agents, (460, 426), tick, false, None, &cast, &mut art);
        frame.seats.last().unwrap().person
    };
    assert_ne!(position(10), position(38));
    assert_eq!(position(64), (408, 83));
    agents.last_mut().unwrap().action = Action::Write;
    cast.update(&agents, 65);
    assert!(cast.finished.is_empty());
}

impl Board {
    pub(super) fn factory_view(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        use std::hash::{Hash, Hasher};
        let demo = self.factory.demo;
        let agents = if demo {
            demo_agents()
        } else {
            grouped(self.chat.factory_agents())
        };
        let reduced = cx.reduce_motion();
        let zoom = 100 + self.factory.zoom * 10;
        let scale = zoom as f32 / 50.;
        let w = (((width - 4.) / scale) as i32).clamp(460, 1400);
        let columns = desk_columns(w);
        let rows = agents.len().div_ceil(columns).max(2);
        let height = f32::from(content_size(window).height) - self.tabs.height() - 116.;
        let h = ((height / scale) as i32)
            .min(660)
            .max(72 + rows as i32 * 118);
        let night = demo || !(7..19).contains(&jiff::Zoned::now().hour());
        let ci = if demo {
            Some(true)
        } else {
            self.runs
                .first()
                .and_then(|r| match r["conclusion"].as_str() {
                    Some("success") => Some(true),
                    Some("failure" | "timed_out" | "action_required") => Some(false),
                    _ => None,
                })
        };
        let state = &mut self.factory;
        let tick = state
            .start
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_millis() as u64
            / 125;
        if !state.pending && !agents.is_empty() {
            state.pending = true;
            let executor = cx.background_executor().clone();
            cx.spawn(async move |this, cx| {
                executor
                    .timer(Duration::from_millis(if reduced { 1000 } else { 125 }))
                    .await;
                let _ = this.update(cx, |b, cx| {
                    b.factory.pending = false;
                    cx.notify()
                });
            })
            .detach();
        }
        state.cast.update(&agents, tick);
        let tick = if reduced || agents.is_empty() {
            0
        } else {
            tick
        };
        let mut hash = std::hash::DefaultHasher::new();
        (&agents, tick, night, ci, demo).hash(&mut hash);
        let key = hash.finish();
        if !state
            .frame
            .as_ref()
            .is_some_and(|f| (f.0, f.1, f.2) == (key, w, h))
        {
            let Scene { mut canvas, seats } = scene(
                &agents,
                (w, h),
                tick,
                night,
                ci,
                &state.cast,
                &mut state.art,
            );
            for p in canvas.as_mut().as_chunks_mut::<4>().0 {
                p.swap(0, 2)
            }
            let image = Arc::new(gpui::RenderImage::new([image::Frame::new(canvas)]));
            if let Some(old) = state.frame.replace((key, w, h, image, seats)) {
                cx.drop_image(old.3, Some(window));
            }
        }
        let (_, _, _, image, seats) = state.frame.as_ref().unwrap();
        let mut floor = div()
            .flex_none()
            .relative()
            .w(px(w as f32 * scale))
            .h(px(h as f32 * scale))
            .child(img(image.clone()).absolute().inset_0().size_full());
        state
            .latest
            .retain(|id, _| agents.iter().any(|a| &a.id == id));
        for s in seats.iter().rev() {
            let a = &agents[s.index];
            let step = a.steps.last().cloned().unwrap_or_default();
            if state.latest.get(&a.id) != Some(&step) {
                state.latest.insert(a.id.clone(), step.clone());
                state
                    .feed
                    .push_front(format!("{} · {}", NAMES[s.kind], step));
                state.feed.truncate(32);
            }
        }
        let events = state
            .feed
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("      ");
        let feed = state.feed.clone();
        let seats = seats.clone();
        for s in &seats {
            let a = &agents[s.index];
            let id = a.chat;
            let color = COLORS[s.kind];
            let name = NAMES[s.kind];
            let step = a.steps.last().cloned().unwrap_or_default();
            let x = s.x as f32 * scale;
            let y = s.y as f32 * scale;
            let plate_width = 236f32.min(((w - 12) / columns as i32 - 6) as f32 * scale);
            let plate = col()
                .absolute()
                .left(px(x - plate_width / 2.))
                .top(px(y + 19. * scale))
                .w(px(plate_width))
                .h(px(70.))
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(CONTROL_LINE))
                .rounded(px(CARD_RADIUS))
                .justify_center()
                .line_height(px(19.))
                .px(px(GROUP_GAP))
                .child(
                    row()
                        .gap(px(ICON_GAP))
                        .child(dot(color).size(px(7.)))
                        .child(label(name, FG, CONTROL).font_weight(FontWeight::SEMIBOLD))
                        .child(
                            label(a.repo.clone(), MUTED, META)
                                .min_w_0()
                                .flex_1()
                                .truncate(),
                        )
                        .when_some(a.diff, |el, (added, removed)| {
                            el.child(label(format!("+{added}"), GREEN, META))
                                .child(label(format!("−{removed}"), RED, META))
                        }),
                )
                .child(label(a.title.clone(), FG, CONTROL).max_w_full().truncate())
                .child(
                    row()
                        .gap(px(ICON_GAP))
                        .child(dot(action_color(a.action)).size(px(6.)))
                        .child(label(step, MUTED, META).min_w_0().truncate()),
                );
            floor = floor.child(plate);
            for (j, (ax, ay)) in [(s.x, s.y), s.person].into_iter().enumerate() {
                if j == 1 && s.person == (s.x, s.y) {
                    continue;
                }
                let bw = if j == 0 { plate_width } else { 42. * scale };
                let target = div()
                    .absolute()
                    .id(("factory-agent", s.index * 2 + j))
                    .left(px(ax as f32 * scale - bw / 2.))
                    .top(px(ay as f32 * scale - 46. * scale))
                    .w(px(bw))
                    .h(px(if j == 0 {
                        65. * scale + 70.
                    } else {
                        48. * scale
                    }))
                    .rounded(px(10.))
                    .hover(|s| s.bg(tinted(color, 0x12)))
                    .when(!demo, |el| {
                        el.cursor_pointer()
                            .on_middle(cx, move |b, cx| b.open_chat(id, TabMode::Background, cx))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                                    if e.click_count == 2 {
                                        b.open_chat(id, TabMode::Foreground, cx);
                                    }
                                }),
                            )
                    })
                    .side_tip(format!("factory-{}-{j}", a.id), self, cx, || {
                        let parent = seats
                            .iter()
                            .find(|p| Some(&agents[p.index].id) == a.parent.as_ref());
                        let title = parent.map_or_else(
                            || name.to_owned(),
                            |p| format!("{name}  /  {}’s team", NAMES[p.kind]),
                        );
                        agent_popover(a, title, color, demo)
                    });
                floor = floor.child(target);
            }
        }
        if agents.is_empty() {
            floor = floor.child(
                col()
                    .absolute()
                    .inset_0()
                    .items_center()
                    .justify_center()
                    .child(
                        col()
                            .items_center()
                            .gap(px(6.))
                            .px(px(20.))
                            .py(px(14.))
                            .bg(rgb(SURFACE))
                            .rounded(px(CARD_RADIUS))
                            .child(
                                label("The office is quiet", FG, 18.)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(label("Start a chat or open the demo above.", MUTED, 13.)),
                    ),
            );
        }
        let count = |action| agents.iter().filter(|a| a.action == action).count();
        let waiting = count(Action::Wait);
        let done = count(Action::Done);
        let errors = count(Action::Error);
        let working = agents.len() - waiting - done - errors - count(Action::Idle);
        let header = row()
            .flex_none()
            .h(px(58.))
            .px(px(22.))
            .gap(px(16.))
            .child(heading("Software Factory"))
            .child(
                button(if demo { "Exit demo" } else { "Demo" })
                    .id("factory-demo")
                    .cursor_pointer()
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.factory.demo = !b.factory.demo;
                        b.factory.cast = Cast::default();
                        b.factory.feed.clear();
                        b.factory.latest.clear();
                        cx.notify()
                    })),
            )
            .child(div().flex_1())
            .child(badge(GREEN, format!("{working} working")))
            .child(badge(GOLD, format!("{waiting} waiting")))
            .when(errors > 0, |el| {
                el.child(label(
                    format!("{errors} failed"),
                    action_color(Action::Error),
                    13.,
                ))
            })
            .child(badge(MUTED, format!("{done} done")));
        let footer = row()
            .flex_none()
            .h(px(46.))
            .px(px(22.))
            .gap(px(14.))
            .child(
                label("Live activity", FG, CONTROL)
                    .font_weight(FontWeight::MEDIUM)
                    .id("factory-feed")
                    .side_tip("factory-feed", self, cx, || {
                        tooltip_panel().children(
                            feed.iter()
                                .take(10)
                                .map(|s| label(s.clone(), FG, 12.).max_w(px(380.)).truncate()),
                        )
                    }),
            )
            .child(label(events, MUTED, 12.).flex_1().min_w_0().truncate())
            .children(
                [
                    ("factory-out", "−".to_string(), -1),
                    ("factory-scale", format!("{zoom}%"), 0),
                    ("factory-in", "+".to_string(), 1),
                ]
                .map(|(id, text, d)| {
                    ghost()
                        .child(text)
                        .id(id)
                        .cursor_pointer()
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.factory.zoom = if d == 0 {
                                0
                            } else {
                                (b.factory.zoom + d).clamp(-2, 5)
                            };
                            cx.notify()
                        }))
                }),
            );
        col()
            .size_full()
            .min_h_0()
            .bg(rgb(BG))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .id("factory-floor")
                    .overflow_scroll()
                    .bg(rgb(0x19192e))
                    .child(floor),
            )
            .child(footer)
    }
}

/// Open the real desktop shell without restoring chats or starting background sync.
#[cfg(windows)]
#[test]
#[ignore = "opens a native window for visual inspection"]
fn factory_preview_window() {
    launch(
        |window, cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            let mut board = Board {
                focus: Some(focus),
                accent: settings::Accent::named("Blue"),
                ..Default::default()
            };
            board.preferences.theme = Theme::Dark;
            board.init_fields(cx);
            board.open_factory(cx);
            board.factory.demo = true;
            board.api = Some(Arc::new(api::Backend::new(String::new()).unwrap()));
            let executor = cx.background_executor().clone();
            cx.spawn(async move |this, cx| {
                executor.timer(Duration::from_secs(18)).await;
                let _ = this.update(cx, |_, cx| cx.quit());
            })
            .detach();
            board
        },
        1320.,
        860.,
    );
}
