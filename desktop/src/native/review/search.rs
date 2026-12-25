//! Finds text in the open diff and counts matches in the other files.
use super::*;
use gpui::KeyDownEvent;
use std::{ops::Range, rc::Rc};

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Match {
    pub line: usize,
    /// Position in the displayed text.
    pub range: Range<usize>,
}

#[derive(Default)]
pub(crate) struct Search {
    pub open: bool,
    pub query: String,
    pub(super) all: bool,
    pub(super) current: usize,
    /// Matches per file, while all files are searched.
    counts: Vec<usize>,
    /// Text of every file, copied once for the background search.
    corpus: Option<Arc<Vec<String>>>,
    generation: usize,
    pending: Arc<()>,
    pub(super) reveal: std::cell::Cell<bool>,
}
impl Search {
    /// Other files still have to be searched after the listed files changed.
    pub(super) fn stale(&self) -> bool {
        self.open && self.all && self.corpus.is_none() && !self.query.is_empty()
    }
    pub(super) fn reset(&mut self) {
        self.current = 0;
        self.counts.clear();
        self.corpus = None;
        self.generation += 1;
        self.pending = Arc::new(());
    }
}

fn find(text: &str, needle: &[char]) -> Vec<Range<usize>> {
    let mut out = vec![];
    let Some(first) = needle.first() else {
        return out;
    };
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let mut from = 0;
    for (start, c) in text.char_indices() {
        if start < from || fold(c) != *first {
            continue;
        }
        let mut chars = text[start..].char_indices();
        if needle
            .iter()
            .all(|n| chars.next().is_some_and(|(_, c)| fold(c) == *n))
        {
            from = chars.next().map_or(text.len(), |(i, _)| start + i);
            out.push(start..from);
        }
    }
    out
}
fn needle(query: &str) -> Vec<char> {
    query
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}
fn count(patch: &str, needle: &[char]) -> usize {
    patch::patch_lines(patch)
        .filter(|(_, line)| line.is_some())
        .map(|(line, _)| find(&syntax::display(&line[1..]), needle).len())
        .sum()
}

impl view::View {
    pub(super) fn matches(&self, query: &str) -> Rc<Vec<Match>> {
        let mut found = self.found.borrow_mut();
        if found.0 != query {
            let needle = needle(query);
            let list = (0..self.model.lines.len())
                .filter(|i| self.model.lines[*i].kind != patch::Kind::Meta)
                .flat_map(|line| {
                    let text = syntax::display(self.model.text(line, false));
                    find(&text, &needle)
                        .into_iter()
                        .map(move |range| Match { line, range })
                })
                .collect();
            *found = (query.into(), Rc::new(list));
        }
        found.1.clone()
    }
}

/// The file to continue in, starting after the open one.
fn next_file(counts: &[usize], file: usize, forward: bool) -> Option<usize> {
    let n = counts.len();
    (1..n)
        .map(|i| (if forward { file + i } else { file + n - i }) % n)
        .find(|i| counts[*i] > 0)
}

impl Board {
    pub(super) fn look(&self) -> view::Look {
        view::Look {
            split: self.preferences.split_diff,
            remote: self.tabs.changes_id().is_none(),
            editor: self.tabs.rendering.is_none(),
        }
    }
    fn matches(&self) -> Rc<Vec<Match>> {
        let state = self.tabs.review();
        state
            .layout(self.look())
            .map_or_else(Default::default, |l| l.view.matches(&state.search.query))
    }

    pub(crate) fn search_diff(&mut self, cx: &mut Context<Self>) {
        let first = {
            // Continue from what is on screen instead of jumping to the top.
            let state = self.tabs.review();
            let top = state.diff_scroll.list.logical_scroll_top().item_ix;
            state.layout(self.look()).map_or(0, |l| {
                let matches = l.view.matches(&state.search.query);
                matches
                    .iter()
                    .position(|m| l.item_of[m.line] >= top)
                    .unwrap_or(0)
            })
        };
        let Some(page) = self.tabs.current().map(|p| p.id) else {
            return;
        };
        let state = self.tabs.review_mut();
        let search = &mut state.search;
        search.current = first;
        search.reveal.set(true);
        search.generation += 1;
        search.pending = Arc::new(());
        search.counts.clear();
        cx.notify();
        if !search.all || search.query.is_empty() {
            return;
        }
        let files = &state.files;
        let corpus = search
            .corpus
            .get_or_insert_with(|| {
                Arc::new(files.iter().map(|f| text(f, "patch").to_owned()).collect())
            })
            .clone();
        let (needle, generation) = (needle(&search.query), search.generation);
        let active = Arc::downgrade(&search.pending);
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            executor.timer(std::time::Duration::from_millis(90)).await;
            if active.upgrade().is_none() {
                return;
            }
            let valid = active.clone();
            let counts = executor
                .spawn(async move {
                    let mut counts = Vec::with_capacity(corpus.len());
                    for patch in corpus.iter() {
                        valid.upgrade()?;
                        counts.push(count(patch, &needle));
                    }
                    Some(counts)
                })
                .await;
            let Some(counts) = counts else { return };
            if active.upgrade().is_none() {
                return;
            }
            let _ = this.update(cx, |b, cx| {
                if let Some(state) = b.tabs.review_by_id(page)
                    && state.search.generation == generation
                {
                    state.search.counts = counts;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn step_search(&mut self, forward: bool, cx: &mut Context<Self>) {
        cx.notify();
        let count = self.matches().len();
        let state = self.tabs.review_mut();
        state.search.reveal.set(true);
        let current = state.search.current;
        if forward && current + 1 < count {
            state.search.current += 1;
            return;
        }
        if !forward && current > 0 && count > 0 {
            state.search.current = current.min(count) - 1;
            return;
        }
        if state.search.all && state.search.counts.len() == state.files.len() {
            // Counts come from the patches. Files without a visible match are skipped.
            for _ in 0..state.files.len() {
                let state = self.tabs.review_mut();
                let counts = std::mem::take(&mut state.search.counts);
                let next = next_file(&counts, state.file, forward);
                let before = state.file;
                if let Some(next) = next {
                    state.change_file(next);
                }
                state.search.counts = counts;
                if state.file == before {
                    break;
                }
                let count = self.matches().len();
                if count > 0 {
                    let search = &mut self.tabs.review_mut().search;
                    search.current = if forward { 0 } else { count - 1 };
                    search.reveal.set(true);
                    return;
                }
            }
        }
        let count = self.matches().len();
        self.tabs.review_mut().search.current = if forward { 0 } else { count.max(1) - 1 };
    }

    pub(super) fn open_search(&mut self, cx: &mut Context<Self>) {
        self.tabs.review_mut().search.open = true;
        self.autofocus = Some(Field::DiffSearch);
        self.search_diff(cx);
    }
    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = &mut self.tabs.review_mut().search;
        search.open = false;
        search.reset();
        if let Some(root) = &self.focus {
            root.focus(window, cx);
        }
        cx.notify();
    }

    /// Shortcuts of the review and changes page. Returns whether the key was used.
    pub(crate) fn review_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let remote = self.tabs.review_item().is_some();
        if !self.panel.is_empty() || !(remote || self.tabs.changes_id().is_some()) {
            return false;
        }
        let k = &e.keystroke;
        let command = k.modifiers.control || k.modifiers.platform;
        let typing = self.field_focused(window, cx);
        let open = self.tabs.review().search.open;
        match k.key.as_str() {
            "f" if command && !k.modifiers.shift && !k.modifiers.alt => self.open_search(cx),
            "enter" if typing == Some(Field::DiffSearch) => {
                self.step_search(!k.modifiers.shift, cx)
            }
            "escape"
                if open
                    && (typing == Some(Field::DiffSearch)
                        || typing.is_none() && self.tabs.review().selected.is_none()) =>
            {
                self.close_search(window, cx)
            }
            "v" if remote
                && typing.is_none()
                && !k.modifiers.modified()
                && self.tabs.review().selected.is_none() =>
            {
                let state = self.tabs.review();
                let Some(file) = state.files.get(state.file) else {
                    return false;
                };
                let path = text(file, "filename").to_owned();
                let seen = state.viewed.get(&path) == Some(viewed::Mark::Seen);
                self.mark_viewed(&path, !seen, true, cx);
            }
            _ => return false,
        }
        cx.stop_propagation();
        true
    }

    pub(super) fn search_bar(&self, cx: &mut Context<Self>) -> Div {
        let state = self.tabs.review();
        let search = &state.search;
        let count = self.matches().len();
        let current = if count == 0 {
            0
        } else {
            search.current.min(count - 1) + 1
        };
        let waiting = search.all && search.counts.is_empty();
        let (position, total) = if search.all && !waiting {
            let sum = |range: &[usize]| range.iter().sum::<usize>();
            let before = sum(&search.counts[..state.file.min(search.counts.len())]);
            let after = sum(search.counts.get(state.file + 1..).unwrap_or_default());
            (
                if current > 0 { before + current } else { 0 },
                before + count + after,
            )
        } else {
            (current, count)
        };
        let status = if search.query.is_empty() {
            String::new()
        } else if total == 0 && !waiting {
            "No matches".into()
        } else if position == 0 {
            format!("{total} in other files")
        } else {
            format!("{position} of {total}{}", if waiting { "…" } else { "" })
        };
        let mut bar = row()
            .flex_none()
            .gap(px(ICON_GAP))
            .px(px(10.))
            .py(px(6.))
            .bg(rgb(SURFACE))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .flex_1()
                    .min_w(px(80.))
                    .max_w(px(320.))
                    .text_size(px(13.))
                    .child(self.input(Field::DiffSearch)),
            )
            .child(label(status, MUTED, 12.).min_w_0().truncate())
            .child(div().flex_1())
            .child(
                tool("search-scope", "All files", search.all, self.accent)
                    .side_tip("search-scope", self, cx, || {
                        tooltip_label("Search every changed file", FG)
                    })
                    .on_click(cx.listener(|b, _, _, cx| {
                        let search = &mut b.tabs.review_mut().search;
                        search.all = !search.all;
                        b.autofocus = Some(Field::DiffSearch);
                        b.search_diff(cx);
                    })),
            );
        for (id, glyph, tip, forward) in [
            (
                "search-previous",
                "send",
                "Previous match (Shift+Enter)",
                false,
            ),
            ("search-next", "arrow-down", "Next match (Enter)", true),
        ] {
            bar = bar.child(
                ghost()
                    .id(id)
                    .size(px(26.))
                    .px_0()
                    .child(icon(glyph, MUTED).size(px(13.)))
                    .side_tip(id, self, cx, move || tooltip_label(tip, FG))
                    .on_click(cx.listener(move |b, _, _, cx| b.step_search(forward, cx))),
            );
        }
        bar.child(
            ghost()
                .id("search-close")
                .size(px(26.))
                .px_0()
                .child(icon("close", MUTED).size(px(13.)))
                .side_tip("search-close", self, cx, || {
                    tooltip_label("Close search (Esc)", FG)
                })
                .on_click(cx.listener(|b, _, window, cx| b.close_search(window, cx))),
        )
    }
}

#[test]
fn matches_ignore_case_and_keep_character_boundaries() {
    let all = |text: &str, query: &str| find(text, &needle(query));
    assert_eq!(all("Foo foofoo", "FOO"), [0..3, 4..7, 7..10]);
    assert_eq!(all("aaa aa", "aa"), [0..2, 4..6]);
    assert_eq!(all("ÄÖ äö 🙂", "äö"), [0..4, 5..9]);
    assert_eq!(all("a🙂b🙂b", "🙂b"), [1..6, 6..11]);
    assert!(all("abc", "").is_empty() && all("ab", "abc").is_empty());
    assert_eq!(
        count("@@ -1 +1 @@ foo\n-foo\n+foo foo\n\\ foo", &needle("foo")),
        3
    );
}

#[test]
fn searching_all_files_wraps_and_skips_files_without_matches() {
    assert_eq!(next_file(&[2, 0, 1], 0, true), Some(2));
    assert_eq!(next_file(&[2, 0, 1], 2, true), Some(0));
    assert_eq!(next_file(&[2, 0, 1], 0, false), Some(2));
    assert_eq!(next_file(&[2, 0, 0], 0, true), None);
    assert_eq!(next_file(&[], 0, true), None);
}
