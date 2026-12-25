//! Keep the prompt editable byte for byte, including the fences added on paste.
use super::*;
use crate::review::syntax::{self, Token};
use pulldown_cmark::CodeBlockKind;

enum Part<'a> {
    Link(String),
    Inline,
    Block(CodeBlockKind<'a>),
}

// The editor, preview cards and sent prompts must agree on which URLs are prose.
fn parts(source: &str) -> Vec<(Range<usize>, Part<'_>)> {
    let mut out = Vec::new();
    let mut at = 0;
    let links = |start, end| {
        bare_links(&source[start..end])
            .map(move |(r, url)| (start + r.start..start + r.end, Part::Link(url)))
    };
    if source.contains('`')
        || source.contains("~~~")
        || source.contains("    ")
        || source.contains('\t')
    {
        for (event, range) in Parser::new(source).into_offset_iter() {
            let part = match event {
                Event::Start(Tag::CodeBlock(kind)) => Part::Block(kind),
                Event::Code(_) => Part::Inline,
                _ => continue,
            };
            out.extend(links(at, range.start));
            at = range.end;
            out.push((range, part));
        }
    }
    out.extend(links(at, source.len()));
    out
}

pub(crate) fn prompt_links(source: &str) -> impl Iterator<Item = (Range<usize>, String)> + '_ {
    parts(source)
        .into_iter()
        .filter_map(|(r, part)| match part {
            Part::Link(url) => Some((r, url)),
            _ => None,
        })
}

pub(crate) fn project_prompt(source: &str) -> Projection {
    let mut offsets = Offsets::default();
    let mut runs = Vec::new();
    for (range, part) in parts(source) {
        let text = &source[range.clone()];
        let lang = match part {
            Part::Link(url) => {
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
                continue;
            }
            Part::Block(CodeBlockKind::Fenced(ref info)) => syntax::fence(info),
            _ => syntax::fence(""),
        };
        let mut push = |start, end, syntax| {
            if start < end {
                runs.push((
                    start..end,
                    Style {
                        code: true,
                        syntax,
                        ..Default::default()
                    },
                ));
            }
        };
        let mut state = syntax::State::default();
        let mut start = range.start;
        let fenced = matches!(part, Part::Block(CodeBlockKind::Fenced(_)));
        let mut lines = text.split_inclusive('\n').peekable();
        while let Some(line) = lines.next() {
            let end = start + line.len();
            let line = line.trim_end_matches(['\r', '\n']);
            let marker = line.trim();
            if fenced
                && (start == range.start
                    || lines.peek().is_none()
                        && marker.len() >= 3
                        && marker.trim_matches(['`', '~']).is_empty())
            {
                push(start, start + line.len(), Some(Token::Comment));
            } else {
                // Unlike the diff view we cannot expand tabs or hide inline delimiters.
                let (from, code) = if matches!(part, Part::Inline) {
                    let inner = line.trim_start_matches('`');
                    (
                        start + line.len() - inner.len(),
                        inner.trim_end_matches('`'),
                    )
                } else {
                    (start, line)
                };
                let mut at = start;
                for &(a, b, token) in syntax::scan(lang, code, &mut state).iter() {
                    push(at, from + a as usize, None);
                    at = from + b as usize;
                    push(from + a as usize, at, Some(token));
                }
                push(at, start + line.len(), None);
            }
            start = end;
        }
    }
    Projection {
        text: source.to_owned(),
        offsets,
        runs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_code_keeps_offsets_and_multiline_state() {
        let paste = chat::flow::code("fn main() {\n\t/* Ä\n🚀 */ let n = 42;\n}").unwrap();
        let source = format!("Prüfe:{paste}https://example.org");
        let view = project_prompt(&source);
        assert_eq!(view.text, source);
        let mut end = 0;
        for (r, _) in &view.runs {
            assert!(end <= r.start && r.start < r.end && source.get(r.clone()).is_some());
            assert_eq!(view.offsets.display(r.start), r.start);
            assert_eq!(view.offsets.source(r.end, true), r.end);
            end = r.end;
        }
        for (word, expected) in [
            ("fn", Token::Keyword),
            ("🚀 */", Token::Comment),
            ("42", Token::Constant),
        ] {
            assert!(
                view.runs
                    .iter()
                    .any(|(r, style)| &source[r.clone()] == word && style.syntax == Some(expected))
            );
        }
        assert_eq!(
            view.offsets.link_at(source.find("https").unwrap()),
            Some("https://example.org/")
        );
    }

    #[test]
    fn code_urls_do_not_trigger_links_or_preview_cards() {
        let source = "https://example.org/a `https://inline.org`\n~~~js\nconst u = 'https://code.org';\n~~~\nwww.example.org\n```python\ndef f():";
        let links: Vec<_> = prompt_links(source).map(|(r, _)| &source[r]).collect();
        assert_eq!(links, ["https://example.org/a", "www.example.org"]);
        let view = project_prompt(source);
        assert_eq!(view.offsets.links.len(), 2);
        for word in ["const", "def"] {
            assert!(view.runs.iter().any(
                |(r, style)| &source[r.clone()] == word && style.syntax == Some(Token::Keyword)
            ));
        }
    }
}
