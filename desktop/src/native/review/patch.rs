//! Turns a patch into rows for the unified and split view. No UI in here.
use super::syntax::{self, Span, State};
use std::{collections::HashMap, ops::Range};

/// A line of the pull request diff as GitHub accepts it for review comments.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Line {
    pub hunk: usize,
    pub left: bool,
    pub number: usize,
}
impl Line {
    pub fn side(self) -> &'static str {
        if self.left { "LEFT" } else { "RIGHT" }
    }
}

pub(super) fn patch_lines(patch: &str) -> impl Iterator<Item = (&str, Option<Line>)> {
    let (mut hunk, mut old, mut new) = (0, 0, 0);
    patch.lines().map(move |line| {
        if line.starts_with("@@ ") {
            (old, new) = starts(line);
            hunk += 1;
            return (line, None);
        }
        let left = line.starts_with('-');
        if hunk == 0 || !(left || line.starts_with(['+', ' '])) {
            return (line, None);
        }
        let number = if left { old } else { new };
        if !line.starts_with('+') {
            old += 1
        }
        if !left {
            new += 1
        }
        (line, Some(Line { hunk, left, number }))
    })
}
fn starts(header: &str) -> (usize, usize) {
    let mut fields = header.split_whitespace().skip(1).map(|s| {
        s.get(1..)
            .and_then(|s| s.split(',').next()?.parse::<usize>().ok())
            .unwrap_or_default()
    });
    (
        fields.next().unwrap_or_default(),
        fields.next().unwrap_or_default(),
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Same,
    Add,
    Del,
    /// Git notes such as a missing newline at the end of the file.
    Meta,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Patch,
    Old,
    New,
}
/// One line of the diff. A missing line number is 0.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Code {
    pub kind: Kind,
    pub old: usize,
    pub new: usize,
    source: Source,
    start: usize,
    end: usize,
}

#[derive(Default)]
struct Hunk {
    /// First line on each side, even if the side is empty.
    old: usize,
    new: usize,
    old_len: usize,
    new_len: usize,
    header: String,
    lines: Range<usize>,
}

#[derive(Default)]
pub(crate) struct Text {
    source: String,
    lines: Vec<Range<usize>>,
}
impl Text {
    pub fn new(source: String) -> Self {
        let lines = source
            .lines()
            .map(|line| {
                let start = line.as_ptr() as usize - source.as_ptr() as usize;
                start..start + line.len()
            })
            .collect();
        Self { source, lines }
    }
    fn get(&self, number: usize) -> Option<&str> {
        Some(&self.source[self.lines.get(number.checked_sub(1)?)?.clone()])
    }
}

/// Both versions of a file, plus the changes that remain without whitespace.
#[derive(Default)]
pub(crate) struct Contents {
    old: Text,
    new: Text,
    quiet: Vec<(Range<usize>, Range<usize>)>,
}
impl Contents {
    pub fn new(old: String, new: String) -> Self {
        let (old, new) = (Text::new(old), Text::new(new));
        let mut names = HashMap::new();
        let mut ids = |text: &Text| -> Vec<u32> {
            text.lines
                .iter()
                .map(|r| {
                    let line: String = text.source[r.clone()]
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect();
                    let next = names.len() as u32;
                    *names.entry(line).or_insert(next)
                })
                .collect()
        };
        let (a, b) = (ids(&old), ids(&new));
        let quiet = changes(&a, &b);
        Self { old, new, quiet }
    }
    /// Contents that do not belong to the patch would show wrong lines between its hunks.
    pub fn fits(&self, patch: &str) -> bool {
        let (_, lines) = parse(patch);
        lines.iter().all(|line| {
            let text = &patch[line.start..line.end];
            (line.old == 0 || self.old.get(line.old) == Some(text))
                && (line.new == 0 || self.new.get(line.new) == Some(text))
        })
    }
    fn hunks(&self) -> (Vec<Hunk>, Vec<Code>) {
        const CONTEXT: usize = 3;
        let (mut hunks, mut lines) = (vec![], vec![]);
        let mut at = 0;
        while at < self.quiet.len() {
            let mut last = at;
            while self
                .quiet
                .get(last + 1)
                .is_some_and(|next| next.1.start - self.quiet[last].1.end <= 2 * CONTEXT)
            {
                last += 1;
            }
            let (first, end) = (&self.quiet[at], &self.quiet[last]);
            let lead = first.0.start.min(first.1.start).min(CONTEXT);
            let tail = (self.old.lines.len() - end.0.end)
                .min(self.new.lines.len() - end.1.end)
                .min(CONTEXT);
            let from = lines.len();
            let (mut old, mut new) = (first.0.start - lead, first.1.start - lead);
            let mut hunk = Hunk {
                old: old + 1,
                new: new + 1,
                ..Default::default()
            };
            let same = |old: &mut usize, new: &mut usize, to: usize, lines: &mut Vec<Code>| {
                while *new < to {
                    lines.push(self.code(Kind::Same, *old + 1, *new + 1));
                    *old += 1;
                    *new += 1;
                }
            };
            for (dels, adds) in &self.quiet[at..=last] {
                same(&mut old, &mut new, adds.start, &mut lines);
                lines.extend(dels.clone().map(|n| self.code(Kind::Del, n + 1, 0)));
                lines.extend(adds.clone().map(|n| self.code(Kind::Add, 0, n + 1)));
                (old, new) = (dels.end, adds.end);
            }
            let to = new + tail;
            same(&mut old, &mut new, to, &mut lines);
            hunk.old_len = old + 1 - hunk.old;
            hunk.new_len = new + 1 - hunk.new;
            hunk.header = format!(
                "@@ -{},{} +{},{} @@",
                hunk.old, hunk.old_len, hunk.new, hunk.new_len
            );
            hunk.lines = from..lines.len();
            hunks.push(hunk);
            at = last + 1;
        }
        (hunks, lines)
    }
    fn code(&self, kind: Kind, old: usize, new: usize) -> Code {
        let (source, text, number) = if new > 0 {
            (Source::New, &self.new, new)
        } else {
            (Source::Old, &self.old, old)
        };
        let range = text.lines.get(number - 1).cloned().unwrap_or(0..0);
        Code {
            kind,
            old,
            new,
            source,
            start: range.start,
            end: range.end,
        }
    }
}

/// Lines keep the position of their text without the leading sign.
fn parse(patch: &str) -> (Vec<Hunk>, Vec<Code>) {
    let mut hunks: Vec<Hunk> = vec![];
    let mut lines = vec![];
    let (mut old, mut new) = (0, 0);
    for (line, position) in patch_lines(patch) {
        let start = line.as_ptr() as usize - patch.as_ptr() as usize;
        let end = start + line.len();
        if line.starts_with("@@ ") {
            (old, new) = starts(line);
            hunks.push(Hunk {
                old,
                new,
                header: line.into(),
                lines: lines.len()..lines.len(),
                ..Default::default()
            });
            continue;
        }
        let mut code = Code {
            kind: Kind::Meta,
            old: 0,
            new: 0,
            source: Source::Patch,
            start,
            end,
        };
        if position.is_some() {
            code.start += 1;
            code.kind = match line.as_bytes()[0] {
                b'+' => Kind::Add,
                b'-' => Kind::Del,
                _ => Kind::Same,
            };
            if code.kind != Kind::Add {
                code.old = old;
                old += 1;
            }
            if code.kind != Kind::Del {
                code.new = new;
                new += 1;
            }
        }
        lines.push(code);
        if let Some(hunk) = hunks.last_mut() {
            hunk.old_len += usize::from(code.old > 0);
            hunk.new_len += usize::from(code.new > 0);
            hunk.lines.end = lines.len();
        }
    }
    for hunk in &mut hunks {
        // An empty side names the line before the change.
        hunk.old += usize::from(hunk.old_len == 0);
        hunk.new += usize::from(hunk.new_len == 0);
    }
    (hunks, lines)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Row {
    /// Hidden lines in front of a hunk, or after the last one. Index into `Model::gaps`.
    Gap(usize),
    /// Index into `Model::lines`.
    Line(usize),
    Pair(Option<usize>, Option<usize>),
}
#[derive(Clone, PartialEq, Debug, Default)]
pub(super) struct Gap {
    pub index: usize,
    pub header: String,
    /// `None` until the file is loaded, because the patch does not tell where it ends.
    pub hidden: Option<usize>,
    /// Can continue the hunk above or lead into the hunk below.
    pub above: bool,
    pub below: bool,
}
/// Lines revealed at the top and bottom of each gap.
pub(crate) type Shown = HashMap<usize, (usize, usize)>;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Options {
    pub split: bool,
    /// Only with contents.
    pub ignore_space: bool,
    pub expandable: bool,
}

#[derive(Default)]
pub(super) struct Model {
    pub patch: String,
    pub contents: Option<std::sync::Arc<Contents>>,
    pub lines: Vec<Code>,
    pub rows: Vec<Row>,
    pub gaps: Vec<Gap>,
    /// First line of each hunk, where highlighting starts over.
    starts: Vec<usize>,
    old: HashMap<usize, usize>,
    new: HashMap<usize, usize>,
    pub row_of: Vec<usize>,
    pub columns: usize,
}
impl Model {
    pub fn new(
        patch: &str,
        contents: Option<std::sync::Arc<Contents>>,
        options: Options,
        shown: &Shown,
    ) -> Self {
        let quiet = contents.as_ref().filter(|_| options.ignore_space);
        let (hunks, base) = quiet.map_or_else(|| parse(patch), |c| c.hunks());
        let mut model = Self {
            patch: patch.into(),
            ..Default::default()
        };
        let lead = hunks.first().map_or(base.len(), |h| h.lines.start);
        model.lines.extend(&base[..lead]);
        model.rows.extend((0..lead).map(Row::Line));
        let (mut old, mut new) = (1, 1);
        for index in 0..=hunks.len() {
            let hunk = hunks.get(index);
            if hunks.is_empty() || hunk.is_none() && !options.expandable {
                break;
            }
            let length = match (hunk, &contents) {
                (Some(h), _) => {
                    // Broken patches could disagree about the number of unchanged lines.
                    let len = h.new.saturating_sub(new);
                    Some(if h.old.saturating_sub(old) == len {
                        len
                    } else {
                        0
                    })
                }
                (None, Some(c)) => {
                    let left = |text: &Text, at: usize| (text.lines.len() + 1).saturating_sub(at);
                    Some(left(&c.old, old).min(left(&c.new, new)))
                }
                _ => None,
            };
            let (top, bottom) = match (&contents, length) {
                (Some(_), Some(len)) if options.expandable => {
                    let (top, bottom) = shown.get(&index).copied().unwrap_or_default();
                    let top = top.min(len);
                    (top, bottom.min(len - top))
                }
                _ => (0, 0),
            };
            let hidden = length.map(|len| len - top - bottom);
            if let Some(c) = contents.as_deref().filter(|_| top > 0) {
                model.reveal(c, old, new, top);
            }
            let revealed = top + bottom > 0 && hidden == Some(0);
            if !revealed && (hunk.is_some() || hidden != Some(0)) {
                model.rows.push(Row::Gap(model.gaps.len()));
                let open = options.expandable && hidden != Some(0);
                model.gaps.push(Gap {
                    index,
                    header: hunk.map(|h| h.header.clone()).unwrap_or_default(),
                    hidden: hidden.filter(|_| options.expandable),
                    above: open && index > 0,
                    below: open && hunk.is_some(),
                });
            }
            if let Some(c) = contents.as_deref().filter(|_| bottom > 0) {
                let skip = length.unwrap_or(0) - bottom;
                model.reveal(c, old + skip, new + skip, bottom);
            }
            let Some(hunk) = hunk else { break };
            model.starts.push(model.lines.len());
            model.change(&base[hunk.lines.clone()], options.split);
            old = hunk.old + hunk.old_len;
            new = hunk.new + hunk.new_len;
        }
        if options.split {
            for row in &mut model.rows {
                if let Row::Line(i) = *row
                    && model.lines[i].kind == Kind::Same
                {
                    *row = Row::Pair(Some(i), Some(i));
                }
            }
        }
        model.contents = contents;
        model.row_of = vec![0; model.lines.len()];
        for (at, row) in model.rows.iter().enumerate() {
            match *row {
                Row::Line(i) => model.row_of[i] = at,
                Row::Pair(a, b) => {
                    for i in [a, b].into_iter().flatten() {
                        model.row_of[i] = at;
                    }
                }
                Row::Gap(_) => {}
            }
        }
        for (i, line) in model.lines.iter().enumerate() {
            if line.old > 0 {
                model.old.insert(line.old, i);
            }
            if line.new > 0 {
                model.new.insert(line.new, i);
            }
        }
        model.columns = (0..model.lines.len())
            .map(|i| {
                model
                    .text(i, false)
                    .chars()
                    .map(|c| if c == '\t' { 4 } else { 1 })
                    .sum()
            })
            .max()
            .unwrap_or(0);
        model
    }
    fn reveal(&mut self, contents: &Contents, old: usize, new: usize, count: usize) {
        for i in 0..count {
            self.rows.push(Row::Line(self.lines.len()));
            self.lines.push(contents.code(Kind::Same, old + i, new + i));
        }
    }
    fn change(&mut self, lines: &[Code], split: bool) {
        let mut at = 0;
        while at < lines.len() {
            let offset = self.lines.len();
            let count = |kind| {
                move |from: usize| {
                    lines[from..]
                        .iter()
                        .take_while(|line| line.kind == kind)
                        .count()
                }
            };
            let dels = count(Kind::Del)(at);
            let adds = count(Kind::Add)(at + dels);
            if dels + adds == 0 || !split {
                let n = (dels + adds).max(1);
                self.lines.extend(&lines[at..at + n]);
                self.rows.extend((offset..offset + n).map(Row::Line));
                at += n;
                continue;
            }
            self.lines.extend(&lines[at..at + dels + adds]);
            self.rows.extend((0..dels.max(adds)).map(|i| {
                Row::Pair(
                    (i < dels).then_some(offset + i),
                    (i < adds).then_some(offset + dels + i),
                )
            }));
            at += dels + adds;
        }
    }
    /// The text of a line. Ignoring whitespace, both sides of an unchanged line can differ.
    pub fn text(&self, line: usize, left: bool) -> &str {
        let code = &self.lines[line];
        if left
            && code.kind == Kind::Same
            && let Some(text) = self.contents.as_ref().and_then(|c| c.old.get(code.old))
        {
            return text;
        }
        let source = match (code.source, &self.contents) {
            (Source::Old, Some(c)) => &c.old.source,
            (Source::New, Some(c)) => &c.new.source,
            _ => &self.patch,
        };
        &source[code.start..code.end]
    }
    pub fn find(&self, left: bool, number: usize) -> Option<usize> {
        let map = if left { &self.old } else { &self.new };
        map.get(&number).copied()
    }
}

/// The lines GitHub accepts comments on, taken from the unmodified pull request diff.
#[derive(Default)]
pub(super) struct Anchors {
    old: HashMap<usize, Line>,
    new: HashMap<usize, Line>,
}
impl Anchors {
    pub fn new(patch: &str) -> Self {
        let mut anchors = Self::default();
        let (_, lines) = parse(patch);
        let positions = patch_lines(patch).filter(|(line, _)| !line.starts_with("@@ "));
        for (code, (_, position)) in lines.iter().zip(positions) {
            let Some(line) = position else { continue };
            if code.old > 0 {
                // GitHub expects the right side for unchanged lines.
                anchors.old.insert(code.old, line);
            }
            if code.new > 0 {
                anchors.new.insert(code.new, line);
            }
        }
        anchors
    }
    /// `own_left` is false if the left side is not the base of the pull request.
    pub fn get(&self, code: &Code, left: bool, own_left: bool) -> Option<Line> {
        if left {
            self.old.get(&code.old).copied().filter(|_| own_left)
        } else {
            self.new.get(&code.new).copied()
        }
    }
}

/// Changed ranges between two sequences, shortest edit script within a cost limit.
fn changes(a: &[u32], b: &[u32]) -> Vec<(Range<usize>, Range<usize>)> {
    let mut old = vec![false; a.len()];
    let mut new = vec![false; b.len()];
    let mut boxes = vec![(0..a.len(), 0..b.len())];
    let mut forward = vec![];
    let mut backward = vec![];
    while let Some((mut x, mut y)) = boxes.pop() {
        while !x.is_empty() && !y.is_empty() && a[x.start] == b[y.start] {
            x.start += 1;
            y.start += 1;
        }
        while !x.is_empty() && !y.is_empty() && a[x.end - 1] == b[y.end - 1] {
            x.end -= 1;
            y.end -= 1;
        }
        let split = (!x.is_empty() && !y.is_empty())
            .then(|| middle(&a[x.clone()], &b[y.clone()], &mut forward, &mut backward))
            .flatten()
            .filter(|p| *p != (0, 0) && *p != (x.len(), y.len()));
        if let Some((i, j)) = split {
            boxes.push((x.start + i..x.end, y.start + j..y.end));
            boxes.push((x.start..x.start + i, y.start..y.start + j));
        } else {
            old[x].fill(true);
            new[y].fill(true);
        }
    }
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let start = (i, j);
        while old.get(i) == Some(&true) {
            i += 1;
        }
        while new.get(j) == Some(&true) {
            j += 1;
        }
        if start != (i, j) {
            out.push((start.0..i, start.1..j));
        } else {
            i += 1;
            j += 1;
        }
    }
    out
}

/// Splits the problem where a search from both ends meets (Myers, linear space).
/// Any point gives a correct diff, so giving up on very different texts is safe.
fn middle(
    a: &[u32],
    b: &[u32],
    forward: &mut Vec<isize>,
    backward: &mut Vec<isize>,
) -> Option<(usize, usize)> {
    const COST: isize = 1500;
    let (n, m) = (a.len() as isize, b.len() as isize);
    let delta = n - m;
    let odd = delta & 1 != 0;
    let max = ((n + m + 1) / 2).min(COST);
    let at = |k: isize| (k + max + 1) as usize;
    for v in [&mut *forward, &mut *backward] {
        v.clear();
        v.resize((2 * max + 3) as usize, 0);
    }
    let point = |x: isize, y: isize| Some((x.clamp(0, n) as usize, y.clamp(0, m) as usize));
    for d in 0..=max {
        for k in (-d..=d).rev().step_by(2) {
            let mut x = if k == -d || k != d && forward[at(k - 1)] < forward[at(k + 1)] {
                forward[at(k + 1)]
            } else {
                forward[at(k - 1)] + 1
            };
            let (x0, y0) = (x, x - k);
            while x < n && x - k < m && x >= k && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            forward[at(k)] = x;
            if odd && (k - delta).abs() < d && x + backward[at(delta - k)] >= n {
                return point(x0, y0);
            }
        }
        for k in (-d..=d).rev().step_by(2) {
            let mut x = if k == -d || k != d && backward[at(k - 1)] < backward[at(k + 1)] {
                backward[at(k + 1)]
            } else {
                backward[at(k - 1)] + 1
            };
            while x < n
                && x - k < m
                && x >= k
                && a[(n - 1 - x) as usize] == b[(m - 1 - x + k) as usize]
            {
                x += 1;
            }
            backward[at(k)] = x;
            if !odd && (k - delta).abs() <= d && x + forward[at(delta - k)] >= n {
                return point(n - x, m - x + k);
            }
        }
    }
    None
}

/// Highlights a patch line by line, with separate states for the old and the new file.
pub(super) struct Scanner {
    lang: Option<u8>,
    old: State,
    new: State,
}
impl Scanner {
    pub fn new(path: &str) -> Self {
        Self {
            lang: syntax::language(path),
            old: State::default(),
            new: State::default(),
        }
    }
    pub fn start<'a>(&mut self, lines: impl Iterator<Item = (Kind, &'a str)> + Clone) {
        let side = |skip| {
            lines
                .clone()
                .filter(move |(kind, _)| *kind != skip && *kind != Kind::Meta)
                .map(|(_, text)| text)
        };
        self.old = syntax::opening(self.lang, side(Kind::Add));
        self.new = syntax::opening(self.lang, side(Kind::Del));
    }
    pub fn line(&mut self, kind: Kind, text: &str) -> Box<[Span]> {
        let text = syntax::display(text);
        match kind {
            Kind::Meta => Box::new([]),
            Kind::Del => syntax::scan(self.lang, &text, &mut self.old),
            Kind::Add => syntax::scan(self.lang, &text, &mut self.new),
            Kind::Same if self.old == self.new => {
                let spans = syntax::scan(self.lang, &text, &mut self.new);
                self.old = self.new;
                spans
            }
            Kind::Same => {
                syntax::scan(self.lang, &text, &mut self.old);
                syntax::scan(self.lang, &text, &mut self.new)
            }
        }
    }
}

/// Lazily highlighted lines of a model. Opening a large file only scans what is visible.
pub(super) struct Colors {
    scanner: Scanner,
    lines: Vec<Box<[Span]>>,
    files: [(State, Vec<Box<[Span]>>); 2],
}
impl Colors {
    pub fn new(path: &str) -> Self {
        Self {
            scanner: Scanner::new(path),
            lines: vec![],
            files: Default::default(),
        }
    }
    pub fn get(&mut self, model: &Model, line: usize, left: bool) -> &[Span] {
        let code = &model.lines[line];
        if let Some(contents) = &model.contents
            && code.kind != Kind::Meta
        {
            // With the whole file there is no need to guess how a hunk starts.
            let left = left && code.kind == Kind::Same || code.kind == Kind::Del;
            let (text, number) = if left {
                (&contents.old, code.old)
            } else {
                (&contents.new, code.new)
            };
            let (state, done) = &mut self.files[usize::from(left)];
            while done.len() < number {
                let text = syntax::display(text.get(done.len() + 1).unwrap_or_default());
                done.push(syntax::scan(self.scanner.lang, &text, state));
            }
            return &done[number - 1];
        }
        while self.lines.len() <= line {
            let i = self.lines.len();
            if let Ok(hunk) = model.starts.binary_search(&i) {
                let end = model.starts.get(hunk + 1).copied();
                let lines = &model.lines[i..end.unwrap_or(model.lines.len())];
                self.scanner.start(
                    lines
                        .iter()
                        .take(400)
                        .enumerate()
                        .map(|(n, l)| (l.kind, model.text(i + n, false))),
                );
            }
            let text = model.text(i, false);
            self.lines
                .push(self.scanner.line(model.lines[i].kind, text));
        }
        &self.lines[line]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn model(patch: &str, options: Options) -> Model {
        Model::new(patch, None, options, &Shown::new())
    }
    const SPLIT: Options = Options {
        split: true,
        ignore_space: false,
        expandable: false,
    };
    const EXPAND: Options = Options {
        split: false,
        ignore_space: false,
        expandable: true,
    };

    #[test]
    fn unified_rows_keep_line_numbers_across_hunks() {
        let m = model(
            "@@ -21,2 +90,2 @@\r\n-old\r\n+new\r\n context\r\n@@ -77 +4 @@\n-Ü\n+🙂\n\\ No newline",
            Options::default(),
        );
        let numbers: Vec<_> = m.lines.iter().map(|l| (l.old, l.new)).collect();
        assert_eq!(
            numbers,
            [(21, 0), (0, 90), (22, 91), (77, 0), (0, 4), (0, 0)]
        );
        assert_eq!(m.text(4, false), "🙂");
        assert_eq!(m.text(2, true), "context");
        assert_eq!(m.rows[4], Row::Gap(1));
        assert_eq!(m.gaps[1].header, "@@ -77 +4 @@");
        assert!(!m.gaps[1].above && m.gaps[1].hidden.is_none());
        assert_eq!(m.find(true, 77), Some(3));
        assert!(model("", EXPAND).rows.is_empty());
    }

    #[test]
    fn split_rows_pair_changes_and_repeat_context() {
        let m = model("@@ -1,4 +1,3 @@\n a\n-b\n-c\n+d\n e\n+f", SPLIT);
        assert_eq!(
            m.rows[1..],
            [
                Row::Pair(Some(0), Some(0)),
                Row::Pair(Some(1), Some(3)),
                Row::Pair(Some(2), None),
                Row::Pair(Some(4), Some(4)),
                Row::Pair(None, Some(5)),
            ]
        );
        assert_eq!(m.row_of[2], 3);
    }

    fn file(range: Range<usize>) -> String {
        range.map(|n| format!("line {n}\n")).collect()
    }
    fn sample() -> (&'static str, Arc<Contents>) {
        let old = file(1..101);
        let new = old
            .replace("line 40\n", "forty\nextra\n")
            .replace("line 80\n", "");
        let patch = "@@ -39,3 +39,4 @@\n line 39\n-line 40\n+forty\n+extra\n line 41\n@@ -79,3 +80,2 @@\n line 79\n-line 80\n line 81";
        let contents = Contents::new(old, new);
        assert!(contents.fits(patch));
        assert!(!contents.fits(&patch.replace("line 41", "line 42")));
        (patch, Arc::new(contents))
    }

    #[test]
    fn gaps_know_their_size_and_reveal_real_lines() {
        let (patch, contents) = sample();
        let before = model(patch, EXPAND);
        assert_eq!(
            before.gaps.iter().map(|g| g.hidden).collect::<Vec<_>>(),
            [Some(38), Some(37), None]
        );
        assert!(!before.gaps[0].above && before.gaps[0].below);
        assert!(before.gaps[2].above && !before.gaps[2].below);

        let shown = Shown::from([(0, (0, 20)), (1, (20, 5)), (2, (900, 0))]);
        let m = Model::new(patch, Some(contents.clone()), EXPAND, &shown);
        assert_eq!(m.gaps.len(), 2);
        assert_eq!((m.gaps[0].hidden, m.gaps[1].hidden), (Some(18), Some(12)));
        assert_eq!((m.lines[0].old, m.lines[0].new), (19, 19));
        let line = &m.lines[m.find(false, 60).unwrap()];
        assert_eq!((line.kind, line.old), (Kind::Same, 59));
        assert_eq!(m.text(m.find(false, 60).unwrap(), false), "line 59");
        let last = m.lines.last().unwrap();
        assert_eq!((last.old, last.new), (100, 100));
        for line in m.lines.iter().filter(|l| l.kind == Kind::Same) {
            assert_eq!(contents.old.get(line.old), contents.new.get(line.new));
        }
        let all = Shown::from([(1, (usize::MAX, 0))]);
        let m = Model::new(patch, Some(contents), EXPAND, &all);
        assert_eq!(m.gaps.iter().map(|g| g.index).collect::<Vec<_>>(), [0, 2]);
    }

    #[test]
    fn revealed_lines_have_no_anchor_and_context_belongs_to_the_right() {
        let (patch, contents) = sample();
        let anchors = Anchors::new(patch);
        let shown = Shown::from([(1, (usize::MAX, 0))]);
        let m = Model::new(patch, Some(contents), EXPAND, &shown);
        let get = |left, n, own| anchors.get(&m.lines[m.find(left, n).unwrap()], left, own);
        assert_eq!(get(false, 60, true), None);
        assert_eq!(get(true, 59, true), None);
        assert_eq!(
            get(true, 40, true),
            Some(Line {
                hunk: 1,
                left: true,
                number: 40
            })
        );
        assert_eq!(get(true, 40, false), None);
        let same = Some(Line {
            hunk: 2,
            left: false,
            number: 81,
        });
        assert_eq!(get(false, 81, true), same);
        assert_eq!(get(true, 81, true), same);
    }

    #[test]
    fn ignoring_whitespace_keeps_real_changes_and_their_anchors() {
        let old = "a\nif x {\ncall();\n}\nb\nc\nd\ne\nf\ng\nh\nlast\n";
        let new = "a\nif x {\n    call();\n    }\nb\nc\nd\ne\nf\ng\nh\nfinal\n";
        let patch = "@@ -1,7 +1,7 @@\n a\n if x {\n-call();\n-}\n+    call();\n+    }\n b\n c\n d\n@@ -9,4 +9,4 @@\n f\n g\n h\n-last\n+final";
        let contents = Arc::new(Contents::new(old.into(), new.into()));
        assert!(contents.fits(patch));
        let quiet = Options {
            split: true,
            ignore_space: true,
            expandable: true,
        };
        let m = Model::new(patch, Some(contents.clone()), quiet, &Shown::new());
        assert_eq!(m.gaps.len(), 1);
        assert_eq!(m.gaps[0].header, "@@ -9,4 +9,4 @@");
        assert_eq!(m.lines.iter().filter(|l| l.kind != Kind::Same).count(), 2);

        let all = Shown::from([(0, (0, usize::MAX))]);
        let m = Model::new(patch, Some(contents), quiet, &all);
        let line = m.find(false, 3).unwrap();
        assert_eq!(m.text(line, true), "call();");
        assert_eq!(m.text(line, false), "    call();");
        let anchors = Anchors::new(patch);
        let side = |left| anchors.get(&m.lines[line], left, true).unwrap().side();
        assert_eq!((side(true), side(false)), ("LEFT", "RIGHT"));
        assert_eq!(
            anchors.get(&m.lines[m.find(false, 8).unwrap()], false, true),
            None
        );

        let same = Contents::new("a\n b".into(), "a\nb  \n".into());
        assert!(same.quiet.is_empty());
    }

    #[test]
    fn whitespace_hunks_handle_empty_and_new_files() {
        let quiet = Options {
            ignore_space: true,
            ..EXPAND
        };
        for (old, new, count) in [
            ("", "a\nb\n", 2),
            ("a\nb\n", "", 2),
            ("", "", 0),
            ("x", "y", 2),
        ] {
            let contents = Arc::new(Contents::new(old.into(), new.into()));
            let m = Model::new("", Some(contents), quiet, &Shown::new());
            assert_eq!(m.lines.len(), count, "{old:?} {new:?}");
        }
        let contents = Arc::new(Contents::new(String::new(), "a\nb".into()));
        let m = Model::new(
            "@@ -0,0 +1,2 @@\n+a\n+b",
            Some(contents),
            EXPAND,
            &Shown::new(),
        );
        assert_eq!(m.gaps.len(), 1);
        assert_eq!(m.gaps[0].hidden, Some(0));
    }

    #[test]
    fn edit_scripts_rebuild_the_new_text() {
        let mut seed = 11u64;
        let mut random = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for round in 0..400 {
            let a: Vec<u32> = (0..random(40)).map(|_| random(6) as u32).collect();
            let b: Vec<u32> = if round % 2 == 0 {
                a.iter().copied().filter(|_| random(4) > 0).collect()
            } else {
                (0..random(40)).map(|_| random(6) as u32).collect()
            };
            let edits = changes(&a, &b);
            let (mut i, mut out) = (0, Vec::<u32>::new());
            for (x, y) in &edits {
                out.extend(&a[i..x.start]);
                assert_eq!(out, b[..y.start]);
                out.extend(&b[y.clone()]);
                i = x.end;
            }
            out.extend(&a[i..]);
            assert_eq!(out, b);
            if round % 2 == 0 {
                let cost: usize = edits.iter().map(|(x, y)| x.len() + y.len()).sum();
                assert_eq!(cost, a.len() - b.len());
            }
        }
        // Completely different texts give up early instead of taking quadratic time.
        let a: Vec<u32> = (0..60_000).collect();
        let b: Vec<u32> = (60_000..120_000).collect();
        assert_eq!(changes(&a, &b), [(0..60_000, 0..60_000)]);
    }

    #[test]
    fn colors_track_old_and_new_text_separately() {
        let patch = "@@ -1,3 +1,3 @@\n-/* old\n+let a = 1;\n let b = 2;\n@@ -9 +9 @@\n let c = 3;";
        let m = model(patch, Options::default());
        let mut colors = Colors::new("a.rs");
        assert_eq!(colors.get(&m, 3, false)[0].2, syntax::Token::Keyword);
        assert_eq!(colors.get(&m, 0, false)[0].2, syntax::Token::Comment);
        assert_eq!(colors.get(&m, 2, false)[0].2, syntax::Token::Keyword);
        // The whole file shows that the hunk starts inside a comment.
        let text = "/*\na\nb\n*/\n";
        let contents = Arc::new(Contents::new(text.into(), text.replace('b', "c")));
        let m = Model::new("@@ -3 +3 @@\n-b\n+c", Some(contents), EXPAND, &Shown::new());
        let mut colors = Colors::new("a.rs");
        assert_eq!(colors.get(&m, 0, false)[0].2, syntax::Token::Comment);
        assert_eq!(colors.get(&m, 1, false)[0].2, syntax::Token::Comment);
    }

    #[test]
    #[ignore = "local performance measurement"]
    fn measure_diff() {
        let source = format!(
            "@@ -0,0 +1,50000 @@\n{}",
            "+const sample = 42; // note\n".repeat(50000)
        );
        let start = std::time::Instant::now();
        let m = model(&source, SPLIT);
        let parse = start.elapsed();
        let start = std::time::Instant::now();
        Colors::new("a.ts").get(&m, 60, false);
        let first = start.elapsed();
        let start = std::time::Instant::now();
        Colors::new("a.ts").get(&m, 49_999, false);
        println!(
            "50000 lines: parse {parse:?}, first screen {first:?}, all colors {:?}",
            start.elapsed()
        );
    }
}
