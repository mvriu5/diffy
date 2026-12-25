use super::*;
use gpui::{FontStyle, HighlightStyle, StyledText};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

/// Colors are resolved while rendering, so parsed text outlives a theme change.
#[derive(Clone, Copy, Hash)]
struct Look {
    bold: bool,
    italic: bool,
    link: bool,
    code: bool,
}
impl Look {
    fn style(self) -> HighlightStyle {
        HighlightStyle {
            color: Some(rgb(if self.link { 0x58a6ff } else { FG }).into()),
            font_weight: self.bold.then_some(FontWeight::SEMIBOLD),
            font_style: self.italic.then_some(FontStyle::Italic),
            background_color: self.code.then_some(rgb(LINE).into()),
            ..Default::default()
        }
    }
}

/// Parsed text by content. The least recently used half goes first.
pub(super) struct Cache<T> {
    entries: HashMap<u64, (String, std::rc::Rc<T>, u64)>,
    bytes: usize,
    clock: u64,
    max: usize,
}
impl<T> Cache<T> {
    pub(super) fn new(max: usize) -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
            max,
        }
    }
    pub(super) fn get(&mut self, source: &str, parse: impl FnOnce(&str) -> T) -> std::rc::Rc<T> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        // Short table cells still cost an entry.
        const OVERHEAD: usize = 256;
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        let key = hasher.finish();
        self.clock += 1;
        if let Some((text, value, used)) = self.entries.get_mut(&key)
            && text == source
        {
            *used = self.clock;
            return value.clone();
        }
        let value = std::rc::Rc::new(parse(source));
        if source.len() + OVERHEAD > self.max {
            return value;
        }
        self.bytes += source.len() + OVERHEAD;
        if let Some((text, ..)) = self
            .entries
            .insert(key, (source.to_owned(), value.clone(), self.clock))
        {
            self.bytes -= text.len() + OVERHEAD;
        }
        while self.bytes > self.max {
            let mut ages: Vec<_> = self.entries.values().map(|e| e.2).collect();
            let middle = ages.len() / 2;
            let limit = *ages.select_nth_unstable(middle).1;
            self.entries.retain(|_, e| e.2 >= limit);
            self.bytes = self.entries.values().map(|e| e.0.len() + OVERHEAD).sum();
        }
        value
    }
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

thread_local! {
    static BLOCKS: std::cell::RefCell<Cache<Vec<Block>>> =
        std::cell::RefCell::new(Cache::new(6 << 20));
    // Growing answers would push finished ones out of the cache.
    static LIVE: std::cell::RefCell<Cache<Vec<Block>>> =
        std::cell::RefCell::new(Cache::new(1 << 18));
}
fn blocks(source: &str, live: bool) -> std::rc::Rc<Vec<Block>> {
    if live { &LIVE } else { &BLOCKS }.with_borrow_mut(|cache| cache.get(source, parse))
}
pub(super) fn clear_cache() {
    BLOCKS.with_borrow_mut(Cache::clear);
    LIVE.with_borrow_mut(Cache::clear);
}

#[test]
fn cache_reuses_equal_text_and_stays_bounded() {
    let parsed = std::cell::Cell::new(0);
    let mut cache = Cache::new(4096);
    let mut get = |s: &str| {
        cache.get(s, |s| {
            parsed.set(parsed.get() + 1);
            s.len()
        })
    };
    assert_eq!((*get("a"), *get("a"), parsed.get()), (1, 1, 1));
    for i in 0..200 {
        get(&format!("entry {i}"));
        get("a");
    }
    assert_eq!(parsed.get(), 201, "recently used text stays");
    assert!(cache.bytes <= 4096 && cache.entries.len() <= 16);
    // One long text over the limit is still returned.
    assert_eq!(*cache.get(&"x".repeat(9000), str::len), 9000);
    assert!(cache.bytes <= 4096);
    assert_eq!(*cache.get("a", |_| panic!("evicted hot entry")), 1);
}

#[derive(Default)]
struct Block {
    image: Option<String>,
    text: String,
    ranges: Vec<(Range<usize>, Look)>,
    bold: bool,
    italic: bool,
    link: bool,
    links: Vec<(Range<usize>, String)>,
    heading: usize,
    bullet: bool,
    code: bool,
}

/// Everything that decides how tall a block is.
impl std::hash::Hash for Block {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (&self.text, &self.ranges).hash(state);
        (self.heading, self.bullet, self.code).hash(state);
    }
}

impl Block {
    fn push_text(&mut self, text: &str) {
        if self.code || self.link {
            self.push(text, false);
            return;
        }
        let mut at = 0;
        for (range, url) in notes::live::bare_links(text) {
            self.push(&text[at..range.start], false);
            let start = self.text.len();
            self.link = true;
            self.push(&text[range.clone()], false);
            self.link = false;
            self.links.push((start..self.text.len(), url));
            at = range.end;
        }
        self.push(&text[at..], false);
    }
    fn push(&mut self, part: &str, inline_code: bool) {
        let start = self.text.len();
        self.text.push_str(part);
        if !part.is_empty() && (self.bold || self.italic || inline_code || self.link) {
            self.ranges.push((
                start..self.text.len(),
                Look {
                    bold: self.bold,
                    italic: self.italic,
                    link: self.link,
                    code: inline_code,
                },
            ))
        }
    }
    fn finish(&mut self, out: &mut Vec<Block>) {
        if self.image.is_some() || !self.text.is_empty() {
            out.push(std::mem::take(self))
        }
        *self = Self::default()
    }
    fn styles(&self) -> Vec<(Range<usize>, HighlightStyle)> {
        self.ranges
            .iter()
            .map(|(range, look)| (range.clone(), look.style()))
            .collect()
    }
    fn render(
        &self,
        ranges: Vec<(Range<usize>, HighlightStyle)>,
        first: bool,
        second: bool,
        selected: Option<Range<usize>>,
    ) -> (Div, StyledText) {
        let styled = StyledText::new(self.text.clone()).with_highlights(merge(ranges, selected));
        let el = div()
            .flex_none()
            .text_size(px(TITLE))
            .text_color(rgb(FG))
            .line_height(px(22.))
            .when(self.bullet, |el| {
                el.ml(px(26.))
                    .relative()
                    .child(label("○", FG, 11.).absolute().left(px(-16.)).top_0())
            })
            .when(!first, |el| {
                el.mt(px(if self.heading > 0 {
                    20.
                } else if self.bullet && !second {
                    4.
                } else {
                    10.
                }))
            })
            .when(self.heading > 0, |el| {
                let size = match self.heading {
                    1 => 22.,
                    2 => 18.,
                    3 => HEADING,
                    _ => TITLE,
                };
                el.when(self.heading <= 2, |el| {
                    el.pb(px(6.)).border_b_1().border_color(rgb(LINE))
                })
                .line_height(px(size * 1.25))
                .text_size(px(size))
                .text_color(rgb(FG))
                .font_weight(FontWeight::SEMIBOLD)
            })
            .when(self.code, |el| {
                el.font_family("Geist Mono")
                    .bg(rgb(0x171717))
                    .p(px(10.))
                    .rounded(px(6.))
            });
        (el, styled)
    }
}

const SELECTION: u32 = 0x4493f84d;

/// Formatting runs plus the selection, as the sorted, non-overlapping runs StyledText needs.
fn merge(
    ranges: Vec<(Range<usize>, HighlightStyle)>,
    selected: Option<Range<usize>>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(sel) = selected.filter(|r| r.start < r.end) else {
        return ranges;
    };
    let mut cuts = vec![sel.start, sel.end];
    for (r, _) in &ranges {
        cuts.push(r.start);
        cuts.push(r.end);
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = vec![];
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let base = ranges.iter().find(|(r, _)| r.start <= a && b <= r.end);
        let inside = sel.start <= a && b <= sel.end;
        if base.is_none() && !inside {
            continue;
        }
        let mut style = base.map(|(_, s)| *s).unwrap_or_default();
        if inside {
            style.background_color = Some(gpui::rgba(SELECTION).into())
        }
        out.push((a..b, style))
    }
    out
}

/// A selection in one rendered markdown text: (block, byte offset) at both ends.
#[derive(Clone)]
pub(super) struct Selection {
    pub key: String,
    pub source: String,
    pub anchor: (usize, usize),
    pub head: (usize, usize),
    pub dragging: bool,
}
impl Selection {
    fn span(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }
    fn within(&self, block: usize, len: usize) -> Option<Range<usize>> {
        let (start, end) = self.span();
        if block < start.0 || block > end.0 {
            return None;
        }
        let from = if block == start.0 { start.1 } else { 0 };
        let to = if block == end.0 { end.1 } else { len };
        (from < to).then_some(from..to.min(len))
    }
    /// The selected plain text, one line per block.
    pub fn text(&self) -> String {
        blocks(&self.source, false)
            .iter()
            .enumerate()
            .filter_map(|(i, b)| self.within(i, b.text.len()).map(|r| b.text[r].to_owned()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn word_at(text: &str, at: usize) -> Range<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| word(*c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .find(|(_, c)| !word(*c))
        .map_or(text.len(), |(i, _)| at + i);
    start..end
}

// Read only the src attribute. No HTML is rendered or executed.
fn html_images(html: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for tag in html.split('<').skip(1) {
        let Some((tag, _)) = tag.split_once('>') else {
            continue;
        };
        let Some((name, mut rest)) = tag.split_once(char::is_whitespace) else {
            continue;
        };
        if !name.eq_ignore_ascii_case("img") {
            continue;
        }
        loop {
            rest = rest.trim_start();
            let Some((attr, tail)) = rest.split_once('=') else {
                break;
            };
            rest = tail.trim_start();
            let Some(first) = rest.chars().next() else {
                break;
            };
            let value;
            if first == '"' || first == char::from(39) {
                let Some((v, r)) = rest[1..].split_once(first) else {
                    break;
                };
                value = v;
                rest = r;
            } else {
                (value, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            }
            if attr.trim().eq_ignore_ascii_case("src") {
                urls.push(value.replace("&amp;", "&"));
                break;
            }
        }
    }
    urls
}
#[test]
fn markdown_and_github_html_images_keep_their_order() {
    let blocks = parse(
        "Before ![sample](./a.png) after\n\n<img width=\"100\" alt=\"image\" src=\"https://github.com/user-attachments/assets/abcd\" />\n\n`![code](x)`",
    );
    let paths: Vec<_> = blocks.iter().filter_map(|b| b.image.as_deref()).collect();
    assert_eq!(
        paths,
        ["./a.png", "https://github.com/user-attachments/assets/abcd"]
    );
    assert!(blocks.iter().any(|b| b.text == "sample"));
    assert_eq!(
        html_images("<IMG src='a&amp;b'><img src=b.png>"),
        ["a&b", "b.png"]
    );
    assert!(html_images("<script src='x'></script><img data-src='y'>").is_empty());
}
fn parse(source: &str) -> Vec<Block> {
    let mut block = Block::default();
    let mut out = vec![];
    for event in Parser::new_ext(
        source,
        Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH,
    ) {
        if block.image.is_some() {
            match event {
                Event::End(TagEnd::Image) => block.finish(&mut out),
                Event::Text(v) | Event::Code(v) => block.text.push_str(&v),
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                block.finish(&mut out);
                block.image = Some(dest_url.to_string());
            }
            Event::Html(v) | Event::InlineHtml(v) => {
                for src in html_images(&v) {
                    block.finish(&mut out);
                    block.image = Some(src);
                    block.finish(&mut out);
                }
            }
            Event::Start(Tag::Heading { level, .. }) => block.heading = level as usize,
            Event::Start(Tag::CodeBlock(_)) => block.code = true,
            Event::Start(Tag::Strong) => block.bold = true,
            Event::End(TagEnd::Strong) => block.bold = false,
            Event::Start(Tag::Emphasis) => block.italic = true,
            Event::End(TagEnd::Emphasis) => block.italic = false,
            Event::Start(Tag::Link { dest_url, .. }) => {
                block.link = true;
                let at = block.text.len();
                block.links.push((at..at, dest_url.into_string()));
            }
            Event::End(TagEnd::Link) => {
                block.link = false;
                if let Some((range, _)) = block.links.last_mut() {
                    range.end = block.text.len();
                }
            }
            Event::Start(Tag::Item) => {
                block.finish(&mut out);
                block.bullet = true
            }
            Event::Text(s) => block.push_text(&s),
            Event::Code(s) => block.push(&format!(" {s} "), true),
            Event::TaskListMarker(checked) => block.push(if checked { "☑ " } else { "☐ " }, false),
            Event::SoftBreak | Event::HardBreak => block.push("\n", false),
            Event::End(
                TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::Item | TagEnd::CodeBlock,
            ) => block.finish(&mut out),
            _ => {}
        }
    }
    block.finish(&mut out);
    out
}

#[test]
fn bare_chat_links_ignore_code_and_preserve_explicit_targets() {
    let blocks = parse(
        "🚀 https://example.org/a, **www.example.org** `https://code.org` [https://label.org](https://target.org)\n\n```\nhttps://code.org\n```",
    );
    let links: Vec<_> = blocks
        .iter()
        .flat_map(|b| {
            b.links
                .iter()
                .map(|(r, target)| (&b.text[r.clone()], target.as_str()))
        })
        .collect();
    assert_eq!(
        links,
        [
            ("https://example.org/a", "https://example.org/a"),
            ("www.example.org", "https://www.example.org/"),
            ("https://label.org", "https://target.org")
        ]
    );
}

#[test]
fn formatted_links_keep_distinct_click_targets_and_byte_ranges() {
    let blocks =
        parse("🚀 [**Öffnen**](http://127.0.0.1:4181/) · [Changelog](http://localhost:4181/log)");
    let block = &blocks[0];
    let links: Vec<_> = block
        .links
        .iter()
        .map(|(range, url)| (&block.text[range.clone()], url.as_str()))
        .collect();
    assert_eq!(
        links,
        [
            ("Öffnen", "http://127.0.0.1:4181/"),
            ("Changelog", "http://localhost:4181/log")
        ]
    );
}

// Plain quotes stay text-only.
pub(super) fn body(source: &str) -> Div {
    let mut out = col();
    for (i, block) in blocks(source, false).iter().enumerate() {
        let (el, styled) = block.render(block.styles(), i == 0, i == 1, None);
        out = out.child(el.child(styled))
    }
    out
}

/// Like `body`, but the text can be selected with the mouse and copied with Ctrl+C.
pub(super) fn selectable(
    board: &Board,
    key: &str,
    source: &str,
    item: Option<&V>,
    cx: &mut Context<Board>,
) -> Div {
    stream_text(board, key, source, item, None, false, cx)
}
pub(super) fn stream_text(
    board: &Board,
    key: &str,
    source: &str,
    item: Option<&V>,
    fade: Option<(std::time::Instant, usize)>,
    live: bool,
    cx: &mut Context<Board>,
) -> Div {
    let selection = board.text_sel.as_ref().filter(|s| s.key == key);
    let mut out = col();
    let blocks = blocks(source, live);
    let source: gpui::SharedString = source.to_owned().into();
    let mut gallery = Vec::new();
    let mut images = HashMap::new();
    if let Some(item) = item {
        for (i, block) in blocks.iter().enumerate() {
            if let Some(src) = &block.image
                && let Some(src) =
                    api::media_fetch::Source::parse(src, repo(item), text(item, "headRefOid"))
            {
                images.insert(i, gallery.len());
                gallery.push(src);
            }
        }
    }
    let gallery = Arc::new(gallery);
    let total = blocks.len();
    let build = |i: usize, block: &Block, cx: &mut Context<Board>| -> gpui::AnyElement {
        let mut styles = block.styles();
        if let Some(&index) = images.get(&i) {
            return board
                .inline_image(
                    format!("image-{key}-{i}"),
                    gallery.clone(),
                    index,
                    &block.text,
                    cx,
                )
                .into_any_element();
        }
        if block.image.is_some() && block.text.is_empty() {
            return label("Image unavailable", DIM, 12.).into_any_element();
        }
        if i + 1 == total
            && let Some((at, n)) = fade
            && at.elapsed().as_millis() < 190
        {
            let progress = (at.elapsed().as_secs_f32() / 0.19).min(1.);
            let mut rest = block.text.as_str();
            for j in 0..n {
                rest = rest.trim_end();
                if rest.is_empty() {
                    break;
                }
                let end = rest.len();
                let word = rest.rsplit(char::is_whitespace).next().unwrap_or("");
                let start = end - word.len();
                rest = &rest[..start];
                if styles.iter().any(|(r, _)| r.start < end && r.end > start) {
                    continue;
                }
                let light = (progress + j as f32 / (n * 2) as f32).min(1.);
                styles.push((
                    start..end,
                    HighlightStyle {
                        color: Some(tinted(FG, (90. + 165. * light) as u8).into()),
                        ..Default::default()
                    },
                ))
            }
            styles.sort_by_key(|(r, _)| r.start)
        }
        let selected = selection.and_then(|s| s.within(i, block.text.len()));
        let parsed = blocks.clone();
        let (el, styled) = block.render(styles, i == 0, i == 1, selected);
        let layout = styled.layout().clone();
        let (ranges, urls): (Vec<_>, Vec<_>) = block
            .links
            .iter()
            .filter_map(|(range, href)| {
                let url = chat::browser::http_url(href)?;
                Some((range.clone(), url))
            })
            .unzip();
        let styled = if urls.is_empty() {
            styled.into_any_element()
        } else {
            let board = cx.weak_entity();
            let chat = key.starts_with("chat-") || key.starts_with("preview-");
            gpui::InteractiveText::new(gpui::SharedString::from(format!("link-{key}-{i}")), styled)
                .on_click(ranges, move |which, _, cx| {
                    let _ = board.update(cx, |b, cx| {
                        if b.text_sel.as_ref().is_some_and(|s| s.anchor != s.head) {
                            return;
                        }
                        if chat && cfg!(windows) {
                            b.chat_mut().inspector.open_url(urls[which].clone());
                            cx.notify();
                        } else {
                            cx.open_url(&urls[which]);
                        }
                    });
                })
                .into_any_element()
        };
        let at =
            move |p: gpui::Point<gpui::Pixels>| layout.index_for_position(p).unwrap_or_else(|i| i);
        let move_at = at.clone();
        let (key, source) = (key.to_owned(), source.clone());
        let drag_key = key.clone();
        el.cursor(gpui::CursorStyle::IBeam)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                    let plain = parsed[i].text.as_str();
                    let index = at(e.position).min(plain.len());
                    let (anchor, head) = match e.click_count {
                        1 if e.modifiers.shift
                            && b.text_sel.as_ref().is_some_and(|s| s.key == key) =>
                        {
                            (b.text_sel.as_ref().unwrap().anchor, (i, index))
                        }
                        1 => ((i, index), (i, index)),
                        2 => {
                            let w = word_at(plain, index);
                            ((i, w.start), (i, w.end))
                        }
                        _ => ((i, 0), (i, plain.len())),
                    };
                    b.text_sel = Some(Selection {
                        key: key.clone(),
                        source: source.to_string(),
                        anchor,
                        head,
                        dragging: e.click_count == 1,
                    });
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(move |b, e: &gpui::MouseMoveEvent, _, cx| {
                if let Some(s) = b.text_sel.as_mut()
                    && s.key == drag_key
                    && s.dragging
                {
                    if !e.dragging() {
                        s.dragging = false;
                        return;
                    }
                    let head = (i, move_at(e.position));
                    if s.head != head {
                        s.head = head;
                        cx.notify()
                    }
                }
            }))
            .child(styled)
            .into_any_element()
    };
    // Long texts are drawn in groups, so that only the ones near the viewport are built.
    const GROUP: usize = 8;
    let last = total.saturating_sub(1) / GROUP;
    for (index, group) in blocks.chunks(GROUP).enumerate() {
        let first = index * GROUP;
        let mut views = || {
            let group = group.iter().enumerate();
            group
                .map(|(i, block)| build(first + i, block, cx))
                .collect::<Vec<_>>()
        };
        // Images change their height once they are loaded, and the end may still be written.
        if index == last || group.iter().any(|block| block.image.is_some()) {
            out = out.children(views());
            continue;
        }
        out = out.child(lazily(("text", key, index), group, || {
            col().min_w_0().children(views()).into_any_element()
        }));
    }
    out
}
