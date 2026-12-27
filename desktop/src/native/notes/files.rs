use super::*;
use std::io::Write;
use std::path::Path;

fn read_note(path: &Path) -> Result<(String, String)> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"))
    {
        return Err("Choose a .md or .markdown file.");
    }
    let raw = std::fs::read_to_string(path).map_err(|_| "Could not read the file as UTF-8.")?;
    let raw = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let (first, rest) = raw.split_once('\n').unwrap_or((&raw, ""));
    let (title, body) =
        if let Some(title) = first.strip_prefix("# ").filter(|s| !s.trim().is_empty()) {
            (
                title.trim().to_owned(),
                rest.strip_prefix('\n').unwrap_or(rest),
            )
        } else {
            (
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                raw.as_str(),
            )
        };
    Ok((title, body.into()))
}

fn write_note(path: &Path, title: &str, body: &str, pdf: bool) -> Result<()> {
    let ext = if pdf { "pdf" } else { "md" };
    let path = if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
    {
        path.to_owned()
    } else {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{ext}"));
        name.into()
    };
    let (markdown, _) = live::portable(body);
    let bytes = if pdf {
        super::pdf::render(title, &markdown)?
    } else {
        format!("# {title}\n\n{markdown}").into_bytes()
    };
    let failure = "Could not save the export. Choose a new filename.";
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(failure)?).map_err(|_| failure)?;
    tmp.write_all(&bytes).map_err(|_| failure)?;
    tmp.persist_noclobber(path).map_err(|_| failure)?;
    Ok(())
}

impl Board {
    pub(super) fn import_note(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import Markdown".into()),
        });
        let owner = self.api.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx.background_spawn(async move { read_note(&path) }).await;
            let _ = this.update(cx, |b, cx| {
                if !matches!((&b.api,&owner),(Some(a),Some(o)) if Arc::ptr_eq(a,o)) {
                    return;
                }
                let result = result.and_then(|(title, body)| {
                    let id = b
                        .notes
                        .insert(title.clone(), body)
                        .ok_or("Could not save the imported note.")?;
                    b.tabs.open_note(id, title);
                    Ok(())
                });
                b.notes.notice = result.err().map(|s| (None, Err(s)));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn export_note(&mut self, id: i64, pdf: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.notes.get(id) else {
            return;
        };
        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
            return;
        };
        let title = doc.name();
        let body = doc.export_body();
        let name: String = title
            .chars()
            .take(80)
            .map(|c| {
                if c.is_alphanumeric() || " -_".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let picker = cx.prompt_for_new_path(
            &dir,
            Some(&format!("{name}.{}", if pdf { "pdf" } else { "md" })),
        );
        let owner = self.api.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picker.await else {
                return;
            };
            let result = cx
                .background_spawn(async move { write_note(&path, &title, &body.expand(), pdf) })
                .await;
            let _ = this.update(cx, |b, cx| {
                if !matches!((&b.api,&owner),(Some(a),Some(o)) if Arc::ptr_eq(a,o)) {
                    return;
                }
                b.notes.notice = Some((
                    Some(id),
                    result.map(|_| {
                        if pdf {
                            "PDF exported."
                        } else {
                            "Markdown exported."
                        }
                    }),
                ));
                cx.notify();
            });
        })
        .detach();
    }
}

#[test]
fn export_import_preserves_markdown_and_protects_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Sample.md");
    let body = "## Kapitel\n\n**Überblick**\n";
    write_note(&path, "Test", body, false).unwrap();
    assert!(write_note(&path, "Changed", "", false).is_err());
    assert_eq!(
        read_note(&path).unwrap(),
        ("Test".to_owned(), body.to_owned())
    );
    std::fs::write(&path, "\u{feff}Text\r\nZwei").unwrap();
    assert_eq!(
        read_note(&path).unwrap(),
        ("Sample".into(), "Text\nZwei".into())
    );
}
