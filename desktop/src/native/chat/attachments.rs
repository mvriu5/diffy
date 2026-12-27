use super::*;
use std::io::{Cursor, Read};
mod documents;
mod drop_preview;
mod library;
pub(super) use drop_preview::FileDrag;
pub(super) use library::Library;

/// Shared by the composer and prompt builder. Leave room for conversation history.
pub(super) fn budget(sources: usize) -> usize {
    (84_000 / sources.max(1)).min(64_000)
}

pub(super) fn excerpt(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let head = limit.div_ceil(2);
    let end = text.char_indices().nth(head).map_or(text.len(), |(i, _)| i);
    let start = text
        .char_indices()
        .rev()
        .nth((limit - head).saturating_sub(1))
        .map_or(text.len(), |(i, _)| i);
    let tail = if head == limit { "" } else { &text[start..] };
    format!(
        "{}\n[{} characters omitted from middle]\n{tail}",
        &text[..end],
        count - limit
    )
}

#[derive(Clone)]
pub(super) enum Data {
    Text(Arc<String>),
    Picture(Arc<gpui::Image>),
}
#[derive(Clone)]
pub(super) struct Attachment {
    pub name: String,
    pub data: Data,
}
impl Turn {
    pub(super) fn request(text: String, files: &[Attachment], links: &[String]) -> Self {
        let attachment_names = files
            .iter()
            .map(|file| file.name.clone())
            .chain(
                links
                    .iter()
                    .filter(|link| link.starts_with("file:"))
                    .map(|link| context::display(link)),
            )
            .collect();
        Self {
            stored: Default::default(),
            reply_to: None,
            run: None,
            interrupted: false,
            sent_at: None,
            components: Default::default(),
            user: true,
            text,
            preview: None,
            attachment_names,
            steps: vec![],
            details: Default::default(),
        }
    }
}

#[test]
fn request_keeps_only_attachment_names_and_reads_older_messages() {
    let files = [Attachment {
        name: "notes.txt".into(),
        data: Data::Text(Arc::new("private content".into())),
    }];
    let links = [
        "file:/docs/report.md".into(),
        "https://github.com/o/r".into(),
    ];
    let turn = Turn::request("Read".into(), &files, &links);
    let saved = serde_json::to_value(turn).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({"user":true, "text":"Read", "attachment_names":["notes.txt","report.md"]})
    );
    let old: Turn = serde_json::from_str(r#"{"user":true,"text":"Hi"}"#).unwrap();
    assert!(old.attachment_names.is_empty());
}

pub(super) enum Source {
    File(PathBuf),
    Clipboard(Vec<u8>),
    #[cfg(windows)]
    Preview(Vec<u8>),
}
const MAX: usize = 16 * 1024 * 1024;
const TEXT_LIMIT: usize = 512_000;
const INVALID: &str =
    "Choose UTF-8 text, PDF, DOCX, PPTX, XLSX or a PNG, JPEG, GIF, BMP or WebP image.";
impl Source {
    fn read(self) -> Result<Attachment> {
        let (name, bytes) = match self {
            Self::Clipboard(bytes) => ("Clipboard.png".to_string(), bytes),
            #[cfg(windows)]
            Self::Preview(bytes) => ("Preview.png".to_string(), bytes),
            Self::File(path) => {
                if !path
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() <= MAX as u64)
                {
                    return Err("Choose a regular file up to 16 MiB.");
                }
                let mut bytes = Vec::new();
                std::fs::File::open(&path)
                    .and_then(|f| f.take(MAX as u64 + 1).read_to_end(&mut bytes))
                    .map_err(|_| "Could not read the file.")?;
                (
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    bytes,
                )
            }
        };
        if bytes.len() > MAX {
            return Err("Attachment exceeds 16 MiB.");
        }
        let data = if let Ok(format) = image::guess_format(&bytes) {
            use image::ImageFormat::*;
            if !matches!(format, Png | Jpeg | WebP | Gif | Bmp) {
                return Err(INVALID);
            }
            let (w, h) = image::ImageReader::with_format(Cursor::new(&bytes), format)
                .into_dimensions()
                .map_err(|_| INVALID)?;
            if w == 0 || h == 0 || w > 8192 || h > 8192 || u64::from(w) * u64::from(h) > 16_000_000
            {
                return Err("Image resolution too large (maximum 16 megapixels).");
            }
            let image = image::load_from_memory_with_format(&bytes, format).map_err(|_| INVALID)?;
            let image = if w > 2048 || h > 2048 {
                image.thumbnail(2048, 2048)
            } else {
                image
            };
            let mut out = Cursor::new(Vec::new());
            image.write_to(&mut out, Png).map_err(|_| INVALID)?;
            if out.get_ref().len() > 5 * 1024 * 1024 {
                return Err("Image exceeds 5 MiB after conversion. Choose a smaller image.");
            }
            Data::Picture(Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                out.into_inner(),
            )))
        } else if let Some(text) = documents::extract(&name, &bytes) {
            Data::Text(Arc::new(text?))
        } else {
            if bytes.contains(&0) {
                return Err(INVALID);
            }
            if bytes.len() > TEXT_LIMIT {
                return Err("Choose a text file up to 500 KiB.");
            }
            Data::Text(Arc::new(String::from_utf8(bytes).map_err(|_| INVALID)?))
        };
        Ok(Attachment { name, data })
    }
}
impl Board {
    pub(super) fn paste_files(
        &mut self,
        _: &textfield::Paste,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = cx.read_from_clipboard() else {
            cx.propagate();
            return;
        };
        if !self.conversation().busy
            && let Some(s) = item.text()
            && s.trim().starts_with("https://github.com/")
            && !s.trim().contains(char::is_whitespace)
            && let Some(link) = context::url(s.trim())
        {
            cx.stop_propagation();
            self.attach(link, cx);
            return;
        }
        let mut files = vec![];
        let mut pictures = vec![];
        for entry in item.into_entries() {
            match entry {
                gpui::ClipboardEntry::ExternalPaths(paths) => {
                    files.extend(paths.0.into_iter().map(Source::File))
                }
                gpui::ClipboardEntry::Image(img) => pictures.push(Source::Clipboard(img.bytes)),
                _ => {}
            }
        }
        if files.is_empty() {
            files = pictures;
        }
        if files.is_empty() {
            cx.propagate();
            return;
        }
        cx.stop_propagation();
        self.attach_files(files, cx)
    }
    pub(super) fn attach_files(&mut self, files: Vec<Source>, cx: &mut Context<Self>) {
        let owner = self.chat.file.clone();
        let t = self.chat_mut();
        let stage = t.busy;
        let id = t.id;
        if files.is_empty() {
            return;
        }
        let available = if stage {
            8usize.saturating_sub(t.deferred_files.len() + t.pending_files)
        } else {
            t.free_attachment_slots()
        };
        if files.len() > available {
            t.notice = "Attach up to eight sources per message.".into();
            cx.notify();
            return;
        }
        t.pending_files += files.len();
        t.notice.clear();
        t.menu = "";
        self.autofocus = Some(Field::Prompt);
        let work = cx.background_spawn(async move {
            files
                .into_iter()
                .map(|file| std::panic::catch_unwind(|| file.read()).unwrap_or(Err(INVALID)))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let results = work.await;
            let _ = this.update(cx, |b, cx| {
                if b.chat.file != owner {
                    return;
                }
                let t = if id == 0 {
                    &mut b.chat.draft
                } else if let Some(t) = b.chat.get_mut(id) {
                    t
                } else {
                    return;
                };
                if t.pending_files < results.len() {
                    return;
                }
                t.pending_files -= results.len();
                for result in results {
                    match result {
                        Ok(file) if stage || t.busy => {
                            t.library.open = true;
                            t.deferred_files.push(file);
                        }
                        Ok(file) => {
                            t.studio.attached = Some(std::time::Instant::now());
                            t.files.push(file)
                        }
                        Err(e) => t.notice = e.into(),
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}
#[test]
fn attachment_budget_keeps_recent_evidence_as_well_as_the_start() {
    assert_eq!(budget(1), 64_000);
    assert_eq!(budget(8), 10_500);
    assert_eq!(excerpt("🙂Öabc", 5), "🙂Öabc");
    assert_eq!(
        excerpt("🙂Öabc", 3),
        "🙂Ö\n[2 characters omitted from middle]\nc"
    );
}
#[test]
fn files_and_screenshots_are_prepared_for_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    std::fs::write(&path, "content").unwrap();
    assert!(matches!(Source::File(path).read().unwrap().data,Data::Text(s) if *s=="content"));
    assert!(Source::Clipboard(vec![0, 255, 1]).read().is_err());
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(24, 16)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    assert!(
        matches!(Source::Clipboard(bytes.into_inner()).read().unwrap().data, Data::Picture(pic) if pic.bytes.starts_with(b"\x89PNG"))
    );
}
