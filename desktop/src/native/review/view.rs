//! Places comments, drafts and the editor between the rows of a diff and keeps the list in step.
use super::*;
use gpui::{ListAlignment, ListState};
use patch::{Anchors, Colors, Kind, Line, Model, Options, Row, Shown};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) const LINE_HEIGHT: f32 = 20.;
/// Below this width both sides of the split view would be too narrow to read.
pub(super) const MIN_SPLIT: f32 = 720.;

pub(crate) struct DiffScroll {
    pub(super) list: ListState,
    pub(super) x: Rc<Cell<f32>>,
}
impl Default for DiffScroll {
    fn default() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            x: Default::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Note {
    Editor,
    /// Index into the drafts.
    Draft(usize),
    /// Id of the comment that started the thread.
    Thread(u64),
}
/// Line in the model and whether the note belongs to the left side.
type Place = Option<(usize, bool)>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Item {
    /// Heading for comments without a visible line.
    Loose(usize),
    Row(usize),
    Note(Note, Place),
}

/// How the board wants to see a diff.
#[derive(Clone, Copy, Default)]
pub(super) struct Look {
    pub split: bool,
    /// Pull requests can load whole files, local worktrees show their patch only.
    pub remote: bool,
    pub editor: bool,
}

#[derive(PartialEq)]
struct Key {
    path: String,
    contents: usize,
    options: Options,
    shown: Shown,
    own_left: bool,
}
pub(super) struct View {
    key: Key,
    pub model: Model,
    pub anchors: Anchors,
    pub colors: RefCell<Colors>,
    pub found: RefCell<(String, Rc<Vec<search::Match>>)>,
}
impl View {
    pub fn anchor(&self, line: usize, left: bool) -> Option<Line> {
        self.anchors
            .get(&self.model.lines[line], left, self.key.own_left)
    }
    pub fn split(&self) -> bool {
        self.key.options.split
    }
    fn place(&self, side: &V, line: &V) -> Place {
        let left = side == "LEFT";
        if left && !self.key.own_left {
            return None;
        }
        let line = self.model.find(left, line.as_u64()? as usize)?;
        Some((line, left))
    }
}
pub(crate) struct Layout {
    pub(super) view: Rc<View>,
    notes: Vec<(Note, Place)>,
    open: bool,
    pub(super) items: Vec<Item>,
    /// Position of each line in `items`.
    pub(super) item_of: Vec<usize>,
}

/// The comment that started the thread a comment belongs to.
pub(super) fn root(comment: &V) -> u64 {
    comment["in_reply_to_id"]
        .as_u64()
        .or(comment["id"].as_u64())
        .unwrap_or(0)
}

impl Layout {
    fn new(view: Rc<View>, notes: Vec<(Note, Place)>, open: bool) -> Self {
        let mut items = vec![];
        let mut by_row: HashMap<usize, Vec<(Note, Place)>> = HashMap::new();
        let mut loose = vec![];
        for (note, place) in &notes {
            match place {
                Some((line, _)) => by_row
                    .entry(view.model.row_of[*line])
                    .or_default()
                    .push((*note, *place)),
                // A comment being written is never folded away.
                None if *note == Note::Editor => items.push(Item::Note(*note, None)),
                None => loose.push(Item::Note(*note, None)),
            }
        }
        if !loose.is_empty() {
            items.push(Item::Loose(loose.len()));
            if open {
                items.append(&mut loose);
            }
        }
        let mut position = Vec::with_capacity(view.model.rows.len());
        for row in 0..view.model.rows.len() {
            position.push(items.len());
            items.push(Item::Row(row));
            for (note, place) in by_row.remove(&row).unwrap_or_default() {
                items.push(Item::Note(note, place));
            }
        }
        let item_of = view.model.row_of.iter().map(|row| position[*row]).collect();
        Self {
            view,
            notes,
            open,
            items,
            item_of,
        }
    }
    /// Identifies an item across layouts, where indexes shift.
    fn mark(&self, item: usize) -> (u8, usize, usize) {
        let model = &self.view.model;
        match self.items[item] {
            Item::Loose(_) => (0, 0, 0),
            Item::Note(Note::Editor, _) => (1, 0, 0),
            Item::Note(Note::Draft(i), _) => (2, i, 0),
            Item::Note(Note::Thread(id), _) => (3, id as usize, 0),
            Item::Row(row) => match model.rows[row] {
                Row::Gap(i) => (4, model.gaps[i].index, 0),
                Row::Line(i) => {
                    let line = &model.lines[i];
                    let kind = match line.kind {
                        Kind::Same => 5,
                        Kind::Add => 6,
                        Kind::Del => 7,
                        Kind::Meta => return (8, i, 0),
                    };
                    (kind, line.old, line.new)
                }
                Row::Pair(a, b) => (
                    9,
                    a.map_or(0, |i| model.lines[i].old),
                    b.map_or(0, |i| model.lines[i].new),
                ),
            },
        }
    }
    pub fn editor(&self) -> Option<usize> {
        self.items
            .iter()
            .position(|item| matches!(item, Item::Note(Note::Editor, _)))
    }
    /// Replaces only what changed, so the list keeps its position and measured heights.
    fn sync(&self, list: &ListState, before: Option<&Self>, focus: Option<&gpui::FocusHandle>) {
        let count = self.items.len();
        let before = before.filter(|b| b.items.len() == list.item_count());
        let mut middle = 0..count;
        if let Some(before) = before {
            let old = before.items.len();
            let same = |a: usize, b: usize| before.mark(a) == self.mark(b);
            let start = (0..old.min(count)).take_while(|i| same(*i, *i)).count();
            let end = (0..old.min(count) - start)
                .take_while(|i| same(old - 1 - i, count - 1 - i))
                .count();
            middle = start..count - end;
            let removed = start..old - end;
            if middle.len().max(removed.len()) <= 200 {
                if !(middle.is_empty() && removed.is_empty()) {
                    let handles = middle.map(|i| {
                        focus
                            .filter(|_| matches!(self.items[i], Item::Note(Note::Editor, _)))
                            .cloned()
                    });
                    list.splice_focusable(removed, handles);
                }
                return;
            }
        }
        let mut top = list.logical_scroll_top();
        let mark = before
            .filter(|b| top.item_ix > 0 && top.item_ix < b.items.len())
            .map(|b| b.mark(top.item_ix));
        list.reset_with_uniform_height(count, px(LINE_HEIGHT));
        if let Some(mark) = mark
            && let Some(at) = (0..count).find(|i| self.mark(*i) == mark)
        {
            top.item_ix = at;
            list.scroll_to(top);
        }
        // The editor has to stay focused while it is scrolled out of view.
        if let (Some(at), Some(focus)) = (self.editor(), focus) {
            list.splice_focusable(at..at + 1, [Some(focus.clone())]);
        }
    }
}

impl ReviewState {
    pub(super) fn failed(&self) -> Option<&'static str> {
        let path = text(self.files.get(self.file)?, "filename");
        match self.contents.get(path)? {
            remote::Load::Failed(e) => Some(e),
            _ => None,
        }
    }
    pub(super) fn loading(&self) -> bool {
        self.files.get(self.file).is_some_and(|f| {
            matches!(
                self.contents.get(text(f, "filename")),
                Some(remote::Load::Loading)
            )
        })
    }
    /// Rows for the open file, reused until something they show changes.
    pub(super) fn layout(&self, look: Look) -> Option<Rc<Layout>> {
        let file = self.files.get(self.file)?;
        let path = text(file, "filename");
        let source = text(file, "patch");
        let contents = match self.contents.get(path) {
            Some(remote::Load::Ready(contents)) if look.remote => Some(contents.clone()),
            _ => None,
        };
        let width = self.width.get();
        let options = Options {
            split: look.split && (width == 0. || width >= MIN_SPLIT),
            ignore_space: self.ignore_space && contents.is_some(),
            expandable: look.remote && remote::comparable(file) && self.failed().is_none(),
        };
        let key = Key {
            path: path.into(),
            contents: contents.as_ref().map_or(0, |c| Arc::as_ptr(c) as usize),
            options,
            shown: self.shown.clone(),
            own_left: self.since.is_none(),
        };
        let mut cache = self.layout.borrow_mut();
        let view = cache
            .as_ref()
            .map(|layout| layout.view.clone())
            .filter(|view| view.key == key && view.model.patch == source)
            .unwrap_or_else(|| {
                let full = if self.since.is_some() {
                    self.full
                        .iter()
                        .find(|f| text(f, "filename") == path)
                        .map_or("", |f| text(f, "patch"))
                } else {
                    source
                };
                Rc::new(View {
                    model: Model::new(source, contents, options, &key.shown),
                    anchors: if look.remote {
                        Anchors::new(full)
                    } else {
                        Anchors::default()
                    },
                    colors: RefCell::new(Colors::new(path)),
                    found: Default::default(),
                    key,
                })
            });
        let notes = self.notes(path, &view, look);
        if let Some(layout) = cache.as_ref()
            && Rc::ptr_eq(&layout.view, &view)
            && layout.notes == notes
            && layout.open == self.loose_open
            && layout.items.len() == self.diff_scroll.list.item_count()
        {
            return Some(layout.clone());
        }
        let layout = Rc::new(Layout::new(view, notes, self.loose_open));
        let before = cache
            .as_ref()
            .filter(|b| b.view.key.path == layout.view.key.path);
        layout.sync(
            &self.diff_scroll.list,
            before.map(Rc::as_ref),
            self.note_focus.borrow().as_ref(),
        );
        *cache = Some(layout.clone());
        Some(layout)
    }
    fn notes(&self, path: &str, view: &View, look: Look) -> Vec<(Note, Place)> {
        let mut notes = vec![];
        if !look.remote {
            return notes;
        }
        for c in self.comments.iter().filter(|c| text(c, "path") == path) {
            let note = Note::Thread(root(c));
            // Replies share the place of the first comment, even if that one is missing.
            if !notes.iter().any(|(n, _)| *n == note) {
                notes.push((note, view.place(&c["side"], &c["line"])));
            }
        }
        for (i, c) in self.drafts.iter().enumerate() {
            if text(c, "path") == path {
                notes.push((Note::Draft(i), view.place(&c["side"], &c["line"])));
            }
        }
        if let Some((a, b)) = self.selected
            && look.editor
            && !self.dragging
        {
            let end = if a.number > b.number { a } else { b };
            notes.push((
                Note::Editor,
                view.place(&json!(end.side()), &json!(end.number)),
            ));
        }
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "@@ -10,4 +10,5 @@\n a\n-b\n+c\n+d\n e\n f\n@@ -50 +51 @@\n-x\n+y";
    const REMOTE: Look = Look {
        split: false,
        remote: true,
        editor: true,
    };

    fn state() -> ReviewState {
        let mut state = ReviewState::default();
        state.set_files(vec![
            json!({"filename":"a.rs","status":"modified","patch":PATCH}),
            json!({"filename":"b.rs","status":"modified","patch":PATCH}),
        ]);
        state
    }
    fn after(state: &ReviewState, look: Look, left: bool, number: usize) -> Vec<Item> {
        let layout = state.layout(look).unwrap();
        let line = layout.view.model.find(left, number).unwrap();
        layout.items[layout.item_of[line] + 1..]
            .iter()
            .take_while(|i| matches!(i, Item::Note(..)))
            .copied()
            .collect()
    }

    #[test]
    fn notes_sit_below_their_line_on_the_right_side() {
        let mut s = state();
        s.comments = vec![
            json!({"id":1,"path":"a.rs","line":11,"side":"LEFT"}),
            json!({"id":2,"path":"a.rs","line":11,"side":"RIGHT"}),
            json!({"id":3,"path":"a.rs","line":11,"side":"RIGHT","in_reply_to_id":2}),
            json!({"id":4,"path":"a.rs","line":11,"start_line":10,"side":"RIGHT"}),
            json!({"id":5,"path":"a.rs","line":null,"side":"RIGHT"}),
            json!({"id":6,"path":"a.rs","line":300,"side":"RIGHT"}),
            json!({"id":7,"path":"b.rs","line":11,"side":"RIGHT"}),
        ];
        s.drafts = vec![json!({"path":"a.rs","line":11,"side":"RIGHT","body":"x"})];
        let notes = |look, left| -> Vec<Note> {
            after(&s, look, left, 11)
                .into_iter()
                .map(|i| match i {
                    Item::Note(n, Some((_, side))) => {
                        assert_eq!(side, n == Note::Thread(1));
                        n
                    }
                    _ => panic!(),
                })
                .collect()
        };
        use Note::*;
        assert_eq!(notes(REMOTE, true), [Thread(1)]);
        assert_eq!(notes(REMOTE, false), [Thread(2), Thread(4), Draft(0)]);
        // Both sides share a row in the split view.
        let split = Look {
            split: true,
            ..REMOTE
        };
        assert_eq!(notes(split, true).len(), 4);
        let layout = s.layout(REMOTE).unwrap();
        assert_eq!(layout.items[0], Item::Loose(2));
        assert!(matches!(layout.items[1], Item::Row(_)));
        s.loose_open = true;
        let layout = s.layout(REMOTE).unwrap();
        assert_eq!(layout.items[2], Item::Note(Thread(6), None));
        assert_eq!(s.diff_scroll.list.item_count(), layout.items.len());
    }

    #[test]
    fn the_editor_follows_the_end_of_the_range_and_never_disappears() {
        let mut s = state();
        let line = |number| Line {
            hunk: 1,
            left: false,
            number,
        };
        s.selected = Some((line(12), line(10)));
        s.dragging = true;
        assert_eq!(s.layout(REMOTE).unwrap().editor(), None);
        s.dragging = false;
        assert!(matches!(
            after(&s, REMOTE, false, 12)[..],
            [Item::Note(Note::Editor, Some((_, false)))]
        ));
        s.selected = Some((line(90), line(90)));
        assert_eq!(s.layout(REMOTE).unwrap().editor(), Some(0));
        s.note = "draft".into();
        s.change_file(1);
        assert_eq!(s.file, 0);
        s.note.clear();
        s.change_file(1);
        assert_eq!((s.file, s.selected), (1, None));
    }

    #[test]
    fn worktrees_stay_read_only() {
        let mut s = state();
        s.comments = vec![json!({"id":1,"path":"a.rs","line":11,"side":"LEFT"})];
        let layout = s.layout(Look::default()).unwrap();
        assert!(layout.items.iter().all(|i| matches!(i, Item::Row(_))));
        assert!((0..layout.view.model.lines.len()).all(|i| layout.view.anchor(i, false).is_none()));
        assert!(layout.view.model.gaps.iter().all(|g| !g.above && !g.below));
    }

    #[test]
    fn newer_changes_only_anchor_lines_of_the_full_diff() {
        let mut s = state();
        s.comments = vec![
            json!({"id":1,"path":"a.rs","line":11,"side":"LEFT"}),
            json!({"id":2,"path":"a.rs","line":12,"side":"RIGHT"}),
        ];
        s.show_since(remote::Since::sample(vec![json!({
            "filename":"a.rs","status":"modified",
            "patch":"@@ -11,2 +11,3 @@\n c\n-old\n+d\n+e\n@@ -30 +31 @@\n-m\n+n"
        })]));
        let layout = s.layout(REMOTE).unwrap();
        let (view, model) = (&layout.view, &layout.view.model);
        let anchor = view.anchor(model.find(false, 12).unwrap(), false).unwrap();
        assert_eq!((anchor.hunk, anchor.number, anchor.left), (1, 12, false));
        assert!(view.anchor(model.find(true, 12).unwrap(), true).is_none());
        assert!(view.anchor(model.find(false, 31).unwrap(), false).is_none());
        // The old side is another commit, comments on the base have no line here.
        assert_eq!(layout.items[0], Item::Loose(1));
    }

    #[test]
    fn layouts_are_reused_and_updates_keep_the_scroll_position() {
        let mut s = state();
        let long = (0..5000)
            .map(|i| format!(" line {i}\n"))
            .collect::<String>();
        s.files[0]["patch"] = json!(format!("@@ -1,5000 +1,5000 @@\n{long}"));
        let first = s.layout(REMOTE).unwrap();
        assert!(Rc::ptr_eq(&first, &s.layout(REMOTE).unwrap()));
        let list = s.diff_scroll.list.clone();
        list.scroll_to(gpui::ListOffset {
            item_ix: 3000,
            offset_in_item: px(5.),
        });
        s.comments = vec![json!({"id":1,"path":"a.rs","line":20,"side":"RIGHT"})];
        let next = s.layout(REMOTE).unwrap();
        assert!(Rc::ptr_eq(&first.view, &next.view));
        assert_eq!(list.logical_scroll_top().item_ix, 3001);
        // Changing nearly every row replaces the list, but stays at the same line.
        let split = Look {
            split: true,
            ..REMOTE
        };
        s.layout(split).unwrap();
        s.comments.clear();
        s.files[0]["patch"] = json!(format!("@@ -1,5000 +1,5001 @@\n+new\n{long}"));
        list.scroll_to(gpui::ListOffset {
            item_ix: 1,
            offset_in_item: px(0.),
        });
        let last = s.layout(split).unwrap();
        assert_eq!(list.item_count(), last.items.len());
    }
}
