use krilla::{
    Document,
    color::rgb,
    geom::Point,
    page::PageSettings,
    paint::Fill,
    text::{Font, TextDirection},
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Default)]
struct Block {
    text: String,
    heading: usize,
    code: bool,
}

fn blocks(markdown: &str) -> Vec<Block> {
    let mut out = vec![];
    let mut b = Block::default();
    let mut lists = vec![];
    let mut url = None;
    for e in Parser::new_ext(
        markdown,
        Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES,
    ) {
        match e {
            Event::Start(Tag::Heading { level, .. }) => b.heading = level as usize,
            Event::Start(Tag::List(start)) => lists.push(start),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                if let Some(Some(n)) = lists.last_mut() {
                    b.text.push_str(&format!("{n}. "));
                    *n += 1;
                } else {
                    b.text.push_str("• ")
                }
            }
            Event::Start(Tag::CodeBlock(_)) => b.code = true,
            Event::TaskListMarker(done) => b.text.push_str(if done { "[x] " } else { "[ ] " }),
            Event::Text(s) | Event::Code(s) => b.text.push_str(&s),
            Event::SoftBreak | Event::HardBreak => b.text.push('\n'),
            Event::End(TagEnd::TableCell) => b.text.push_str("    "),
            Event::Start(Tag::Link { dest_url, .. }) => url = Some(dest_url),
            Event::End(TagEnd::Link) => {
                if let Some(link) = url.take()
                    && !b.text.ends_with(link.as_ref())
                {
                    b.text.push_str(&format!(" ({link})"));
                }
            }
            Event::Rule => out.push(Block {
                text: "—  —  —".into(),
                ..Default::default()
            }),
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::CodeBlock
                | TagEnd::TableRow
                | TagEnd::TableHead,
            ) if !b.text.is_empty() => out.push(std::mem::take(&mut b)),
            _ => {}
        }
    }
    if !b.text.is_empty() {
        out.push(b)
    }
    out
}

fn wrap(text: &str, face: &ttf_parser::Face, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let width = |c| {
        face.glyph_index(c)
            .and_then(|g| face.glyph_hor_advance(g))
            .map_or(size, |w| w as f32 * size / face.units_per_em() as f32)
    };
    for line in text.lines() {
        let mut row = String::new();
        let mut x = 0.;
        for word in line.split_inclusive(char::is_whitespace) {
            if x > 0. && x + word.chars().map(width).sum::<f32>() > 472. {
                lines.push(std::mem::take(&mut row));
                x = 0.;
            }
            for c in word.chars() {
                if x + width(c) > 472. {
                    lines.push(std::mem::take(&mut row));
                    x = 0.;
                }
                row.push(c);
                x += width(c);
            }
        }
        lines.push(row);
    }
    lines
}

pub(super) fn render(title: &str, markdown: &str) -> Result<Vec<u8>, &'static str> {
    let mut fonts = Vec::new();
    for data in [
        include_bytes!("../Geist400.ttf").as_slice(),
        include_bytes!("../Geist700.ttf").as_slice(),
        include_bytes!("../GeistMono400.ttf").as_slice(),
    ] {
        fonts.push((
            Font::new(data.to_vec().into(), 0).ok_or("Cannot load PDF font.")?,
            ttf_parser::Face::parse(data, 0).map_err(|_| "Cannot measure PDF font.")?,
        ));
    }
    let mut pages = vec![vec![]];
    let mut y = 54.;
    for (i, b) in std::iter::once(Block {
        text: title.into(),
        heading: 1,
        code: false,
    })
    .chain(blocks(markdown))
    .enumerate()
    {
        let (font, size) = if i == 0 {
            (1, 26.)
        } else if b.code {
            (2, 10.)
        } else {
            match b.heading {
                0 => (0, 11.),
                1 => (1, 19.),
                2 => (1, 16.),
                _ => (1, 13.),
            }
        };
        let leading = size * 1.45;
        if b.heading > 0 && y + leading + 22. > 780. {
            pages.push(vec![]);
            y = 54.;
        }
        for line in wrap(&b.text.replace('\t', "    "), &fonts[font].1, size) {
            if y + leading > 780. {
                pages.push(vec![]);
                y = 54.;
            }
            pages.last_mut().unwrap().push((line, font, size, y + size));
            y += leading;
        }
        y += if i == 0 { 16. } else { 8. };
    }
    let mut pdf = Document::new();
    for (i, lines) in pages.into_iter().enumerate() {
        let mut page = pdf.start_page_with(PageSettings::from_wh(595., 842.).unwrap());
        let mut s = page.surface();
        for (line, font, size, y) in lines {
            s.set_fill(Some(Fill {
                paint: rgb::Color::new(32, 38, 53).into(),
                ..Default::default()
            }));
            s.draw_text(
                Point::from_xy(56., y),
                fonts[font].0.clone(),
                size,
                &line,
                false,
                TextDirection::Auto,
            );
        }
        s.set_fill(Some(Fill {
            paint: rgb::Color::new(98, 109, 130).into(),
            ..Default::default()
        }));
        s.draw_text(
            Point::from_xy(56., 809.),
            fonts[0].0.clone(),
            9.,
            &format!(
                "Gitboard   /   Notes                                      {}",
                i + 1
            ),
            false,
            TextDirection::Auto,
        );
        s.finish();
        page.finish();
    }
    pdf.finish().map_err(|_| "Could not generate the PDF.")
}

#[test]
fn renders_multipage_pdf() {
    let bytes = render(
        "Überblick",
        &"## Ergebnisse\n\n- [x] Änderungen prüfen\n- [ ] Release planen\n\n".repeat(18),
    )
    .unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    if let Some(path) = std::env::var_os("GITBOARD_TEST_PDF") {
        std::fs::write(path, bytes).unwrap();
    }
}
