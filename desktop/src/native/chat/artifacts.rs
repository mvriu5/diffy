//! A user-controlled, local revision history. Nothing is attached automatically.
use super::*;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};

pub(super) const PREVIEW: &str = "diffy:artifact";
const MAX_BYTES: usize = 128 * 1024;
const KEEP: usize = 16;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Notebook {
    versions: Vec<Revision>,
    #[serde(default)]
    offset: usize,
    #[serde(skip)]
    selected: Option<usize>,
    #[serde(skip)]
    editor: Option<gpui::Entity<textfield::TextField>>,
}

#[derive(Serialize, Deserialize, PartialEq)]
struct Revision {
    language: String,
    text: String,
}

impl Revision {
    fn parse(source: &str) -> Self {
        // For a single fenced example, extract the deliverable without the
        // surrounding explanation. Preserve mixed examples as one document.
        let mut block = None;
        let mut code = String::new();
        let mut collecting = false;
        for event in Parser::new(source) {
            match event {
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                    if block.is_some() {
                        return Self::plain(source);
                    }
                    block = Some(
                        info.split_whitespace()
                            .next()
                            .unwrap_or("text")
                            .to_lowercase(),
                    );
                    collecting = true;
                }
                Event::End(TagEnd::CodeBlock) => collecting = false,
                Event::Text(t) if collecting => code.push_str(&t),
                _ => {}
            }
        }
        if let Some(language) = block
            && !code.is_empty()
            && language != "diffy"
            && language.len() <= 32
        {
            Self {
                language,
                text: code,
            }
        } else {
            Self::plain(source)
        }
    }

    fn plain(source: &str) -> Self {
        let start = source
            .trim_start()
            .chars()
            .take(16)
            .collect::<String>()
            .to_ascii_lowercase();
        let html = [
            "<!doctype html",
            "<html",
            "<svg",
            "<body",
            "<style",
            "<div",
            "<main",
        ]
        .iter()
        .any(|s| start.starts_with(s));
        Self {
            language: if html { "html" } else { "markdown" }.into(),
            text: source.to_owned(),
        }
    }

    fn filename(&self, version: usize) -> String {
        let ext = match self.language.as_str() {
            "markdown" | "md" => "md",
            "html" | "htm" => "html",
            "svg" => "svg",
            "javascript" | "js" => "js",
            "typescript" | "ts" => "ts",
            "rust" | "rs" => "rs",
            "python" | "py" => "py",
            s @ ("css" | "json" | "yaml" | "sql" | "jsx" | "tsx" | "toml" | "csv") => s,
            _ => "txt",
        };
        format!("artifact-v{version}.{ext}")
    }
}

impl Notebook {
    pub(super) fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }

    fn save(&mut self, revision: Revision) -> Result<()> {
        if revision.text.trim().is_empty() || revision.text.len() > MAX_BYTES {
            return Err("Choose nonempty content up to 128 KiB.");
        }
        if self.versions.last() != Some(&revision) {
            self.versions.push(revision);
            if self.versions.len() > KEEP {
                self.versions.remove(0);
                self.offset += 1;
            }
        }
        self.selected = None;
        self.editor = None;
        Ok(())
    }
}

impl Board {
    pub(super) fn open_artifact(&mut self, args: &str, cx: &mut Context<Self>) {
        let t = self.chat_mut();
        let args = args.trim();
        if !args.is_empty() && t.artifacts.editor.is_some() {
            t.notice = "Save or cancel your artifact edit first.".into();
            t.inspector.open_url(PREVIEW.to_owned());
            return;
        } else if args.is_empty() && !t.artifacts.is_empty() {
            t.notice.clear();
        } else {
            let source = if args.is_empty() || args == "last" {
                t.turns
                    .iter()
                    .rev()
                    .find(|turn| !turn.user && !turn.interrupted)
                    .map(|turn| turn.text.as_str())
            } else {
                Some(args)
            };
            match source {
                None => {
                    t.notice = "Add text after /artifact or open a completed reply.".into();
                    cx.notify();
                    return;
                }
                Some(text) => {
                    if let Err(e) = t.artifacts.save(Revision::parse(text)) {
                        t.notice = e.into();
                        cx.notify();
                        return;
                    }
                    t.notice.clear();
                }
            }
        }
        t.prompt.clear();
        t.inspector.open_url(PREVIEW.to_owned());
    }

    pub(super) fn artifact_preview(&self, t: &Thread, cx: &mut Context<Self>) -> Div {
        let book = &t.artifacts;
        let index = book
            .selected
            .unwrap_or_else(|| book.versions.len().saturating_sub(1));
        let Some(rev) = book.versions.get(index) else {
            return col().child(label("Use /artifact to open a reply.", MUTED, 12.));
        };
        let version = book.offset + index + 1;
        let name = rev.filename(version);
        let mut pane = col().flex_1().min_h_0().min_w_0();
        let mut bar = row()
            .px(px(8.))
            .py(px(5.))
            .gap(px(2.))
            .flex_none()
            .border_b_1()
            .border_color(rgb(LINE));
        if let Some(editor) = &book.editor {
            let field = editor.clone();
            let language = rev.language.clone();
            bar = bar
                .child(label(name, MUTED, 12.).flex_1().truncate())
                .child(
                    ghost()
                        .id("artifact-cancel")
                        .child("Cancel")
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.chat_mut().artifacts.editor = None;
                            cx.notify();
                        })),
                )
                .child(
                    button("Save version")
                        .id("artifact-save")
                        .on_click(cx.listener(move |b, _, _, cx| {
                            let text = field.read(cx).text().to_owned();
                            let t = b.chat_mut();
                            match t.artifacts.save(Revision {
                                language: language.clone(),
                                text,
                            }) {
                                Ok(()) => {
                                    t.notice.clear();
                                    b.save_chat();
                                }
                                Err(e) => t.notice = e.into(),
                            }
                            cx.notify();
                        })),
                );
            return pane.child(bar).child(
                col()
                    .id("artifact-edit")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(10.))
                    .child(editor.clone())
                    .child(
                        label("Keeps the latest 16 versions in this chat.", MUTED, 12.)
                            .mt(px(6.))
                            .whitespace_normal(),
                    ),
            );
        }
        for (id, glyph, target) in [
            ("artifact-prev", "arrow-left", index.checked_sub(1)),
            (
                "artifact-next",
                "arrow-right",
                (index + 1 < book.versions.len()).then_some(index + 1),
            ),
        ] {
            bar = bar.child(
                ghost()
                    .id(id)
                    .size(px(24.))
                    .px_0()
                    .child(icon(glyph, if target.is_some() { MUTED } else { DIM }))
                    .when_some(target, |el, i| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            b.chat_mut().artifacts.selected = Some(i);
                            cx.notify();
                        }))
                    }),
            );
        }
        let copy_key = format!("artifact-{}-{version}", t.id);
        let export_name = name.clone();
        let export = rev.text.clone();
        bar = bar
            .child(label(name.clone(), FG, 12.).flex_1().min_w_0().truncate())
            .child(
                ghost()
                    .id("artifact-edit-start")
                    .size(px(26.))
                    .px_0()
                    .child(icon("pencil", MUTED))
                    .side_tip("artifact-edit-start", self, cx, || {
                        tooltip_label("Edit source", FG)
                    })
                    .on_click(cx.listener(move |b, _, window, cx| {
                        let book = &mut b.chat_mut().artifacts;
                        let Some(rev) = book.versions.get(index) else {
                            return;
                        };
                        let editor = cx.new(|cx| {
                            let mut editor = textfield::TextField::new("Artifact source", true, cx);
                            editor.min_height = 240.;
                            editor.max_height = Some(px(640.));
                            editor.set_text(&rev.text, cx);
                            editor
                        });
                        let focus = editor.read(cx).focus_handle().clone();
                        window.focus(&focus, cx);
                        book.editor = Some(editor);
                        cx.notify();
                    })),
            )
            .child(self.copy_button(copy_key, rev.text.clone(), "artifact-copy", cx))
            .child(
                ghost()
                    .id("artifact-attach")
                    .size(px(26.))
                    .px_0()
                    .child(icon("paperclip", MUTED))
                    .side_tip("artifact-attach", self, cx, || {
                        tooltip_label("Attach this version to the next message", FG)
                    })
                    .on_click(cx.listener(move |b, _, _, cx| {
                        let t = b.chat_mut();
                        if t.busy || t.free_attachment_slots() == 0 {
                            t.notice =
                                "Wait for the current reply or free an attachment slot.".into();
                        } else if let Some(rev) = t.artifacts.versions.get(index) {
                            t.files.push(attachments::Attachment {
                                name: name.clone(),
                                data: attachments::Data::Text(Arc::new(rev.text.clone())),
                            });
                            t.notice.clear();
                            b.autofocus = Some(Field::Prompt);
                            b.save_chat();
                        }
                        cx.notify();
                    })),
            )
            .child(
                ghost()
                    .id("artifact-export")
                    .px(px(5.))
                    .child("Export")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
                            return;
                        };
                        let picker = cx.prompt_for_new_path(&dir, Some(&export_name));
                        let source = export.clone();
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(path))) = picker.await
                                && std::fs::write(path, source).is_err()
                            {
                                let _ = this.update(cx, |b, cx| {
                                    b.error = Some("Could not export the artifact.");
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    })),
            );
        pane = pane.child(bar);
        #[cfg(windows)]
        if matches!(rev.language.as_str(), "html" | "htm" | "svg") {
            return pane.child(self.artifact_html(t, &rev.text, cx));
        }
        let key = format!("artifact-body-{}-{version}", t.id);
        let mut body = col()
            .id(gpui::SharedString::from(key.clone()))
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .p(px(14.));
        if matches!(rev.language.as_str(), "md" | "markdown") {
            body = body.child(markdown::selectable(self, &key, &rev.text, None, cx));
        } else {
            body = body.font_family("Geist Mono").text_size(px(12.));
            for line in review::code_block(&rev.language, &rev.text) {
                body = body.child(
                    div()
                        .flex_none()
                        .min_h(px(18.))
                        .whitespace_nowrap()
                        .child(line),
                );
            }
        }
        pane.child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assistant_reply_becomes_source_or_complete_markdown() {
        let single = "Here it is\n~~~html\n<p>Hello</p>\n~~~";
        let parsed = Revision::parse(single);
        assert_eq!(parsed.text, "<p>Hello</p>\n");
        assert_eq!(parsed.filename(2), "artifact-v2.html");
        let mixed = format!("{single}\n{single}");
        assert_eq!(Revision::parse(&mixed).text, mixed);
        assert_eq!(
            Revision::parse("~~~../evil\nx\n~~~").filename(3),
            "artifact-v3.txt"
        );
    }

    #[test]
    fn revisions_survive_reload_and_bound_storage() {
        let mut book = Notebook::default();
        for i in 0..KEEP + 2 {
            book.save(Revision::plain(&i.to_string())).unwrap();
        }
        book.save(Revision::plain(&(KEEP + 1).to_string())).unwrap();
        assert!(
            book.save(Revision::plain(&"x".repeat(MAX_BYTES + 1)))
                .is_err()
        );
        let saved = serde_json::to_string(&book).unwrap();
        let loaded: Notebook = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.offset, 2);
        assert_eq!(loaded.versions.len(), KEEP);
        assert_eq!(loaded.versions[0].text, "2");
    }
}
