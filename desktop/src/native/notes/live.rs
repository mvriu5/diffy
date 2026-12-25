use super::*;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Reference {
    pub token: String,
    pub url: String,
    pub pull: bool,
}

impl Reference {
    pub fn from_url(url: &str) -> Option<Self> {
        let path = url
            .strip_prefix("https://github.com/")?
            .trim_end_matches('/');
        let mut parts = path.split('/');
        let owner = parts.next()?;
        let repo = parts.next()?;
        let pull = match parts.next()? {
            "issues" => false,
            "pull" => true,
            _ => return None,
        };
        let number = parts.next()?.parse::<u64>().ok()?;
        if number == 0
            || parts.next().is_some()
            || ![owner, repo].iter().all(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            })
        {
            return None;
        }
        let mark = if pull { '!' } else { '#' };
        Some(Self {
            token: format!("@{owner}/{repo}{mark}{number}"),
            url: url.into(),
            pull,
        })
    }
}

fn references(text: &str) -> impl Iterator<Item = (Range<usize>, Reference)> + '_ {
    text.match_indices('@').filter_map(move |(start, _)| {
        if start > 0 && text[..start].chars().next_back()?.is_alphanumeric() {
            return None;
        }
        let tail = &text[start + 1..];
        let split = tail
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || b"-_./".contains(c))
            .count();
        let kind = match tail.as_bytes().get(split)? {
            b'#' => "issues",
            b'!' => "pull",
            _ => return None,
        };
        let digits = &tail[split + 1..];
        let n = digits.bytes().take_while(u8::is_ascii_digit).count();
        if digits[n..].starts_with(char::is_alphanumeric) {
            return None;
        }
        let link = Reference::from_url(&format!(
            "https://github.com/{}/{kind}/{}",
            &tail[..split],
            &digits[..n]
        ))?;
        Some((start..start + link.token.len(), link))
            .filter(|(range, link)| text.get(range.clone()) == Some(&link.token))
    })
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Style {
    pub heading: usize,
    table_header: bool,
    bold: bool,
    italic: bool,
    code: bool,
    link: Option<usize>,
    task: bool,
    strike: bool,
    badge: Option<bool>,
}
impl Style {
    pub fn apply(&self, run: &mut gpui::TextRun) {
        if self.code {
            run.font = gpui::font("Geist Mono");
            run.background_color = Some(rgb(LINE).into());
        }
        if self.bold || self.heading > 0 || self.table_header {
            run.font.weight = FontWeight::BOLD;
        }
        if self.italic {
            run.font.style = gpui::FontStyle::Italic;
        }
        if self.link.is_some() || self.task {
            run.color = rgb(0x79b8ff).into();
        }
        if self.link.is_some() {
            run.underline = Some(gpui::UnderlineStyle {
                thickness: px(1.),
                color: Some(run.color),
                wavy: false,
            });
        }
        if self.strike {
            run.strikethrough = Some(gpui::StrikethroughStyle {
                thickness: px(1.),
                color: None,
            });
        }
        if let Some(pull) = self.badge {
            let color = if pull { 0xb493fa } else { GREEN };
            run.color = rgb(color).into();
            run.background_color = Some(tinted(color, 0x28).into());
            run.font.weight = FontWeight::SEMIBOLD;
        }
    }
}

pub(crate) fn spans(source: &str) -> Vec<(Range<usize>, Style)> {
    styled_spans(source, &mut Vec::new(), |_, _| {})
}

pub(crate) fn bare_links(text: &str) -> impl Iterator<Item = (Range<usize>, String)> + '_ {
    let mut at = 0;
    let boundary = |c: char| c.is_whitespace() || "<>\"'“”„«»".contains(c);
    text.split_inclusive(boundary).filter_map(move |part| {
        at += part.len();
        let raw = part.trim_start_matches(['(', '[', '{']);
        let start = at - raw.len();
        let mut raw = raw
            .trim_end_matches(boundary)
            .trim_end_matches(['.', ',', ';', ':', '!', '?', ']', '}']);
        let www = raw.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("www."));
        if !www
            && !raw.split_once("://").is_some_and(|(s, _)| {
                s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https")
            })
        {
            return None;
        }
        let extra = raw
            .matches(')')
            .count()
            .saturating_sub(raw.matches('(').count());
        for _ in 0..extra {
            let Some(shorter) = raw.strip_suffix(')') else {
                break;
            };
            raw = shorter;
        }
        let url = if www {
            chat::browser::http_url(&format!("https://{raw}"))
        } else {
            chat::browser::http_url(raw)
        }?;
        Some((start..start + raw.len(), url))
    })
}

// Layout and painting both project the entire document. Compute the delimiter
// edits and text styles from the same parser pass so their ranges agree.
fn styled_spans(
    source: &str,
    urls: &mut Vec<String>,
    mut visit: impl FnMut(&Event<'_>, Range<usize>),
) -> Vec<(Range<usize>, Style)> {
    let mut s = Style::default();
    let mut in_link = false;
    let mut spans = Vec::new();
    for (event, range) in Parser::new_ext(
        source,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES,
    )
    .into_offset_iter()
    {
        visit(&event, range.clone());
        match event {
            Event::Start(Tag::TableHead) => s.table_header = true,
            Event::End(TagEnd::TableHead) => s.table_header = false,
            Event::Start(Tag::Heading { level, .. }) => s.heading = level as usize,
            Event::End(TagEnd::Heading(_)) => s.heading = 0,
            Event::Start(Tag::Strong) => s.bold = true,
            Event::End(TagEnd::Strong) => s.bold = false,
            Event::Start(Tag::Emphasis) => s.italic = true,
            Event::End(TagEnd::Emphasis) => s.italic = false,
            Event::Start(Tag::Strikethrough) => s.strike = true,
            Event::End(TagEnd::Strikethrough) => s.strike = false,
            Event::Start(Tag::CodeBlock(_)) => s.code = true,
            Event::End(TagEnd::CodeBlock) => s.code = false,
            Event::Start(Tag::Link { dest_url, .. }) => {
                in_link = true;
                if let Some(url) = chat::browser::http_url(&dest_url) {
                    s.link = Some(urls.len());
                    urls.push(url);
                }
            }
            Event::End(TagEnd::Link) => {
                in_link = false;
                s.link = None;
            }
            Event::Code(_) => spans.push((range, Style { code: true, ..s })),
            Event::TaskListMarker(_) => spans.push((
                range,
                Style {
                    bold: true,
                    task: true,
                    ..s
                },
            )),
            Event::Text(_) => {
                let mut pos = range.start;
                if !s.code && !in_link {
                    let text = &source[range.clone()];
                    let mut inline: Vec<_> = references(text)
                        .map(|(r, link)| {
                            (
                                r,
                                Style {
                                    badge: Some(link.pull),
                                    ..s
                                },
                            )
                        })
                        .collect();
                    for (r, url) in bare_links(text) {
                        let link = Some(urls.len());
                        urls.push(url);
                        inline.push((r, Style { link, ..s }));
                    }
                    inline.sort_by_key(|(r, _)| r.start);
                    for (r, style) in inline {
                        let start = range.start + r.start;
                        if start < pos {
                            continue;
                        }
                        if start > pos {
                            spans.push((pos..start, s));
                        }
                        pos = range.start + r.end;
                        spans.push((start..pos, style));
                    }
                }
                if pos < range.end {
                    spans.push((pos..range.end, s));
                }
            }
            _ => {}
        }
    }
    spans
}

// Compact references stay editable in the document. Portable Markdown uses normal links.
pub(super) fn portable(source: &str) -> (String, Vec<Reference>) {
    if !source.contains('@') && !source.contains("github.com/") {
        return (source.into(), vec![]);
    }
    let mut result = String::new();
    let mut links = Vec::new();
    let mut pos = 0;
    for (range, s) in spans(source) {
        if s.badge.is_none() {
            continue;
        }
        let Some((_, link)) = references(&source[range.clone()]).next() else {
            continue;
        };
        result.push_str(&source[pos..range.start]);
        result.push_str(&format!("[{}]({})", link.token, link.url));
        pos = range.end;
        if !links.contains(&link) {
            links.push(link);
        }
    }
    result.push_str(&source[pos..]);
    for event in Parser::new(source) {
        if let Event::Start(Tag::Link { dest_url, .. }) = event
            && let Some(link) = Reference::from_url(&dest_url)
            && !links.contains(&link)
        {
            links.push(link);
        }
    }
    (result, links)
}

#[test]
fn formats_nested_markdown_and_exports_only_real_mentions() {
    let source = "# Überblick\n\n**bold** and *italic* @org/repo#42, @org/repo!8.\n\n`@org/repo#3`\n\n```\n@org/repo!5\n```";
    let runs = spans(source);
    assert!(
        runs.iter()
            .any(|(r, s)| s.heading > 0 && &source[r.clone()] == "Überblick")
    );
    assert!(
        runs.iter()
            .any(|(r, s)| s.bold && &source[r.clone()] == "bold")
    );
    assert!(
        runs.iter()
            .any(|(r, s)| s.italic && &source[r.clone()] == "italic")
    );
    let (md, items) = portable(source);
    assert_eq!(items.len(), 2, "{md}");
    assert!(md.contains("[@org/repo#42](https://github.com/org/repo/issues/42)"));
    assert!(md.contains("[@org/repo!8](https://github.com/org/repo/pull/8)"));
    assert_eq!(portable(&md), (md, items));
}

/// Keep editing, selection and clipboard offsets in the original UTF-8 Markdown.
/// Only the shaped text has its delimiters collapsed or replaced with glyphs.
#[derive(Default)]
pub(crate) struct Offsets {
    urls: Vec<String>,
    pub links: Vec<(Range<usize>, usize)>,
    edits: Vec<(Range<usize>, Range<usize>)>,
    pub images: Vec<images::Placement>,
}

impl Offsets {
    pub fn link_at(&self, display: usize) -> Option<&str> {
        let i = self.links.partition_point(|(r, _)| r.end <= display);
        let (range, target) = self.links.get(i)?;
        range
            .contains(&display)
            .then(|| self.urls[*target].as_str())
    }

    pub fn display(&self, source: usize) -> usize {
        let i = self.edits.partition_point(|(s, _)| s.start <= source);
        if i == 0 {
            return source;
        }
        let (s, d) = &self.edits[i - 1];
        if source < s.end {
            d.start
        } else {
            d.end + (source - s.end)
        }
    }
    pub fn source(&self, display: usize, end: bool) -> usize {
        let i = self
            .edits
            .partition_point(|(_, d)| d.start < display || (!end && d.start == display));
        if i == 0 {
            return display;
        }
        let (s, d) = &self.edits[i - 1];
        if display < d.end {
            s.start
        } else {
            s.end + (display - d.end)
        }
    }
}

pub(crate) struct Projection {
    pub text: String,
    pub offsets: Offsets,
    pub runs: Vec<(Range<usize>, Style)>,
}

pub(crate) fn project_prompt(source: &str) -> Projection {
    let mut offsets = Offsets::default();
    let mut runs = Vec::new();
    for (range, url) in bare_links(source) {
        let index = offsets.urls.len();
        offsets.urls.push(url);
        offsets.links.push((range.clone(), index));
        runs.push((
            range,
            Style {
                link: Some(index),
                ..Default::default()
            },
        ));
    }
    Projection {
        text: source.to_owned(),
        offsets,
        runs,
    }
}

#[test]
fn prompt_links_keep_source_offsets() {
    let text = "Grüße 🚀 https://example.org/a,\nwww.example.org. javascript:alert(1)";
    let view = project_prompt(text);
    assert_eq!(view.text, text);
    assert_eq!(view.runs.len(), 2);
    for (range, _) in view.runs {
        assert_eq!(view.offsets.display(range.start), range.start);
        assert!(view.offsets.link_at(range.start).is_some());
        assert!(view.offsets.link_at(range.end).is_none());
    }
}

pub(crate) fn project(source: &str, caret: Option<usize>) -> Projection {
    project_editor(source, caret, None, None)
}

pub(crate) fn project_editor(
    source: &str,
    caret: Option<usize>,
    assets: Option<&images::Images>,
    width: Option<gpui::Pixels>,
) -> Projection {
    let mut edits = Vec::new();
    let mut offsets = Offsets::default();
    if source.contains("![Image](note:") {
        let mut at = 0;
        for line in source.split('\n') {
            if line.starts_with("![Image](note:") {
                if let Some(assets) = assets {
                    if let Some(img) = assets.placement(line, at, width) {
                        offsets.images.push(img);
                        edits.push((at..at + line.len(), " "));
                    }
                } else {
                    edits.push((at..at + line.len(), "[Image]"));
                }
            }
            at += line.len() + 1;
        }
    }
    let mut replace = |range: Range<usize>, value: &'static str| {
        if range.is_empty() || caret.is_some_and(|p| range.start < p && p < range.end) {
            return;
        }
        edits.push((range, value));
    };
    let runs = styled_spans(source, &mut offsets.urls, |event, r| {
        let raw = &source[r.clone()];
        let start = r.start;
        match event {
            Event::Start(Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Fenced(_))) => {
                let first = raw.lines().next().unwrap_or("");
                let fence = first.chars().next().unwrap_or_default();
                if matches!(fence, '`' | '~') {
                    // Keep the language visible until Enter commits the fence.
                    if caret != Some(start + first.len()) {
                        replace(start..start + first.len(), "");
                    }
                    let trimmed = raw.trim_end();
                    if let Some((before, last)) = trimmed.rsplit_once('\n')
                        && last.len() >= first.chars().take_while(|c| *c == fence).count()
                        && last.chars().all(|c| c == fence)
                    {
                        replace(start + before.len() + 1..start + trimmed.len(), "");
                    }
                }
            }
            Event::Start(Tag::Heading { .. }) => {
                let n = raw.bytes().take_while(|c| *c == b'#').count();
                if n > 0 && raw.as_bytes().get(n) == Some(&b' ') {
                    replace(start..start + n + 1, "");
                }
            }
            Event::Start(Tag::Strong | Tag::Emphasis | Tag::Strikethrough) | Event::Code(_) => {
                let n = match event {
                    Event::Start(Tag::Emphasis) => 1,
                    Event::Start(Tag::Strikethrough) if !raw.starts_with("~~") => 1,
                    Event::Code(_) => raw.bytes().take_while(|c| *c == 96).count(),
                    _ => 2,
                };
                if n > 0
                    && raw.len() >= 2 * n
                    && raw.is_char_boundary(n)
                    && raw.is_char_boundary(raw.len() - n)
                    && raw[..n] == raw[raw.len() - n..]
                {
                    replace(start..start + n, "");
                    replace(r.end - n..r.end, "");
                }
            }
            Event::Start(Tag::Link { .. }) if raw.starts_with('<') && raw.ends_with('>') => {
                replace(start..start + 1, "");
                replace(r.end - 1..r.end, "");
            }
            Event::Start(Tag::Link { .. }) if raw.starts_with('[') => {
                if let Some(close) = raw.rfind("](") {
                    replace(start..start + 1, "");
                    replace(start + close..r.end, "");
                }
            }
            Event::Start(Tag::Item)
                if ["- ", "+ ", "* "]
                    .iter()
                    .any(|prefix| raw.starts_with(prefix)) =>
            {
                let task = raw[2..].starts_with("[ ] ")
                    || raw[2..].starts_with("[x] ")
                    || raw[2..].starts_with("[X] ");
                replace(start..start + 2, if task { "" } else { "•  " });
            }
            Event::TaskListMarker(done) => replace(r, if *done { "☑" } else { "☐" }),
            Event::Start(Tag::BlockQuote(_)) if raw.starts_with('>') => {
                let mut pos = start;
                for line in raw.split_inclusive('\n') {
                    if line.starts_with('>') {
                        replace(pos..pos + 1, "┃");
                    }
                    pos += line.len();
                }
            }
            Event::Rule => replace(start..start + raw.trim_end().len(), "────────────────────"),
            _ => {}
        }
    });
    edits.sort_by_key(|(r, _)| r.start);
    let mut text = String::with_capacity(source.len());
    let mut pos = 0;
    for (range, replacement) in edits {
        if range.start < pos {
            continue;
        }
        text.push_str(&source[pos..range.start]);
        let at = text.len();
        text.push_str(replacement);
        pos = range.end;
        offsets.edits.push((range, at..text.len()));
    }
    text.push_str(&source[pos..]);
    let runs = runs
        .into_iter()
        .filter_map(|(r, style)| {
            let visible = offsets.display(r.start)..offsets.display(r.end);
            if let Some(target) = style.link
                && !visible.is_empty()
            {
                offsets.links.push((visible.clone(), target));
            }
            (!visible.is_empty()).then_some((visible, style))
        })
        .collect();
    Projection {
        text,
        offsets,
        runs,
    }
}

pub(crate) fn format_selection(
    source: &str,
    selected: Range<usize>,
    action: &str,
) -> (Range<usize>, String, Range<usize>) {
    let start = selected.start;
    let end = selected.end;
    let value = &source[selected.clone()];
    if matches!(action, "# " | "## " | "> " | "- " | "- [ ] ") {
        let at = source[..start].rfind('\n').map_or(0, |i| i + 1);
        let lines = &source[at..end];
        let remove = lines.split('\n').all(|line| line.starts_with(action));
        let formatted = lines
            .split('\n')
            .map(|line| {
                if remove {
                    line[action.len()..].to_string()
                } else {
                    let plain = if action.starts_with('#') {
                        line.strip_prefix("## ")
                            .or_else(|| line.strip_prefix("# "))
                            .unwrap_or(line)
                    } else {
                        line
                    };
                    format!("{action}{plain}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let range = at..at + formatted.len();
        return (at..end, formatted, range);
    }
    if action == "link" {
        let url = start + value.len() + 3;
        return (selected, format!("[{value}](https://)"), url..url + 8);
    }
    let n = action.len();
    let before = &source[..start];
    let after = &source[end..];
    let surrounded = before.ends_with(action) && after.starts_with(action);
    let italic_in_bold = action == "*"
        && before.ends_with("**")
        && after.starts_with("**")
        && !before.ends_with("***");
    if surrounded && !italic_in_bold {
        (start - n..end + n, value.into(), start - n..end - n)
    } else if value.len() > 2 * n
        && value.starts_with(action)
        && value.ends_with(action)
        && !(action == "*" && value.starts_with("**"))
    {
        let inner = &value[n..value.len() - n];
        (selected, inner.to_owned(), start..start + inner.len())
    } else {
        (
            selected,
            format!("{action}{value}{action}"),
            start + n..end + n,
        )
    }
}

#[test]
fn editor_projects_markdown_with_reversible_utf8_positions() {
    let source = "# Übersicht\n\n**Fett** und *kursiv* und `code`\n\n- Liste\n- [x] Fertig\n\n[Link](https://example.com)";
    let view = project(source, None);
    assert_eq!(
        view.text,
        "Übersicht\n\nFett und kursiv und code\n\n•  Liste\n☑ Fertig\n\nLink"
    );
    for word in [
        "Übersicht",
        "Fett",
        "kursiv",
        "code",
        "Liste",
        "Fertig",
        "Link",
    ] {
        let raw = source.find(word).unwrap();
        let visual = view.text.find(word).unwrap();
        assert_eq!(view.offsets.display(raw), visual);
        assert_eq!(view.offsets.source(visual, false), raw);
        assert_eq!(
            view.offsets.source(visual + word.len(), true),
            raw + word.len()
        );
    }
}

#[test]
fn web_links_follow_visible_text_and_exclude_code_and_punctuation() {
    let source = "**Grüße** (https://example.org/a(b)). www.example.com, [**hier**](https://example.net/path) `https://code.org` [Nein](javascript:foo)";
    let view = project(source, None);
    for (label, url) in [
        ("https://example.org/a(b)", "https://example.org/a(b)"),
        ("www.example.com", "https://www.example.com/"),
        ("hier", "https://example.net/path"),
    ] {
        let at = view.text.find(label).unwrap();
        assert_eq!(view.offsets.link_at(at), Some(url));
        assert_eq!(view.offsets.link_at(at + label.len() - 1), Some(url));
        assert_eq!(view.offsets.link_at(at + label.len()), None);
    }
    assert_eq!(view.offsets.links.len(), 3);
}

#[test]
fn live_projection_tracks_quoted_lines_links_and_table_headers() {
    let source = "> **Änderung**\n> <https://example.com>\n\n| Status | Task |\n| --- | --- |\n| ~~alt~~ | 📝 |";
    let view = project(source, Some(source.len()));
    assert!(view.text.starts_with("┃ Änderung\n┃ https://example.com\n"));
    let styled = |word: &str| {
        view.runs
            .iter()
            .find(|(range, _)| &view.text[range.clone()] == word)
            .unwrap()
            .1
    };
    assert!(styled("Änderung").bold);
    assert!(styled("https://example.com").link.is_some());
    assert!(styled("Status").table_header);
    assert!(!styled("alt").table_header);
    assert!(styled("alt").strike);
    for word in ["Änderung", "https://example.com", "Status", "alt", "📝"] {
        let visible = view.text.find(word).unwrap();
        let original = source.find(word).unwrap();
        assert_eq!(view.offsets.source(visible, false), original);
        assert_eq!(view.offsets.display(original), visible);
    }
}

#[test]
fn live_code_fences_keep_typed_language_and_shorter_literal_fences_visible() {
    let opening = "````rust";
    assert_eq!(project(opening, Some(opening.len())).text, opening);
    let body = format!("{opening}\n**literal**\n```");
    assert_eq!(project(&body, Some(body.len())).text, "\n**literal**\n```");
}

#[test]
fn selected_text_keeps_its_range_across_formats() {
    let mut source = "Äpfel und Birnen".to_string();
    let mut selection = 0.."Äpfel".len();
    for action in ["**", "*", "*", "**"] {
        let (range, replacement, next) = format_selection(&source, selection, action);
        source.replace_range(range, &replacement);
        selection = next;
        assert_eq!(&source[selection.clone()], "Äpfel");
        assert_eq!(project(&source, None).text, "Äpfel und Birnen");
    }
    assert_eq!(source, "Äpfel und Birnen");
}

pub(super) fn urls(links: &[Reference]) -> String {
    links
        .iter()
        .map(|link| link.url.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

// Recognize our exported header and older standalone mentions without rewriting prose.
pub(super) fn take_badges(body: &mut String, links: &mut Vec<Reference>) {
    let mut rest = body.as_str();
    while !rest.is_empty() {
        let (line, next) = rest.split_once('\n').unwrap_or((rest, ""));
        let line = line.trim_end();
        let link = if let Some((token, url)) = line
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(')'))
            .and_then(|s| s.split_once("]("))
        {
            Reference::from_url(url).filter(|r| r.token == token)
        } else {
            references(line)
                .next()
                .filter(|(range, _)| *range == (0..line.len()))
                .map(|(_, r)| r)
        };
        let Some(link) = link else { break };
        if !links.contains(&link) {
            links.push(link);
        }
        rest = next;
    }
    if rest.len() != body.len() {
        let consumed = body.len() - rest.strip_prefix('\n').unwrap_or(rest).len();
        body.drain(..consumed);
    }
}
