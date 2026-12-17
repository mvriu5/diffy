//! Local Markdown documents. Each account owns a separate database.
use super::*;
mod commands;
mod files;
pub(super) mod live;
mod pdf;
use rusqlite::{Connection, params};
use textfield::TextField;

#[derive(Default)]
pub(super) struct State {
    db: Option<Connection>,
    path: Option<std::path::PathBuf>,
    documents: Vec<Document>,
    ghost: Option<(std::time::Instant, usize, bool, String)>,
    create_failed: bool,
    focus_title: bool,
    actions: Option<Actions>,
    notice: Option<(Option<i64>, &'static str)>,
}

struct Actions {
    id: i64,
    position: gpui::Point<gpui::Pixels>,
    confirming: bool,
    in_editor: bool,
}

struct Document {
    id: i64,
    title: String,
    body: String,
    links: Vec<live::Reference>,
    pending: Option<gpui::Task<()>>,
    writes: Arc<std::sync::Mutex<()>>,
    revision: Arc<()>,
    inline: std::cell::OnceCell<Vec<live::Reference>>,
    failed: bool,
    pinned: bool,
    editor: Option<Editor>,
}

struct Editor {
    title: gpui::Entity<TextField>,
    body: gpui::Entity<TextField>,
    menu: Option<commands::Menu>,
    last_point: Option<usize>,
}

impl Document {
    fn name(&self) -> String {
        match self.title.trim() {
            "" => "Untitled".into(),
            title => title.to_owned(),
        }
    }

    fn export_body(&self) -> String {
        if self.links.is_empty() {
            return self.body.clone();
        }
        let mut out = String::new();
        for link in &self.links {
            out.push_str(&format!("[{}]({})\n", link.token, link.url));
        }
        out.push('\n');
        out.push_str(&self.body);
        out
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            id: self.id,
            title: self.title.clone(),
            body: self.body.clone(),
            links: live::urls(&self.links),
            writes: self.writes.clone(),
            revision: Arc::downgrade(&self.revision),
        }
    }
    fn save(&mut self, db: &Connection) {
        self.pending = None;
        self.revision = Default::default();
        self.failed = !self.snapshot().write(db);
    }
}

// One writer at a time per document. A superseded snapshot cannot
// overwrite a newer edit, even if its background task started late.
struct Snapshot {
    id: i64,
    title: String,
    body: String,
    links: String,
    writes: Arc<std::sync::Mutex<()>>,
    revision: std::sync::Weak<()>,
}
impl Snapshot {
    fn write(&self, db: &Connection) -> bool {
        let _guard = self.writes.lock().unwrap_or_else(|e| e.into_inner());
        self.revision.strong_count() > 0 && matches!(
            db.execute(
                "UPDATE notes SET title=?1, body=?2, links=?3, modified=unixepoch('subsec') WHERE id=?4",
                params![self.title, self.body, self.links, self.id],
            ),
            Ok(1)
        )
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.flush();
    }
}

impl State {
    pub(super) fn flush(&mut self) -> bool {
        let Some(db) = &self.db else {
            return self.documents.is_empty();
        };
        for doc in &mut self.documents {
            if doc.pending.is_some() || doc.failed {
                doc.save(db);
            }
        }
        !self.documents.iter().any(|d| d.failed)
    }

    fn schedule(&mut self, id: i64, cx: &mut Context<Board>) {
        let Some(doc) = self.documents.iter_mut().find(|d| d.id == id) else {
            return;
        };
        doc.failed = false;
        doc.revision = Default::default();
        let revision = Arc::downgrade(&doc.revision);
        let executor = cx.background_executor().clone();
        doc.pending = Some(cx.spawn(async move |this, cx| {
            executor.timer(std::time::Duration::from_millis(400)).await;
            let Ok(Some((snapshot, path))) = this.update(cx, |b, _| {
                let doc = b.notes.get(id)?;
                if !revision.ptr_eq(&Arc::downgrade(&doc.revision)) {
                    return None;
                }
                Some((doc.snapshot(), b.notes.path.clone()?))
            }) else {
                return;
            };
            let saved = executor
                .spawn(async move {
                    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
                        .is_ok_and(|db| snapshot.write(&db))
                })
                .await;
            let _ = this.update(cx, |b, cx| {
                if let Some(doc) = b.notes.documents.iter_mut().find(|d| d.id == id)
                    && revision.ptr_eq(&Arc::downgrade(&doc.revision))
                {
                    if saved {
                        b.pulse.saved = Some(std::time::Instant::now());
                    }
                    doc.failed = !saved;
                    doc.pending = None;
                    cx.notify();
                }
            });
        }));
    }

    pub fn load(path: std::path::PathBuf) -> Self {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut state = Connection::open(&path)
            .and_then(Self::init)
            .unwrap_or_default();
        state.path = Some(path);
        state
    }

    fn init(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;
            CREATE TABLE IF NOT EXISTS notes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL DEFAULT '',
                modified REAL NOT NULL DEFAULT (unixepoch('subsec'))
            );",
        )?;
        if !db.column_exists(None, "notes", "pinned")? {
            db.execute(
                "ALTER TABLE notes ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !db.column_exists(None, "notes", "links")? {
            db.execute(
                "ALTER TABLE notes ADD COLUMN links TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        let documents = db
            .prepare("SELECT id,title,body,pinned,links FROM notes ORDER BY modified DESC,id DESC")?
            .query_map([], |row| {
                let mut links: Vec<_> = row
                    .get::<_, String>(4)?
                    .lines()
                    .filter_map(live::Reference::from_url)
                    .collect();
                let mut body: String = row.get(2)?;
                live::take_badges(&mut body, &mut links);
                Ok(Document {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    body,
                    links,
                    pinned: row.get(3)?,
                    pending: None,
                    writes: Default::default(),
                    revision: Default::default(),
                    inline: Default::default(),
                    failed: false,
                    editor: None,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut state = Self::default();
        state.db = Some(db);
        state.documents = documents;
        Ok(state)
    }

    fn create(&mut self) -> Option<i64> {
        self.insert(String::new(), String::new())
    }

    fn insert(&mut self, title: String, mut body: String) -> Option<i64> {
        let db = self.db.as_ref()?;
        let mut links = vec![];
        live::take_badges(&mut body, &mut links);
        db.execute(
            "INSERT INTO notes(title,body,links) VALUES(?1,?2,?3)",
            params![title, body, live::urls(&links)],
        )
        .ok()?;
        let id = db.last_insert_rowid();
        self.documents.insert(
            0,
            Document {
                id,
                title,
                body,
                links,
                pinned: false,
                pending: None,
                writes: Default::default(),
                revision: Default::default(),
                inline: Default::default(),
                failed: false,
                editor: None,
            },
        );
        Some(id)
    }

    fn toggle_pin(&mut self, id: i64) -> bool {
        let Some(doc) = self.documents.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        if !matches!(
            self.db.as_ref().unwrap().execute(
                "UPDATE notes SET pinned=?1 WHERE id=?2",
                params![!doc.pinned, id]
            ),
            Ok(1)
        ) {
            return false;
        }
        doc.pinned = !doc.pinned;
        true
    }

    fn delete(&mut self, id: i64) -> bool {
        if !matches!(
            self.db
                .as_ref()
                .unwrap()
                .execute("DELETE FROM notes WHERE id=?1", [id]),
            Ok(1)
        ) {
            return false;
        }
        self.documents.retain(|d| d.id != id);
        self.actions = None;
        true
    }

    fn get(&self, id: i64) -> Option<&Document> {
        self.documents.iter().find(|doc| doc.id == id)
    }
}

impl Board {
    fn note_field(
        id: i64,
        value: &str,
        body: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<TextField> {
        let field = cx.new(|cx| {
            let mut field = TextField::new(
                if body {
                    "Write Markdown, type / for commands or @ for issues and pull requests…"
                } else {
                    "Untitled"
                },
                body,
                cx,
            );
            field.plain = true;
            field.markdown = body;
            field.set_text(value, cx);
            field
        });
        cx.observe(&field, move |b, field, cx| {
            let Some(index) = b.notes.documents.iter().position(|doc| doc.id == id) else {
                return;
            };
            let doc = &mut b.notes.documents[index];
            let Some(editor) = &mut doc.editor else {
                return;
            };
            let source = if body { &editor.body } else { &editor.title };
            if source != &field {
                return;
            }
            let value = field.read(cx).text();
            let mut catalog = false;
            let point = field.read(cx).insertion_point();
            if body && (value != doc.body || point != editor.last_point) {
                editor.last_point = point;
                let next = field
                    .read(cx)
                    .insertion_point()
                    .and_then(|at| commands::Menu::at(value, at));
                if next != editor.menu {
                    catalog = next.as_ref().is_some_and(|m| m.mention)
                        && !editor.menu.as_ref().is_some_and(|m| m.mention);
                    editor.menu = next;
                }
            }
            let slot = if body { &mut doc.body } else { &mut doc.title };
            if slot == value {
                if body {
                    cx.notify();
                }
                if catalog {
                    b.load_catalog(String::new(), cx);
                }
                return;
            }
            value.clone_into(slot);
            if body {
                doc.inline.take();
            }
            if !body {
                b.tabs.rename_note(id, doc.name());
            }
            b.notes.schedule(id, cx);
            b.notes.documents[..=index].rotate_right(1);
            if catalog {
                b.load_catalog(String::new(), cx);
            }
            cx.notify();
        })
        .detach();
        field
    }

    pub(super) fn sync_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.rendering.is_none()
            && self.notes.actions.as_ref().is_some_and(|a| {
                if a.in_editor {
                    self.tabs.note_id() != Some(a.id)
                } else {
                    self.tabs.current().is_some() || self.tab != 5
                }
            })
        {
            self.notes.actions = None;
        }
        let Some(id) = self.tabs.note_id() else {
            return;
        };
        let Some(doc) = self.notes.documents.iter_mut().find(|doc| doc.id == id) else {
            return;
        };
        if doc.editor.is_none() {
            self.tabs.rename_note(id, doc.name());
            doc.editor = Some(Editor {
                title: Self::note_field(id, &doc.title, false, cx),
                body: Self::note_field(id, &doc.body, true, cx),
                menu: None,
                last_point: None,
            });
        }
        let editor = doc.editor.as_ref().unwrap();
        let height = px((f32::from(content_size(window).height)
            - self.tabs.height()
            - 160.
            - if !doc.links.is_empty() || doc.body.contains('@') || doc.body.contains("github.com/")
            {
                44.
            } else {
                0.
            })
        .max(140.));
        if editor.body.read(cx).max_height != Some(height) {
            editor.body.update(cx, |f, cx| {
                f.max_height = Some(height);
                f.min_height = f32::from(height);
                cx.notify();
            });
        }
        if self.tabs.rendering.is_none() && std::mem::take(&mut self.notes.focus_title) {
            editor
                .title
                .read(cx)
                .focus_handle()
                .clone()
                .focus(window, cx);
        }
    }

    pub(super) fn note_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if e.keystroke.key == "escape" && self.notes.actions.take().is_some() {
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        let Some(id) = self.tabs.note_id() else {
            return false;
        };
        let Some(editor) = self.notes.get(id).and_then(|d| d.editor.as_ref()) else {
            return false;
        };
        let title = editor.title.read(cx).focus_handle().clone();
        let body = editor.body.read(cx).focus_handle().clone();
        let k = &e.keystroke;
        if !title.is_focused(window) && !body.is_focused(window) {
            return false;
        }
        if body.is_focused(window)
            && (k.modifiers.control || k.modifiers.platform)
            && let Some(action) = match k.key.as_str() {
                "b" => Some("**"),
                "i" => Some("*"),
                "k" if !k.modifiers.shift => Some("link"),
                _ => None,
            }
            && editor.body.read(cx).selection().is_some()
        {
            editor
                .body
                .clone()
                .update(cx, |field, cx| field.format_selection(action, window, cx));
        } else if body.is_focused(window)
            && editor.menu.is_some()
            && matches!(k.key.as_str(), "tab" | "escape")
            && !k.modifiers.control
            && !k.modifiers.platform
        {
            self.menu_action(
                if k.key == "tab" { "accept" } else { "dismiss" },
                window,
                cx,
            );
        } else if (k.modifiers.control || k.modifiers.platform)
            && matches!(k.key.as_str(), "w" | "tab")
        {
            self.tab_key(k, cx);
        } else if title.is_focused(window) && matches!(k.key.as_str(), "enter" | "tab") {
            body.focus(window, cx);
        } else if k.key == "tab" && k.modifiers.shift {
            title.focus(window, cx);
        } else if k.key == "escape" {
            self.focus.as_ref().unwrap().focus(window, cx);
        } else {
            if k.key == "k" && (k.modifiers.control || k.modifiers.platform) {
                return false;
            }
            // Let the input handle text without triggering board shortcuts.
            return true;
        }
        cx.stop_propagation();
        true
    }

    pub(super) fn note_selection(&self, cx: &App) -> Option<String> {
        let ed = self.notes.get(self.tabs.note_id()?)?.editor.as_ref()?;
        let body = ed.body.read(cx);
        Some(body.text().get(body.selection()?)?.to_owned())
    }
    pub(super) fn create_note(&mut self, cx: &mut Context<Self>) {
        let id = self.notes.create();
        self.notes.create_failed = id.is_none();
        if let Some(id) = id {
            self.tabs.open_note(id, "Untitled".into());
            self.notes.focus_title = true;
        } else {
            self.visit_section(5, cx)
        }
        cx.notify()
    }
    pub(super) fn notes_page(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        if self.notes.db.is_none() {
            return retry_row(
                "retry-notes",
                "Could not open local notes for this account.",
                cx,
                |b, _| {
                    if let Some(path) = b.notes.path.clone() {
                        b.notes = State::load(path);
                    }
                },
            );
        }
        const GAP: f32 = 18.;
        let actions = || {
            row()
                .gap(px(8.))
                .child(
                    button("Import .md")
                        .id("import-note")
                        .on_click(cx.listener(|b, _, _, cx| b.import_note(cx))),
                )
                .child(
                    submit("+ New note", self.accent, false)
                        .id("new-note")
                        .on_click(cx.listener(|b, _, _, cx| {
                            b.create_note(cx);
                        })),
                )
        };
        let mut page = col().gap(px(GAP)).child(
            row()
                .h(px(BUTTON_HEIGHT))
                .child(heading("Notes"))
                .child(div().flex_1())
                .when(!self.notes.documents.is_empty(), |el| el.child(actions())),
        );
        if let Some((_, msg)) = self.notes.notice {
            page = page.child(label(msg, MUTED, 13.));
        }
        if self.notes.create_failed {
            page = page.child(label("Could not create a local note.", RED, 13.));
        }
        let ghost = self
            .notes
            .ghost
            .as_ref()
            .filter(|(at, _, _, _)| !cx.reduce_motion() && at.elapsed().as_millis() < 180);
        if self.notes.documents.is_empty() && ghost.is_none() {
            return page.child(
                self.empty_state(window, GAP)
                    .gap(px(8.))
                    .child(motion::emblem("note", self.accent))
                    .child(heading("Your first note"))
                    .child(label(
                        "Write in Markdown. Notes stay on this device.",
                        MUTED,
                        CONTROL,
                    ))
                    .child(motion::section(actions().mt(px(10.)), 2)),
            );
        }
        for (pinned, heading) in [(true, "Pinned"), (false, "Recent notes")] {
            let mut list = card();
            let mut count = 0;
            let shrinking = ghost.filter(|(_, _, pin, _)| *pin == pinned);
            let placeholder = |at: &std::time::Instant, name: &str| {
                motion::fold(
                    row()
                        .h(px(64.))
                        .px(px(16.))
                        .child(label(name.to_owned(), MUTED, 13.)),
                    64.,
                    (at.elapsed().as_secs_f32() / 0.18).min(1.),
                )
            };
            for (index, doc) in self
                .notes
                .documents
                .iter()
                .filter(|d| d.pinned == pinned)
                .enumerate()
            {
                if let Some((at, pos, _, name)) = shrinking
                    && *pos == index
                {
                    list = list.child(placeholder(at, name))
                }
                count += 1;
                let id = doc.id;
                let name = doc.name();
                let excerpt: String = doc
                    .body
                    .trim_start()
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(140)
                    .collect();
                list = list.child(
                    row()
                        .id(("note", id as usize))
                        .on_drag(chat::flow::Source::Note(id), chat::flow::drag)
                        .gap(px(14.))
                        .px(px(16.))
                        .py(px(12.))
                        .when(index > 0, |el| el.border_t_1().border_color(rgb(LINE)))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(HOVER)))
                        .child(icon("note", self.accent.light))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(3.))
                                .child(
                                    label(name.clone(), FG, 14.)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate(),
                                )
                                .child(
                                    label(
                                        if excerpt.is_empty() {
                                            "Empty note".into()
                                        } else {
                                            excerpt
                                        },
                                        MUTED,
                                        13.,
                                    )
                                    .truncate(),
                                ),
                        )
                        .when(doc.failed, |el| el.child(label("Unsaved", RED, 12.)))
                        .on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(move |b, e: &gpui::MouseDownEvent, _, cx| {
                                b.notes.actions = Some(Actions {
                                    id,
                                    position: e.position,
                                    confirming: false,
                                    in_editor: false,
                                });
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(icon("right", DIM))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.tabs.open_note(id, name.clone());
                            cx.notify();
                        })),
                );
            }
            if let Some((at, pos, _, name)) = shrinking
                && *pos >= count
            {
                list = list.child(placeholder(at, name))
            }
            if count > 0 || shrinking.is_some() {
                page = page.child(motion::section(
                    col()
                        .gap(px(8.))
                        .child(section_title(heading, count))
                        .child(list),
                    usize::from(!pinned),
                ));
            }
        }
        page
    }

    pub(super) fn note_actions(&self, cx: &mut Context<Self>) -> Option<Div> {
        let actions = self.notes.actions.as_ref()?;
        let id = actions.id;
        let doc = self.notes.get(id)?;
        let mut menu =
            select_list("note-actions", 210.).on_mouse_down_out(cx.listener(move |b, _, _, cx| {
                if b.notes.actions.as_ref().is_some_and(|a| a.id == id) {
                    b.notes.actions = None;
                    cx.notify();
                }
            }));
        let choices = if actions.confirming {
            menu = menu.child(
                label(doc.name(), MUTED, 12.)
                    .px(px(8.))
                    .py(px(6.))
                    .truncate(),
            );
            vec![("confirm", "Delete permanently"), ("cancel", "Cancel")]
        } else {
            vec![
                ("pdf", "Export PDF"),
                ("md", "Export Markdown"),
                ("pin", if doc.pinned { "Unpin" } else { "Pin" }),
                ("delete", "Delete"),
            ]
        };
        for (key, caption) in choices {
            let color = if matches!(key, "delete" | "confirm") {
                RED
            } else {
                FG
            };
            let glyph = match key {
                "pin" => "pin",
                "cancel" => "close",
                "delete" | "confirm" => "trash",
                _ => "note",
            };
            menu = menu.child(
                select_option(key, false)
                    .child(icon(glyph, color))
                    .child(label(caption, color, 13.))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        if key == "delete" {
                            if let Some(a) = b.notes.actions.as_mut() {
                                a.confirming = true;
                            }
                        } else {
                            b.notes.actions = None;
                            match key {
                                "confirm" => {
                                    let ghost =
                                        b.notes.documents.iter().find(|d| d.id == id).map(|doc| {
                                            let pos = b
                                                .notes
                                                .documents
                                                .iter()
                                                .take_while(|d| d.id != id)
                                                .filter(|d| d.pinned == doc.pinned)
                                                .count();
                                            (std::time::Instant::now(), pos, doc.pinned, doc.name())
                                        });
                                    if b.notes.delete(id) {
                                        b.notes.ghost = ghost;
                                        b.pulse.removed = Some((
                                            std::time::Instant::now(),
                                            "Note deleted".into(),
                                        ));
                                        b.tabs.close_note(id);
                                        b.notes.notice = None;
                                    } else {
                                        b.error = Some("Could not delete the note.");
                                    }
                                }
                                "pin" => {
                                    if !b.notes.toggle_pin(id) {
                                        b.error = Some("Could not update the pin.");
                                    }
                                }
                                "pdf" | "md" => b.export_note(id, key == "pdf", cx),
                                _ => {}
                            }
                        }
                        cx.notify();
                    })),
            );
        }
        Some(
            div().absolute().child(
                gpui::deferred(
                    gpui::anchored()
                        .position(actions.position)
                        .snap_to_window_with_margin(px(8.))
                        .child(menu),
                )
                .with_priority(3),
            ),
        )
    }

    pub(super) fn note_options_button(&self, id: i64, cx: &mut Context<Self>) -> Div {
        div().absolute().top(px(14.)).right(px(20.)).child(
            ghost()
                .id("note-more")
                .gap(px(3.))
                .w(px(34.))
                .children((0..3).map(|_| dot(MUTED).size(px(4.))))
                .on_click(cx.listener(move |b, _, window, cx| {
                    let mut position = window.mouse_position();
                    position.x -= px(196.);
                    position.y += px(16.);
                    b.notes.actions = Some(Actions {
                        id,
                        position,
                        confirming: false,
                        in_editor: true,
                    });
                    cx.notify();
                })),
        )
    }

    pub(super) fn note_page(&self, id: i64, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(doc) = self.notes.get(id) else {
            return label("This note is unavailable on this device.", RED, 14.);
        };
        let editor = doc.editor.as_ref().unwrap();
        let title = div()
            .text_size(px(34.))
            .font_weight(FontWeight::BOLD)
            .line_height(px(46.))
            .pr(px(42.))
            .child(editor.title.clone());
        let mut page = col().w_full().max_w(px(840.)).mx_auto().gap(px(20.)).child(
            row().child(title.flex_1().min_w_0()).when(
                !doc.failed && doc.pending.is_some(),
                |el| {
                    el.child(
                        label("Saving...", DIM, 12.)
                            .w(px(62.))
                            .flex_none()
                            .mr(px(36.)),
                    )
                },
            ),
        );
        if doc.failed {
            page = page.child(retry_row("retry-note", "Not saved", cx, move |b, cx| {
                b.notes.schedule(id, cx)
            }));
        }
        if let Some((Some(owner), msg)) = self.notes.notice
            && owner == id
        {
            page = page.child(label(msg, MUTED, 13.));
        }
        let mut links = doc.links.clone();
        for link in doc.inline.get_or_init(|| live::portable(&doc.body).1) {
            if !links.contains(link) {
                links.push(link.clone());
            }
        }
        if !links.is_empty() {
            let mut badges = row()
                .gap(px(6.))
                .flex_wrap()
                .max_h(px(84.))
                .id("note-badges")
                .overflow_y_scroll();
            for (i, link) in links.into_iter().enumerate() {
                let color = if link.pull { 0xb493fa } else { GREEN };
                badges = badges.child(
                    row()
                        .gap(px(6.))
                        .px(px(9.))
                        .h(px(24.))
                        .rounded_full()
                        .bg(tinted(color, 0x20))
                        .child(icon(if link.pull { "pr" } else { "issue" }, color))
                        .child(label(link.token, color, 12.))
                        .when(i < doc.links.len(), |badge| {
                            badge.child(
                                div()
                                    .id(("unlink-note", i))
                                    .rounded_full()
                                    .p(px(2.))
                                    .hover(|s| s.bg(rgb(CONTROL_LINE)))
                                    .child(icon("close", MUTED).size(px(12.)))
                                    .on_click(cx.listener(move |b, _, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(doc) =
                                            b.notes.documents.iter_mut().find(|d| d.id == id)
                                            && i < doc.links.len()
                                        {
                                            doc.links.remove(i);
                                            b.notes.schedule(id, cx);
                                            cx.notify();
                                        }
                                    })),
                            )
                        })
                        .cursor_pointer()
                        .id(("note-ref", i))
                        .hover(|s| s.bg(rgb(ACTIVE)))
                        .on_click(cx.listener(move |b, _, _, cx| b.open_target(&link.url, cx))),
                );
            }
            page = page.child(badges);
        }
        page.child(self.writing_area(editor, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_survive_restart_and_are_scoped_to_the_account() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes-alice.sqlite3");
        let mut state = State::load(path.clone());
        let first = state.create().unwrap();
        assert_eq!(state.get(first).unwrap().name(), "Untitled");
        let second = state.create().unwrap();
        let markdown = "# Überblick\n\n- [ ] **Änderung** 📝\n".repeat(4096);
        let doc = &mut state.documents[1];
        doc.title = " Release ".into();
        doc.body = markdown.clone();
        doc.save(state.db.as_ref().unwrap());
        assert!(!doc.failed);
        drop(state);

        let state = State::load(path);
        assert_eq!(state.get(first).unwrap().name(), "Release");
        assert_eq!(state.get(first).unwrap().body, markdown);
        assert!(state.get(second).unwrap().body.is_empty());
        let other = State::load(dir.path().join("notes-bob.sqlite3"));
        assert!(other.db.is_some() && other.documents.is_empty());
    }

    #[test]
    fn failed_write_keeps_text_for_retry() {
        let mut state = State::init(Connection::open_in_memory().unwrap()).unwrap();
        state.create().unwrap();
        let db = state.db.as_ref().unwrap();
        let doc = &mut state.documents[0];
        db.execute_batch("PRAGMA query_only=ON").unwrap();
        doc.body = "Draft".into();
        doc.save(db);
        assert!(doc.failed);
        db.execute_batch("PRAGMA query_only=OFF").unwrap();
        doc.save(db);
        assert!(!doc.failed);
        assert_eq!(
            db.query_row("SELECT body FROM notes", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "Draft"
        );
    }
}

#[test]
fn migrates_pins_and_deletes_without_changing_other_notes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.sqlite3");
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE notes(id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT, body TEXT, modified REAL); INSERT INTO notes VALUES(1,'Existing','Body',1);").unwrap();
    let mut state = State::load(path.clone());
    assert!(!state.get(1).unwrap().pinned);
    assert!(state.toggle_pin(1));
    let other = state.insert("Other".into(), "Other body".into()).unwrap();
    drop(state);
    let mut state = State::load(path.clone());
    assert!(state.get(1).unwrap().pinned);
    assert!(state.delete(1));
    drop(state);
    let state = State::load(path);
    assert!(state.get(1).is_none());
    assert_eq!(state.get(other).unwrap().body, "Other body");
}

#[test]
fn badges_survive_reopening_export_and_unlink_without_inline_text() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.sqlite3");
    let mut state = State::load(path.clone());
    let id = state
        .insert("Test".into(), "@code0-tech/sculptor!457 ".into())
        .unwrap();
    let doc = &mut state.documents[0];
    assert!(doc.body.is_empty());
    assert_eq!(doc.links.len(), 1);
    doc.body = "Before and after".into();
    doc.links
        .push(live::Reference::from_url("https://github.com/a/b/issues/2").unwrap());
    doc.save(state.db.as_ref().unwrap());
    drop(state);
    let mut state = State::load(path.clone());
    let doc = state.get(id).unwrap();
    assert_eq!(doc.body, "Before and after");
    assert_eq!(doc.links.len(), 2);
    let export = live::portable(&doc.export_body()).0;
    assert_eq!(export.matches("sculptor!457").count(), 1);
    let copy = state.insert("Copy".into(), export).unwrap();
    assert_eq!(state.get(copy).unwrap().body, "Before and after");
    assert_eq!(state.get(copy).unwrap().links.len(), 2);
    let doc = &mut state.documents[0];
    doc.links.clear();
    doc.save(state.db.as_ref().unwrap());
    drop(state);
    let state = State::load(path);
    assert!(state.get(copy).unwrap().links.is_empty());
    assert_eq!(state.get(id).unwrap().links.len(), 2);
}

#[test]
fn superseded_note_writes_cannot_replace_the_latest_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.sqlite3");
    let mut notes = State::load(path.clone());
    let id = notes.create().unwrap();
    notes.documents[0].body = "before".into();
    let stale = notes.documents[0].snapshot();
    notes.documents[0].body = "after".into();
    notes.documents[0].failed = true;
    assert!(notes.flush());
    let other = Connection::open(&path).unwrap();
    assert!(!stale.write(&other));
    assert_eq!(State::load(path).get(id).unwrap().body, "after");
}

impl State {
    pub(super) fn searchable(&self) -> impl Iterator<Item = (i64, String, &str)> {
        self.documents
            .iter()
            .map(|d| (d.id, d.name(), d.body.as_str()))
    }
}
