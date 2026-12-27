use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

const CAP: usize = 5 * 1024 * 1024;
const FULL: &str =
    "Saved files are limited to eight copies and 5 MiB per chat. Remove a copy first.";

/// A library belongs to one chat. Only explicitly saved copies go to SQLite.
/// No original paths are retained or reopened when a file is reused.
#[derive(Default, Serialize, Deserialize)]
pub(in crate::chat) struct Library {
    saved: Vec<Copy>,
    #[serde(skip)]
    recent: Vec<Attachment>,
    #[serde(skip)]
    turn: Option<usize>,
    #[serde(skip)]
    pub(in crate::chat) open: bool,
}

#[derive(Serialize, Deserialize)]
struct Copy {
    name: String,
    body: Body,
    turns: Vec<usize>,
    #[serde(skip)]
    decoded: std::sync::OnceLock<Option<Attachment>>,
}

#[derive(Serialize, Deserialize)]
enum Body {
    Text(String),
    Png(String),
}

impl Copy {
    fn file(&self) -> Option<&Attachment> {
        self.decoded
            .get_or_init(|| {
                let data = match &self.body {
                    Body::Text(s) if s.len() <= TEXT_LIMIT => Data::Text(Arc::new(s.clone())),
                    Body::Png(s) if s.len() <= CAP.div_ceil(3) * 4 => {
                        let bytes = STANDARD.decode(s).ok()?;
                        if bytes.len() > CAP || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                            return None;
                        }
                        Data::Picture(Arc::new(gpui::Image::from_bytes(
                            gpui::ImageFormat::Png,
                            bytes,
                        )))
                    }
                    _ => return None,
                };
                Some(Attachment {
                    name: self.name.clone(),
                    data,
                })
            })
            .as_ref()
    }
    fn matches(&self, file: &Attachment) -> bool {
        self.name == file.name && self.file().is_some_and(|stored| stored.same(file))
    }
}

impl Attachment {
    fn size(&self) -> usize {
        match &self.data {
            Data::Text(s) => s.len(),
            Data::Picture(pic) => pic.bytes.len(),
        }
    }
    fn same(&self, other: &Self) -> bool {
        self.name == other.name
            && match (&self.data, &other.data) {
                (Data::Text(a), Data::Text(b)) => Arc::ptr_eq(a, b) || a == b,
                (Data::Picture(a), Data::Picture(b)) => Arc::ptr_eq(a, b) || a.bytes == b.bytes,
                _ => false,
            }
    }
}

impl Library {
    pub(in crate::chat) fn is_empty(&self) -> bool {
        self.saved.is_empty()
    }
    pub(in crate::chat) fn contains(&self, file: &Attachment) -> bool {
        self.saved.iter().any(|copy| copy.matches(file))
    }
    fn save(&mut self, file: Attachment) -> Result<()> {
        if self.contains(&file) {
            return Ok(());
        }
        let used: usize = self
            .saved
            .iter()
            .filter_map(Copy::file)
            .map(Attachment::size)
            .sum();
        if self.saved.len() >= 8 || file.size() + used > CAP {
            return Err(FULL);
        }
        let body = match &file.data {
            Data::Text(s) => Body::Text(s.to_string()),
            Data::Picture(img) => Body::Png(STANDARD.encode(&img.bytes)),
        };
        let turn = self
            .turn
            .filter(|_| self.recent.iter().any(|f| f.same(&file)));
        self.saved.push(Copy {
            name: file.name.clone(),
            body,
            turns: turn.into_iter().collect(),
            decoded: std::sync::OnceLock::from(Some(file)),
        });
        Ok(())
    }
}

impl Thread {
    pub(in crate::chat) fn remember_last_attachments(&mut self) {
        let files = std::mem::take(&mut self.files);
        if files.is_empty() {
            return;
        }
        let turn = self
            .turns
            .iter()
            .rposition(|turn| turn.user && turn.sent_at.is_none());
        if let Some(i) = turn {
            for copy in &mut self.library.saved {
                if files.iter().any(|file| copy.matches(file)) && !copy.turns.contains(&i) {
                    copy.turns.push(i);
                }
            }
        }
        self.library.turn = turn;
        self.library.recent = files;
    }
    pub(in crate::chat) fn reusable_for_turn(&self, i: usize) -> Vec<Attachment> {
        if self.library.turn == Some(i) {
            return self.library.recent.clone();
        }
        self.library
            .saved
            .iter()
            .filter(|copy| copy.turns.contains(&i))
            .filter_map(Copy::file)
            .cloned()
            .collect()
    }

    fn reuse(&mut self, file: Attachment) -> bool {
        if self.busy || self.free_attachment_slots() == 0 {
            self.notice = "Wait for the current run or free an attachment slot.".into();
            return false;
        }
        if !self.files.iter().any(|item| item.same(&file)) {
            self.files.push(file);
            self.studio.attached = Some(std::time::Instant::now());
        }
        self.notice.clear();
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Attached,
    Staged,
    Recent,
    Saved,
}

impl Board {
    pub(in crate::chat) fn attachment_controls(&self, t: &Thread, cx: &mut Context<Self>) -> Div {
        let mut panel = col().gap(px(4.)).min_w_0();
        let lib = &t.library;
        if t.files.is_empty()
            && t.deferred_files.is_empty()
            && lib.recent.is_empty()
            && lib.saved.is_empty()
        {
            if t.pending_files > 0 && t.busy {
                return panel.child(label("Preparing files for later…", MUTED, 12.));
            }
            return panel;
        }
        let id = t.id;
        let title = if !t.deferred_files.is_empty() {
            format!(
                "{} staged · {}",
                t.deferred_files.len(),
                if t.busy {
                    "Attach manually after this run"
                } else {
                    "Choose Attach to include in your message"
                }
            )
        } else {
            format!(
                "Attachments · {} saved · {}",
                lib.saved.len(),
                if lib.open { "Hide" } else { "Manage" }
            )
        };
        panel = panel.child(
            row().child(
                ghost()
                    .id("attachment-library")
                    .child(label(title, self.accent.light, 12.).truncate())
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let t = b.chat_mut();
                        if t.id == id {
                            t.library.open ^= true;
                            cx.notify();
                        }
                    })),
            ),
        );
        if !t.busy {
            let limit = budget(t.links.len() + t.files.len());
            for file in &t.files {
                if let Data::Text(text) = &file.data {
                    let count = text.chars().count();
                    if count > limit {
                        panel = panel.child(label(format!("{} · Up to {limit} of {count} characters · Beginning and end only", file.name), GOLD, 12.).whitespace_normal());
                    }
                }
            }
            if t.files.iter().any(|f| {
                f.name.rsplit_once('.').is_some_and(|(_, ext)| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "pdf" | "docx" | "xlsx" | "pptx"
                    )
                })
            }) {
                panel = panel.child(
                    label(
                        "Text only · No OCR · Spreadsheet values may include hidden columns",
                        MUTED,
                        12.,
                    )
                    .whitespace_normal(),
                );
            }
        }
        if !lib.open {
            return panel;
        }
        if !t.temporary {
            panel = panel.child(label("Save copy stores unencrypted text or PNG in this chat on this device (5 MiB total). Attach to send again.", MUTED, 12.).whitespace_normal());
        }
        let mut list = col()
            .id("attachment-library-files")
            .max_h(px(148.))
            .overflow_y_scroll();
        let mut n = 0usize;
        for (group, caption, files) in [
            (Group::Staged, "Staged", t.deferred_files.as_slice()),
            (
                Group::Attached,
                if t.busy { "Sent" } else { "Attached" },
                t.files.as_slice(),
            ),
            (Group::Recent, "Recent", lib.recent.as_slice()),
            (Group::Saved, "Saved", &[]),
        ] {
            let items: Vec<_> = if group == Group::Saved {
                lib.saved
                    .iter()
                    .enumerate()
                    .filter_map(|(i, copy)| copy.file().map(|f| (i, f)))
                    .collect()
            } else {
                files.iter().enumerate().collect()
            };
            for (index, file) in items {
                let saved = lib.contains(file);
                let attached = t.files.iter().any(|f| f.same(file));
                if group == Group::Recent && (attached || saved) {
                    continue;
                }
                n += 1;
                let mut line = row().gap(px(6.)).child(label(caption, MUTED, 12.)).child(
                    label(file.name.clone(), FG, 12.)
                        .min_w_0()
                        .flex_1()
                        .truncate(),
                );
                if !t.busy && !attached {
                    let item = file.clone();
                    line = line.child(ghost().id(("attach-again", n)).child("Attach").on_click(
                        cx.listener(move |b, _, _, cx| {
                            let t = b.chat_mut();
                            if t.id != id {
                                return;
                            }
                            if t.reuse(item.clone()) {
                                if group == Group::Staged
                                    && t.deferred_files.get(index).is_some_and(|f| f.same(&item))
                                {
                                    t.deferred_files.remove(index);
                                }
                                b.autofocus = Some(Field::Prompt);
                            }
                            b.save_chat();
                            cx.notify();
                        }),
                    ));
                }
                if !t.temporary && !saved {
                    let item = file.clone();
                    line = line.child(ghost().id(("save-copy", n)).child("Save copy").on_click(
                        cx.listener(move |b, _, _, cx| {
                            let t = b.chat_mut();
                            if t.id != id || t.temporary {
                                return;
                            }
                            if let Err(e) = t.library.save(item.clone()) {
                                t.notice = e.into();
                            } else {
                                b.save_chat();
                            }
                            cx.notify();
                        }),
                    ));
                }
                if group != Group::Attached {
                    let item = file.clone();
                    line = line.child(
                        ghost()
                            .id(("forget-copy", n))
                            .child(if group == Group::Saved {
                                "Delete copy"
                            } else {
                                "Discard"
                            })
                            .on_click(cx.listener(move |b, _, _, cx| {
                                let t = b.chat_mut();
                                if t.id != id {
                                    return;
                                }
                                match group {
                                    Group::Staged => t.deferred_files.retain(|f| !f.same(&item)),
                                    Group::Saved => {
                                        t.library.saved.retain(|copy| !copy.matches(&item));
                                        t.library.recent.retain(|f| !f.same(&item));
                                    }
                                    Group::Recent => t.library.recent.retain(|f| !f.same(&item)),
                                    Group::Attached => {}
                                }
                                b.save_chat();
                                cx.notify();
                            })),
                    );
                }
                list = list.child(line);
            }
        }
        panel.child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str) -> Attachment {
        Attachment {
            name: "notes.txt".into(),
            data: Data::Text(Arc::new(text.into())),
        }
    }

    #[test]
    fn only_explicitly_saved_copies_survive_restart() {
        let mut t = Thread {
            files: vec![file("private content"), file("saved content")],
            ..Default::default()
        };
        t.turns.push(Turn::request("read".into(), &t.files, &[]));
        t.deferred_files.push(file("deferred content"));
        t.remember_last_attachments();
        assert!(t.files.is_empty());
        assert_eq!(t.reusable_for_turn(0).len(), 2);
        let serialized = serde_json::to_string(&t).unwrap();
        assert!(!serialized.contains("private content") && !serialized.contains("saved content"));
        t.library.save(file("saved content")).unwrap();
        t.library.save(file("saved content")).unwrap();
        let serialized = serde_json::to_string(&t).unwrap();
        assert!(
            serialized.contains("saved content")
                && !serialized.contains("private content")
                && !serialized.contains("deferred content")
        );
        let restored: Thread = serde_json::from_str(&serialized).unwrap();
        assert_eq!(restored.reusable_for_turn(0).len(), 1);
        assert!(restored.reusable_for_turn(0)[0].same(&file("saved content")));
        assert!(restored.reusable_for_turn(1).is_empty());
        assert!(restored.files.is_empty());
    }

    #[test]
    fn busy_run_cannot_take_a_staged_attachment() {
        let mut t = Thread {
            busy: true,
            ..Default::default()
        };
        assert!(!t.reuse(file("example")));
        assert!(t.files.is_empty());
        t.busy = false;
        assert!(t.reuse(file("example")));
        assert!(t.reuse(file("example")));
        assert_eq!(t.files.len(), 1);
        for i in 0..8 {
            t.library.save(file(&i.to_string())).unwrap();
        }
        assert_eq!(t.library.save(file("overflow")), Err(FULL));
    }

    #[test]
    fn saved_images_round_trip_without_reopening_the_source() {
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(8, 8)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = Source::Clipboard(png.into_inner()).read().unwrap();
        let mut lib = Library::default();
        lib.save(image.clone()).unwrap();
        let restored: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
        assert!(restored.contains(&image));
    }
}
