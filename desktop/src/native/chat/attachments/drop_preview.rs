use super::*;

impl Thread {
    pub(in crate::chat) fn free_attachment_slots(&self) -> usize {
        8usize.saturating_sub(self.links.len() + self.files.len() + self.pending_files)
    }
}

/// Hovering never reads files. Only the existing drop handler starts validation and decoding.
pub(in crate::chat) struct FileDrag {
    count: usize,
    names: String,
}

impl FileDrag {
    pub(in crate::chat) fn from_paths(paths: &[PathBuf]) -> Option<Self> {
        if paths.is_empty() {
            return None;
        }
        let mut names = paths
            .iter()
            .take(2)
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy())
            .collect::<Vec<_>>()
            .join("  ·  ");
        if paths.len() > 2 {
            names.push_str(&format!("  +{}", paths.len() - 2));
        }
        Some(Self {
            count: paths.len(),
            names,
        })
    }

    fn title(&self, remaining: usize) -> String {
        match (self.count, remaining) {
            (_, 0) => "Attachment limit reached".into(),
            (n, 1) if n > 1 => "Only 1 attachment slot left".into(),
            (n, free) if n > free => format!("Only {free} attachment slots left"),
            (1, _) => "Drop to attach file".into(),
            (n, _) => format!("Drop to attach {n} files"),
        }
    }

    pub(in crate::chat) fn overlay(&self, remaining: usize, accent: u32, reduced: bool) -> Div {
        let (glyph, color) = if self.count > remaining {
            ("alert", RED)
        } else {
            ("paperclip", accent)
        };
        let content = row()
            .max_w_full()
            .gap(px(12.))
            .child(icon(glyph, color).size(px(24.)).flex_none())
            .child(
                col()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        label(self.title(remaining), color, 14.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(label(self.names.clone(), FG, 12.).truncate()),
            );
        let frame = row()
            .absolute()
            .inset_0()
            .rounded(px(17.))
            .border_1()
            .border_color(rgb(color))
            .px(px(16.))
            .bg(rgb(SURFACE))
            .justify_center();
        if reduced {
            frame.child(content)
        } else {
            frame.child(motion::chip("drop-preview", 0, content))
        }
    }
}

fn byte_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024. * 1024.))
    }
}

impl Attachment {
    pub(in crate::chat) fn preview(&self, accent: u32) -> Div {
        let (thumbnail, caption) = match &self.data {
            Data::Picture(pic) => (
                div().rounded(px(6.)).overflow_hidden().child(
                    img(pic.clone())
                        .size(px(42.))
                        .object_fit(gpui::ObjectFit::Contain),
                ),
                format!("PNG  ·  {}", byte_size(pic.bytes.len())),
            ),
            Data::Text(text) => (
                div().child(icon("paperclip", accent).size(px(18.))),
                format!("Text  ·  {}", byte_size(text.len())),
            ),
        };
        row()
            .gap(px(8.))
            .py(px(4.))
            .child(thumbnail.flex_none())
            .child(
                col()
                    .max_w(px(155.))
                    .min_w_0()
                    .child(label(self.name.clone(), FG, 12.).truncate())
                    .child(label(caption, MUTED, 11.)),
            )
    }
}

#[test]
fn drag_preview_limits_names_and_hides_parent_folders() {
    assert!(FileDrag::from_paths(&[]).is_none());
    let paths = ["private/Überblick.md", "local/pic.png", "more.txt"].map(PathBuf::from);
    let drag = FileDrag::from_paths(&paths).unwrap();
    assert_eq!(drag.names, "Überblick.md  ·  pic.png  +1");
    assert_eq!(drag.title(3), "Drop to attach 3 files");
    assert_eq!(drag.title(1), "Only 1 attachment slot left");
    assert_eq!(drag.title(0), "Attachment limit reached");
    let single = FileDrag::from_paths(&paths[..1]).unwrap();
    assert_eq!(single.title(1), "Drop to attach file");
}

#[test]
fn preview_reserves_pending_files_and_link_capacity() {
    let mut thread = Thread::default();
    thread.links.push("file:notes.md".into());
    thread.pending_files = 6;
    assert_eq!(thread.free_attachment_slots(), 1);
    thread.files.push(Attachment {
        name: "prompt.txt".into(),
        data: Data::Text(Arc::new("example".into())),
    });
    assert_eq!(thread.free_attachment_slots(), 0);
    assert_eq!(byte_size(512), "512 B");
    assert_eq!(byte_size(1536), "1.5 KiB");
    assert_eq!(byte_size(1 << 20), "1.0 MiB");
}
