//! Conversation layout. Only messages near the viewport are built. The others keep
//! their last height, and corrections never move the text the reader is looking at.
use super::*;
use gpui::{AnyElement, AvailableSpace, Pixels};
use std::{cell::RefCell, ops::Range, rc::Rc, time::Instant};

const GAP: f32 = 16.;
/// Built above and below the viewport, so scrolling reveals finished content.
const OVERDRAW: f32 = 600.;
const WIDTH: f32 = 820.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Row {
    Parent,
    Message(usize),
    Preview(usize),
    /// Also the running answer, which keeps its place when it is finished.
    Answer(usize),
    Review,
    Child(u64),
    LivePreview,
    Comparison,
    Queued(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Goal {
    End,
    Turn(usize),
}

#[derive(Default)]
pub(super) struct Track {
    goal: Option<Goal>,
    heights: HashMap<Row, f32>,
    guesses: HashMap<Row, f32>,
    width: f32,
    top: Option<f32>,
    bottom: Option<f32>,
    total: f32,
    /// Position of a prompt inside its row.
    prompts: HashMap<usize, f32>,
    frame: u64,
    /// The last frame of each built row, and when it came back into view.
    seen: HashMap<Row, (u64, Option<Instant>)>,
    #[cfg(test)]
    pub everything: bool,
    #[cfg(test)]
    pub built: usize,
}
impl Track {
    pub fn go(&mut self, goal: Goal) {
        self.goal = Some(goal);
    }

    /// Entrance animations run once, not on every return to the viewport.
    fn settled(&mut self, row: Row) -> bool {
        let frame = self.frame;
        let entry = self.seen.entry(row).or_insert((frame, None));
        if entry.0 + 1 < frame {
            entry.1 = Some(Instant::now());
        }
        entry.0 = frame;
        entry.1.is_some_and(|at| at.elapsed().as_millis() < 700)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Keep,
    End,
    /// This row, with the viewport starting that far below its top edge.
    At(usize, f32),
}

struct View {
    /// Content above and below the rows.
    top: f32,
    bottom: f32,
    height: f32,
    position: f32,
    overdraw: f32,
}

fn total(heights: &[f32]) -> f32 {
    heights.iter().sum::<f32>() + GAP * heights.len().saturating_sub(1) as f32
}
fn start(heights: &[f32], row: usize) -> f32 {
    heights[..row].iter().sum::<f32>() + GAP * row as f32
}

/// Measures the rows around the viewport and returns them with the scroll position
/// that keeps the first visible row where it is.
fn arrange(
    heights: &mut [f32],
    known: &[bool],
    view: &View,
    place: Place,
    mut measure: impl FnMut(usize) -> f32,
) -> (Range<usize>, f32) {
    let count = heights.len();
    if count == 0 {
        return (0..0, view.position);
    }
    let reach = view.height + view.overdraw;
    let target = match place {
        Place::At(row, inner) => Some((row.min(count - 1), inner, false)),
        Place::Keep => {
            let (mut row, mut inner) = (0, view.position - view.top);
            while row + 1 < count && inner >= heights[row] + GAP {
                inner -= heights[row] + GAP;
                row += 1;
            }
            Some((row, inner, !known[row]))
        }
        Place::End => None,
    };
    if let Some((row, mut inner, guessed)) = target {
        let before = heights[row];
        heights[row] = measure(row);
        if guessed && inner > 0. && before > 0. {
            inner *= heights[row] / before;
        }
        let mut last = row + 1;
        let mut y = heights[row] + GAP - inner;
        while last < count && y < reach {
            heights[last] = measure(last);
            y += heights[last] + GAP;
            last += 1;
        }
        let mut first = row;
        let mut above = inner;
        while first > 0 && above < view.overdraw {
            first -= 1;
            heights[first] = measure(first);
            above += heights[first] + GAP;
        }
        let position = (view.top + start(heights, row) + inner).max(0.);
        let limit = (view.top + total(heights) + view.bottom - view.height).max(0.);
        if position <= limit + 0.5 {
            return (first..last, position);
        }
    }
    let mut first = count;
    let mut covered = view.bottom;
    while first > 0 && covered < reach {
        first -= 1;
        heights[first] = measure(first);
        covered += heights[first] + GAP;
    }
    let limit = (view.top + total(heights) + view.bottom - view.height).max(0.);
    (first..count, limit)
}

/// Live messages sent right before this position, shown inside the next answer.
fn pending(turns: &[Turn], index: usize) -> usize {
    turns[..index]
        .iter()
        .rev()
        .take_while(|t| t.user && t.sent_at.is_some())
        .count()
}

impl Board {
    fn timeline_rows(&self, t: &Thread) -> Vec<Row> {
        let mut rows = Vec::with_capacity(t.turns.len() + t.queued.len() + 4);
        if t.parent
            .as_ref()
            .is_some_and(|p| self.chat.get(p.id).is_some())
        {
            rows.push(Row::Parent);
        }
        let mut children: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
        for child in self.chat.store.threads.iter().rev() {
            if let Some(parent) = child.parent.as_ref().filter(|p| p.id == t.id) {
                children.entry(parent.turn).or_default().push(child.id);
            }
        }
        let running = t.busy && t.cancel.is_some();
        let mut first = 0;
        for (index, turn) in t.turns.iter().enumerate() {
            if turn.user && turn.sent_at.is_some() {
                continue;
            }
            if turn.user {
                // A failed or interrupted run may have no assistant response.
                rows.extend((first..=index).map(Row::Message));
                if turn.preview.is_some() && !(index + 1 == t.turns.len() && running) {
                    rows.push(Row::Preview(index));
                }
            } else {
                rows.push(Row::Answer(index));
                if t.review_draft.as_ref().is_some_and(|d| d.turn == index) {
                    rows.push(Row::Review);
                }
                rows.extend(
                    children
                        .remove(&index)
                        .into_iter()
                        .flatten()
                        .map(Row::Child),
                );
            }
            first = index + 1;
        }
        if running {
            rows.push(Row::Answer(t.turns.len()));
            if t.turns.last().is_some_and(|turn| turn.preview.is_some()) {
                rows.push(Row::LivePreview);
            }
        } else {
            rows.extend((first..t.turns.len()).map(Row::Message));
        }
        if t.comparison.is_some() {
            rows.push(Row::Comparison);
        }
        rows.extend((0..t.queued.len()).map(Row::Queued));
        rows
    }

    fn timeline_row(&self, t: &Thread, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let view = col().w_full();
        match row {
            Row::Parent => {
                let parent = t.parent.as_ref().and_then(|p| self.chat.get(p.id));
                view.children(parent.map(|chat| self.related_chat(chat, "Parent chat", cx)))
            }
            Row::Message(index) => view.child(self.user_message(t, index, cx)),
            Row::Preview(index) => view.children(
                t.turns[index]
                    .preview
                    .as_ref()
                    .map(|preview| preview.render(false)),
            ),
            Row::LivePreview => view.children(
                t.turns
                    .last()
                    .and_then(|turn| turn.preview.as_ref())
                    .map(|preview| preview.render(true)),
            ),
            Row::Answer(index) => {
                let messages = &t.turns[index - pending(&t.turns, index)..index];
                view.child(self.response(t, index, messages, cx))
            }
            Row::Review => view.children(
                t.review_draft
                    .as_ref()
                    .map(|draft| self.agent_review_panel(t, draft, cx)),
            ),
            Row::Child(id) => view.children(self.chat.get(id).map(|child| {
                let status = if child.busy {
                    "Running"
                } else if child.needs_attention {
                    "Needs attention"
                } else if child.turns.last().is_some_and(|turn| !turn.user) {
                    "Finished"
                } else {
                    "Stopped"
                };
                self.related_chat(child, status, cx)
            })),
            Row::Comparison => view.children(self.comparison_card(t, cx)),
            Row::Queued(index) => view.child(self.queue_row(t, index, cx)),
        }
        .into_any_element()
    }

    pub(super) fn timeline(&self, t: &Thread, cx: &mut Context<Self>) -> Timeline {
        let rows = self.timeline_rows(t);
        let track = t.studio.track.clone();
        {
            let mut track = track.borrow_mut();
            if track.guesses.len() > rows.len() + 32 {
                let live: HashSet<_> = rows.iter().copied().collect();
                track.guesses.retain(|row, _| live.contains(row));
                track.heights.retain(|row, _| live.contains(row));
                track.seen.retain(|row, _| live.contains(row));
                track.prompts.retain(|i, _| *i < t.turns.len());
            }
            for &row in &rows {
                track.guesses.entry(row).or_insert_with(|| guess(t, row));
            }
        }
        Timeline {
            board: cx.entity(),
            pane: self.tabs.rendering,
            thread: t.id,
            scroll: self
                .tabs
                .current()
                .map(|p| p.scroll.clone())
                .unwrap_or_default(),
            rows,
            track,
        }
    }
}

/// A rough height for a message that was never built.
fn guess(t: &Thread, row: Row) -> f32 {
    let lines =
        |text: &str, width: usize| text.lines().map(|l| 1 + l.len() / width).sum::<usize>() as f32;
    match row {
        Row::Message(i) => 20. + 20. * lines(&t.turns[i].text, 85),
        Row::Answer(i) => t.turns.get(i).map_or(60., |turn| {
            let steps = if turn.steps.is_empty() { 0. } else { 30. };
            40. + steps + 22. * lines(&turn.text, 105)
        }),
        Row::Preview(_) | Row::LivePreview | Row::Review | Row::Comparison => 260.,
        Row::Queued(_) => 70.,
        Row::Parent | Row::Child(_) => 40.,
    }
}

pub(super) struct Timeline {
    board: gpui::Entity<Board>,
    pane: Option<usize>,
    thread: u64,
    rows: Vec<Row>,
    track: Rc<RefCell<Track>>,
    scroll: gpui::ScrollHandle,
}

pub(super) struct Frame {
    first: usize,
    views: Vec<AnyElement>,
    heights: Vec<f32>,
    width: f32,
    goal: Option<Goal>,
}

impl Timeline {
    fn build(&self, row: Row, cx: &mut App) -> AnyElement {
        let settled = self.track.borrow_mut().settled(row);
        #[cfg(test)]
        {
            self.track.borrow_mut().built += 1;
        }
        self.board.update(cx, |board, cx| {
            // Split panes resolve their conversation through this marker.
            let previous = std::mem::replace(&mut board.tabs.rendering, self.pane);
            let view = motion::settled(settled, || match board.chat.get(self.thread) {
                Some(thread) => board.timeline_row(thread, row, cx),
                None => gpui::Empty.into_any_element(),
            });
            board.tabs.rendering = previous;
            view
        })
    }

    fn place(&self, goal: Option<Goal>, thread: &Track, turns: &[(usize, usize)]) -> Place {
        match goal {
            None => Place::Keep,
            Some(Goal::End) => Place::End,
            Some(Goal::Turn(turn)) => {
                turns
                    .iter()
                    .find(|(_, t)| *t == turn)
                    .map_or(Place::Keep, |(row, _)| {
                        let inner = thread.prompts.get(&turn).copied().unwrap_or_default();
                        Place::At(*row, inner - 16.)
                    })
            }
        }
    }

    /// Search and minimap targets, including prompts nested inside an answer.
    fn prompts(&self, cx: &App) -> Vec<(usize, usize)> {
        let Some(thread) = self.board.read(cx).chat.get(self.thread) else {
            return vec![];
        };
        let mut out = vec![];
        for (at, row) in self.rows.iter().enumerate() {
            match *row {
                Row::Message(turn) => out.push((at, turn)),
                Row::Answer(turn) => {
                    let first = turn - pending(&thread.turns, turn);
                    out.extend((first..=turn).map(|t| (at, t)));
                }
                _ => {}
            }
        }
        out
    }
}

fn space(width: f32) -> gpui::Size<AvailableSpace> {
    size(
        AvailableSpace::Definite(px(width)),
        AvailableSpace::MinContent,
    )
}

impl gpui::Element for Timeline {
    type RequestLayoutState = Frame;
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Frame) {
        let prompts = self.prompts(cx);
        let bounds = self.scroll.bounds();
        let height = f32::from(if bounds.size.height > px(0.) {
            bounds.size.height
        } else {
            window.viewport_size().height
        });
        let position = -f32::from(self.scroll.offset().y);
        let (mut heights, known, view, place, width, goal) = {
            let mut track = self.track.borrow_mut();
            track.frame += 1;
            let goal = track.goal.take();
            let heights: Vec<_> = self
                .rows
                .iter()
                .map(|row| track.heights.get(row).unwrap_or(&track.guesses[row]))
                .copied()
                .collect();
            let known: Vec<_> = self
                .rows
                .iter()
                .map(|row| track.heights.contains_key(row))
                .collect();
            let view = View {
                top: track.top.unwrap_or(PAGE_TOP),
                bottom: track.bottom.unwrap_or(PAGE_TOP),
                height,
                position,
                overdraw: OVERDRAW,
            };
            #[cfg(test)]
            let view = View {
                overdraw: if track.everything { 1e9 } else { OVERDRAW },
                ..view
            };
            let place = self.place(goal, &track, &prompts);
            let width = if track.width > 0. { track.width } else { WIDTH };
            (heights, known, view, place, width, goal)
        };
        let mut views: BTreeMap<usize, (AnyElement, f32)> = BTreeMap::new();
        let (range, next) = arrange(&mut heights, &known, &view, place, |i| {
            if let Some((_, height)) = views.get(&i) {
                return *height;
            }
            let mut element = self.build(self.rows[i], cx);
            let height = f32::from(element.layout_as_root(space(width), window, cx).height);
            views.insert(i, (element, height));
            height
        });
        let total = total(&heights);
        if (next - position).abs() > 0.01 {
            let offset = self.scroll.offset();
            self.scroll.set_offset(gpui::point(offset.x, px(-next)));
        }
        {
            let mut track = self.track.borrow_mut();
            for (&i, (_, height)) in &views {
                track.heights.insert(self.rows[i], *height);
            }
            track.total = total;
        }
        // Keep following the stream through a correction above the viewport.
        let limit = (view.top + total + view.bottom - view.height).max(0.);
        if let Some(thread) = self.board.read(cx).chat.get(self.thread)
            && let Some((old, target, at)) = thread.studio.scroll.get()
        {
            let old = old + next - position;
            thread.studio.scroll.set(Some((old, target.min(limit), at)));
        }
        let style = gpui::Style {
            size: size(gpui::relative(1.).into(), px(total).into()),
            flex_shrink: 0.,
            ..Default::default()
        };
        let layout = window.request_layout(style, [], cx);
        // Measuring from both ends can build rows that ended up outside the range.
        let first = range.start;
        let views = views
            .into_iter()
            .filter(|(i, _)| range.contains(i))
            .map(|(_, (view, _))| view)
            .collect();
        let frame = Frame {
            first,
            views,
            heights,
            width,
            goal,
        };
        (layout, frame)
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = self.scroll.bounds();
        let width = f32::from(bounds.size.width);
        let resized = (width - frame.width).abs() > 0.5 && width > 0.;
        if resized {
            // The real width is only known now. Correct this frame, then settle in the next.
            for (i, element) in frame.views.iter_mut().enumerate() {
                let size = element.layout_as_root(space(width), window, cx);
                frame.heights[frame.first + i] = f32::from(size.height);
            }
        }
        let last = frame.first + frame.views.len();
        let at_end = -self.scroll.offset().y >= self.scroll.max_offset().y - px(1.);
        let shift = if resized && at_end {
            f32::from(bounds.size.height) - total(&frame.heights)
        } else {
            0.
        };
        let mut y = shift + start(&frame.heights, frame.first);
        let covered = (
            frame.first == 0 || bounds.top() + px(y) <= view.top() + px(1.),
            last == self.rows.len()
                || bounds.top() + px(shift + start(&frame.heights, last)) >= view.bottom() - px(1.),
        );
        for (i, element) in frame.views.iter_mut().enumerate() {
            let origin = gpui::point(bounds.left(), bounds.top() + px(y));
            element.prepaint_at(origin, window, cx);
            y += frame.heights[frame.first + i] + GAP;
        }

        let top = f32::from(bounds.top() - view.top() - self.scroll.offset().y);
        let content = f32::from(view.size.height + self.scroll.max_offset().y);
        let prompts = self.prompts(cx);
        let anchors = self
            .board
            .read(cx)
            .chat
            .get(self.thread)
            .map(|t| t.studio.anchors.clone());
        let mut track = self.track.borrow_mut();
        track.top = Some(top);
        if self.scroll.max_offset().y > px(0.) {
            track.bottom = Some((content - top - f32::from(bounds.size.height)).max(0.));
        }
        if let Some(anchors) = anchors {
            let mut anchors = anchors.borrow_mut();
            for (row, turn) in prompts {
                let base = top + start(&frame.heights, row);
                if (frame.first..last).contains(&row) {
                    if matches!(self.rows[row], Row::Answer(i) if i==turn) {
                        anchors.insert(turn, base + shift);
                    } else if let Some(y) = anchors.get(&turn) {
                        track.prompts.insert(turn, y - base - shift);
                    }
                } else {
                    let inner = track.prompts.get(&turn).copied().unwrap_or_default();
                    anchors.insert(turn, base + inner);
                }
            }
        }
        if resized {
            track.width = width;
            // Heights at another width are only estimates.
            let old = std::mem::take(&mut track.heights);
            track.guesses.extend(old);
            track.goal = track.goal.or(frame.goal).or(at_end.then_some(Goal::End));
        }
        if resized || !covered.0 || !covered.1 {
            window.request_animation_frame();
        }
    }

    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        frame: &mut Frame,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        for element in &mut frame.views {
            element.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests;
