//! Extract text in memory. Never unpack an Office archive to disk, follow
//! external relationships, execute macros or evaluate spreadsheet formulas.
use super::{Cursor, Read, Result, TEXT_LIMIT};
use roxmltree::{Document, Node, ParsingOptions};
use zip::ZipArchive;

const INVALID: &str = "Could not read this document. Try exporting it as plain text.";
const LARGE: &str = "Document too large. Attach a smaller range of pages, slides or rows.";
const EMPTY: &str = "No extractable text found. For a scan, attach page images instead.";

pub(super) fn extract(name: &str, bytes: &[u8]) -> Option<Result<String>> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    if !matches!(ext.as_str(), "pdf" | "docx" | "xlsx" | "pptx") {
        return None;
    }
    // A parser failure must resolve the pending attachment, even for malformed input.
    Some(
        std::panic::catch_unwind(|| {
            let mut output = String::new();
            if ext == "pdf" {
                let pdf = lopdf::Document::load_mem(bytes).map_err(|_| INVALID)?;
                if pdf.is_encrypted() {
                    return Err("Please attach an unlocked copy of this PDF.");
                }
                let pages = pdf.get_pages();
                if pages.len() > 256 {
                    return Err(LARGE);
                }
                for page in pages.keys() {
                    let text = pdf.extract_text(&[*page]).map_err(|_| INVALID)?;
                    section(&mut output, &format!("Page {page}"), &text)?;
                }
            } else {
                office(&ext, bytes, &mut output)?;
            }
            if output.trim().is_empty() {
                Err(EMPTY)
            } else {
                Ok(output)
            }
        })
        .unwrap_or(Err(INVALID)),
    )
}

fn section(out: &mut String, name: &str, text: &str) -> Result<()> {
    if !text.trim().is_empty() {
        if !name.is_empty() {
            out.push_str(&format!("\n[{name}]\n"));
        }
        out.push_str(text.trim());
        out.push('\n');
    }
    if out.len() > TEXT_LIMIT {
        Err(LARGE)
    } else {
        Ok(())
    }
}

fn xml(s: &str) -> Result<Document<'_>> {
    Document::parse_with_options(
        s,
        ParsingOptions {
            nodes_limit: 250_000,
            allow_dtd: false,
            ..Default::default()
        },
    )
    .map_err(|_| INVALID)
}

fn read(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    path: &str,
    remaining: &mut u64,
) -> Result<String> {
    let file = archive.by_name(path).map_err(|_| INVALID)?;
    if file.size() > *remaining {
        return Err(LARGE);
    }
    let mut content = String::new();
    file.take(*remaining + 1)
        .read_to_string(&mut content)
        .map_err(|_| INVALID)?;
    *remaining = remaining.checked_sub(content.len() as u64).ok_or(LARGE)?;
    Ok(content)
}

fn runs(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(|n| n.has_tag_name("t"))
        .filter_map(|n| n.text())
        .collect()
}

/// Preserve sheet names and presentation order. Archives sometimes retain
/// obsolete parts after a slide is deleted. Read only referenced parts.
fn listed_parts(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    ext: &str,
    remaining: &mut u64,
) -> Result<Vec<(String, String)>> {
    let (base, index, entry, folder) = if ext == "xlsx" {
        ("xl", "workbook.xml", "sheet", "worksheets/")
    } else {
        ("ppt", "presentation.xml", "sldId", "slides/")
    };
    let manifest = read(archive, &format!("{base}/{index}"), remaining)?;
    let targets = read(archive, &format!("{base}/_rels/{index}.rels"), remaining)?;
    let targets = xml(&targets)?;
    let paths: std::collections::HashMap<_, _> = targets
        .descendants()
        .filter(|n| n.has_tag_name("Relationship") && n.attribute("TargetMode") != Some("External"))
        .filter_map(|n| Some((n.attribute("Id")?, n.attribute("Target")?)))
        .collect();
    let mut parts = vec![];
    for (i, node) in xml(&manifest)?
        .descendants()
        .filter(|n| n.has_tag_name(entry))
        .enumerate()
    {
        if matches!(node.attribute("state"), Some("hidden" | "veryHidden")) {
            continue;
        }
        let id = node
            .attributes()
            .find(|a| a.name() == "id" && a.namespace().is_some())
            .ok_or(INVALID)?
            .value();
        let target = *paths.get(id).ok_or(INVALID)?;
        let path = target.strip_prefix(&format!("/{base}/")).unwrap_or(target);
        if !path.starts_with(folder) || path.contains("..") || !path.ends_with(".xml") {
            continue;
        }
        let heading = match node.attribute("name") {
            Some(name) => format!("Sheet {name}"),
            None => format!("Slide {}", i + 1),
        };
        parts.push((heading, format!("{base}/{path}")));
        if parts.len() > 1024 {
            return Err(LARGE);
        }
    }
    Ok(parts)
}

fn office(ext: &str, bytes: &[u8], out: &mut String) -> Result<()> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    if archive.len() > 4096 {
        return Err(LARGE);
    }
    let mut remaining = 16 * 1024 * 1024;
    let mut strings = vec![];
    if ext == "xlsx" && archive.file_names().any(|p| p == "xl/sharedStrings.xml") {
        let content = read(&mut archive, "xl/sharedStrings.xml", &mut remaining)?;
        strings = xml(&content)?
            .descendants()
            .filter(|n| n.has_tag_name("si"))
            .map(runs)
            .collect();
    }
    let parts = if ext == "docx" {
        vec![(String::new(), "word/document.xml".to_owned())]
    } else {
        listed_parts(&mut archive, ext, &mut remaining)?
    };
    for (heading, path) in parts {
        let content = read(&mut archive, &path, &mut remaining)?;
        let doc = xml(&content)?;
        let mut text = String::new();
        if ext == "xlsx" {
            for cell in doc.descendants().filter(|n| n.has_tag_name("c")) {
                if matches!(
                    cell.parent().and_then(|r| r.attribute("hidden")),
                    Some("1" | "true")
                ) {
                    continue;
                }
                let raw = cell
                    .children()
                    .find(|n| n.has_tag_name("v"))
                    .and_then(|n| n.text());
                let inline;
                let value = match cell.attribute("t") {
                    Some("s") => raw
                        .and_then(|s| s.parse::<usize>().ok())
                        .and_then(|i| strings.get(i))
                        .map(String::as_str)
                        .ok_or(INVALID)?,
                    Some("inlineStr") => {
                        inline = runs(cell);
                        &inline
                    }
                    _ => raw.unwrap_or_default(),
                };
                if !value.is_empty() {
                    text.push_str(cell.attribute("r").unwrap_or("Cell"));
                    text.push_str(" = ");
                    text.push_str(value);
                    text.push('\n');
                    if text.len() > TEXT_LIMIT {
                        return Err(LARGE);
                    }
                }
            }
        } else {
            if ext == "pptx" && matches!(doc.root_element().attribute("show"), Some("0" | "false"))
            {
                continue;
            }
            for node in doc.descendants().filter(Node::is_element) {
                match node.tag_name().name() {
                    "p" | "br" | "cr" => text.push('\n'),
                    "tab" => text.push('\t'),
                    "t" => text.push_str(node.text().unwrap_or_default()),
                    _ => {}
                }
            }
        }
        section(out, &heading, &text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn package(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn pdf_keeps_page_numbers_and_text() {
        use lopdf::{Stream, dictionary};
        let mut pdf = lopdf::Document::with_version("1.5");
        let pages = pdf.new_object_id();
        let font =
            pdf.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Courier"});
        let content = pdf.add_object(Stream::new(
            dictionary! {},
            b"BT /T 12 Tf (Page content) Tj ET".to_vec(),
        ));
        let page = pdf.add_object(dictionary! {
            "Type"=>"Page", "Parent"=>pages, "Contents"=>content,
            "Resources"=>dictionary! { "Font"=>dictionary! { "T"=>font } }
        });
        pdf.objects.insert(
            pages,
            dictionary! {"Type"=>"Pages", "Kids"=>vec![page.into()], "Count"=>1}.into(),
        );
        let catalog = pdf.add_object(dictionary! {"Type"=>"Catalog", "Pages"=>pages});
        pdf.trailer.set("Root", catalog);
        let mut bytes = vec![];
        pdf.save_to(&mut bytes).unwrap();
        let result = extract("sample.pdf", &bytes).unwrap().unwrap();
        assert!(result.contains("[Page 1]") && result.contains("Page content"));
    }

    #[test]
    fn office_documents_keep_runs_cells_and_slide_order() {
        let word = package(&[(
            "word/document.xml",
            r#"<w:p xmlns:w="urn:word"><w:t>A &amp; </w:t><w:t>B</w:t></w:p>"#,
        )]);
        assert_eq!(extract("A.DOCX", &word).unwrap().unwrap(), "A & B\n");
        let book = package(&[
            (
                "xl/workbook.xml",
                r#"<sheets xmlns:r="urn:rel"><sheet name="Costs" r:id="k"/><sheet state="hidden" r:id="h"/></sheets>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="k" Target="/xl/worksheets/sheet1.xml"/></Relationships>"#,
            ),
            ("xl/sharedStrings.xml", "<sst><si><t>Hello</t></si></sst>"),
            (
                "xl/worksheets/sheet1.xml",
                r#"<row><c r="A1" t="s"><v>0</v></c><c r="B1"><v>42</v></c></row>"#,
            ),
        ]);
        assert!(
            extract("B.xlsx", &book)
                .unwrap()
                .unwrap()
                .contains("[Sheet Costs]\nA1 = Hello\nB1 = 42")
        );
        let slides = package(&[
            (
                "ppt/presentation.xml",
                r#"<sldIdLst xmlns:r="urn:rel"><sldId id="100" r:id="one"/><sldId id="101" r:id="two"/></sldIdLst>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships><Relationship Id="one" Target="slides/slide2.xml"/><Relationship Id="two" Target="slides/slide10.xml"/></Relationships>"#,
            ),
            ("ppt/slides/slide10.xml", "<t>last</t>"),
            ("ppt/slides/slide2.xml", "<t>first</t>"),
        ]);
        let text = extract("C.pptx", &slides).unwrap().unwrap();
        assert!(text.find("first").unwrap() < text.find("last").unwrap());
    }

    #[test]
    fn rejects_malformed_empty_and_oversized_documents() {
        assert!(extract("broken.pdf", b"%PDF-invalid").unwrap().is_err());
        assert!(extract("broken.docx", b"PK").unwrap().is_err());
        let blank = package(&[("word/document.xml", "<p/>")]);
        assert_eq!(extract("blank.docx", &blank).unwrap(), Err(EMPTY));
        let large = package(&[(
            "word/document.xml",
            &format!("<t>{}</t>", "a".repeat(TEXT_LIMIT + 1)),
        )]);
        assert_eq!(extract("large.docx", &large).unwrap(), Err(LARGE));
    }
}
