use super::*;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Live {
    pub confirm: Option<Action>,
    files: Vec<Change>,
    pub(super) error: Option<&'static str>,
    pub(super) loaded: bool,
}
impl Live {
    pub(super) fn file_count(&self) -> usize {
        self.files.len()
    }
    pub(super) fn local_message(&self) -> String {
        let Some(first) = self.files.first() else {
            return String::new();
        };
        let verb = |file: &Change| match file.status {
            "A" => "Add",
            "D" => "Remove",
            _ => "Update",
        };
        let name = first.name.replace(['\r', '\n'], " ");
        if self.files.len() == 1 {
            return format!("{} {name}", verb(first));
        }
        let mut msg = format!("Update {} files", self.files.len());
        msg.push('\n');
        for file in self.files.iter().take(8) {
            msg.push_str(&format!(
                "\n- {} {} (+{}, -{})",
                verb(file),
                file.name.replace(['\r', '\n'], " "),
                file.added,
                file.removed
            ));
        }
        msg
    }
}
#[derive(PartialEq)]
struct Change {
    name: String,
    status: &'static str,
    added: usize,
    removed: usize,
    lines: Vec<String>,
    truncated: bool,
}
fn parse(names: &str, patch: &str) -> Result<Vec<Change>> {
    let names = names.split_terminator('\0').collect::<Vec<_>>();
    let mut files = Vec::<Change>::new();
    let mut hunk = false;
    let mut budget = 2_000_000usize;
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            let name = *names
                .get(files.len())
                .ok_or("Worktree changed during preview.")?;
            files.push(Change {
                name: name.into(),
                status: "M",
                added: 0,
                removed: 0,
                lines: Vec::new(),
                truncated: false,
            });
            hunk = false;
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if line.starts_with("@@ ") {
            hunk = true;
        }
        if !hunk {
            if line.starts_with("new file mode") {
                file.status = "A";
            }
            if line.starts_with("deleted file mode") {
                file.status = "D";
            }
            if !line.starts_with("Binary files ")
                && !line.starts_with("old mode ")
                && !line.starts_with("new mode ")
            {
                continue;
            }
        } else if line.starts_with('+') {
            file.added += 1;
        } else if line.starts_with('-') {
            file.removed += 1;
        }
        if file.lines.len() < 2_000 && budget > 0 {
            let end = line.floor_char_boundary(line.len().min(1600));
            let mut shown = line[..end].to_owned();
            if end < line.len() {
                shown.push('…');
                file.truncated = true;
            }
            budget = budget.saturating_sub(shown.len() + 1);
            file.lines.push(shown);
        } else {
            file.truncated = true;
        }
    }
    if files.len() != names.len() {
        return Err("Worktree changed during preview.");
    }
    Ok(files)
}
impl Change {
    fn counts(&self) -> Div {
        row()
            .flex_none()
            .gap(px(6.))
            .child(label(format!("+{}", self.added), GREEN, 12.))
            .child(label(format!("−{}", self.removed), RED, 12.))
    }
    fn title(&self) -> Div {
        row()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .child(
                label(
                    self.status,
                    match self.status {
                        "A" => GREEN,
                        "D" => RED,
                        _ => GOLD,
                    },
                    12.,
                )
                .w(px(12.)),
            )
            .child(
                label(self.name.clone(), FG, 13.)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            )
            .child(self.counts())
    }
    fn review_file(&self) -> V {
        let mut patch = self.lines.join("\n");
        if self.truncated {
            patch.push_str("\n… Preview shortened. Review the full file in the editor.");
        }
        json!({"filename":self.name,"status":match self.status{"A"=>"added","D"=>"removed",_=>"modified"},
            "additions":self.added,"deletions":self.removed,"patch":patch,"truncated":self.truncated})
    }
}
impl Board {
    // Refresh a background agent once when it stops. Only the visible worktree needs a watcher.
    pub(super) fn refresh_background_tree(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.tabs.thread_id() == Some(id) {
            return;
        }
        let Some(t) = self.chat.get(id) else { return };
        let Some(tree) = t
            .tree
            .clone()
            .filter(|tree| self.chat.store.projects.contains(&tree.project))
        else {
            return;
        };
        let generation = t.generation;
        let task = cx.background_spawn(async move {
            let (names, patch) = tree.live_patch()?;
            parse(&names, &patch).map(|files| (files, patch))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.tabs.thread_id() == Some(id) {
                    return;
                }
                let Some(t) = b.chat.get_mut(id) else { return };
                if t.generation != generation || t.busy || t.tree.is_none() {
                    return;
                }
                match result {
                    Ok((files, patch)) => {
                        if patch != t.diff
                            && !matches!(t.commit_state, changes::CommitState::Edited)
                        {
                            t.reset_commit_message();
                        }
                        t.live.files = files;
                        t.live.loaded = true;
                        t.live.error = None;
                        t.live.confirm = None;
                        t.diff = patch;
                    }
                    Err(e) => t.live.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn sync_worktree(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self
            .tabs
            .thread_id()
            .and_then(|id| self.chat.get(id))
            .filter(|t| {
                t.tree
                    .as_ref()
                    .is_some_and(|tree| self.chat.store.projects.contains(&tree.project))
            })
        else {
            self.chat.watch = None;
            return;
        };
        let (id, generation, running) = (t.id, t.generation, t.cancel.is_some());
        let page = self.tabs.current().unwrap().id;
        if self
            .chat
            .watch
            .as_ref()
            .is_some_and(|(i, g, r, _)| (*i, *g, *r) == (id, page, running))
        {
            return;
        }
        let tree = t.tree.clone().unwrap();
        let executor = cx.background_executor().clone();
        let task = cx.spawn(async move |this, cx| {
            let mut previous = None;
            loop {
                let current = tree.clone();
                let result = executor
                    .spawn(async move {
                        let stamp = current.fingerprint()?;
                        if Some(stamp) == previous {
                            return Ok(None);
                        }
                        let (names, patch) = current.live_patch()?;
                        parse(&names, &patch).map(|changes| Some((stamp, changes, patch)))
                    })
                    .await;
                let Ok(Some(running)) = this.update(cx, |b, cx| {
                    let thread = b.chat.get_mut(id)?;
                    if thread.generation != generation || thread.tree.is_none() {
                        return None;
                    }

                    match result {
                        Ok(Some((stamp, files, patch))) => {
                            previous = Some(stamp);
                            if thread.diff != patch {
                                thread.live.confirm = None;
                                if patch.is_empty()
                                    || !matches!(thread.commit_state, changes::CommitState::Edited)
                                {
                                    thread.reset_commit_message();
                                }
                            }
                            thread.diff = patch;
                            let live = &mut thread.live;
                            live.files = files;
                            live.loaded = true;
                            live.error = None;
                            if b.tabs.changes_id() == Some(id) {
                                b.populate_changes(None);
                                b.suggest_commit(cx);
                            }
                            cx.notify();
                        }
                        Err(e) => {
                            previous = None;
                            let live = &mut thread.live;
                            if live.error != Some(e) {
                                live.error = Some(e);
                                cx.notify();
                            }
                        }
                        Ok(None) => {}
                    }
                    Some(b.chat.get(id)?.busy)
                }) else {
                    break;
                };
                executor
                    .timer(Duration::from_millis(if running { 750 } else { 3000 }))
                    .await;
            }
        });
        self.chat.watch = Some((id, page, running, task));
    }
    pub(crate) fn chat_header(&self, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        if t.id == 0 {
            return div();
        }
        let mut controls = row().flex_wrap().gap(px(5.));
        if let Some(tree) = &t.tree {
            controls = controls.child(
                row()
                    .gap(px(5.))
                    .id("tree-name")
                    .child(icon("branch", MUTED).size(px(14.)))
                    .child(
                        label(tree.branch.clone(), MUTED, 12.)
                            .max_w(px(if self.compact { 150. } else { 300. }))
                            .truncate(),
                    )
                    .side_tip("tree-name", self, cx, || {
                        tips::Popup::Command(format!(
                            "{} → {}\n{}",
                            tree.branch,
                            tree.base,
                            tree.path.display()
                        ))
                    }),
            );
            let label =
                if !self.chat.store.projects.contains(&tree.project) || t.live.error.is_some() {
                    "Changes !".into()
                } else if t.live.loaded {
                    format!("Changes ({})", t.live.files.len())
                } else {
                    "Changes …".into()
                };
            controls = controls.child(self.tree_popup("tree-files", label, "review-tab", cx));
            if let Some(editor) = self
                .chat
                .editors
                .iter()
                .find(|e| e.name == self.chat.store.editor)
                .or_else(|| self.chat.editors.first())
                .cloned()
            {
                let name = editor.name;
                controls = controls.child(
                    row()
                        .gap(px(1.))
                        .child(
                            ghost()
                                .size(px(30.))
                                .px_0()
                                .id("tree-editor")
                                .child(editor.icon())
                                .side_tip("tree-editor", self, cx, || {
                                    tooltip_label(format!("Open in {name}"), FG)
                                })
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.open_tree_editor(editor.clone(), cx)
                                })),
                        )
                        .when(self.chat.editors.len() > 1, |el| {
                            el.child(self.tree_popup("tree-editors", String::new(), "", cx))
                        }),
                );
            } else {
                let folder = tree.path.clone();
                controls = controls.child(
                    ghost()
                        .id("tree-folder")
                        .child("Open folder")
                        .on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&folder))),
                );
            }
        }
        col()
            .flex_none()
            .px(px(22.))
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .gap(px(6.))
                    .flex_wrap()
                    .child(
                        row()
                            .min_w(px(120.))
                            .flex_1()
                            .gap(px(6.))
                            .child(icon("discussion", self.accent.light))
                            .child(
                                label(t.title.clone(), FG, 16.)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .min_w_0()
                                    .truncate(),
                            )
                            .when(!t.busy, |el| {
                                el.child(self.chat_icon("rename", "pencil", "Rename chat", cx))
                            }),
                    )
                    .child(controls)
                    .when(!t.busy, |el| {
                        el.child(self.chat_icon("delete", "trash", "Delete chat", cx))
                    }),
            )
    }
    fn tree_popup(
        &self,
        key: &'static str,
        title: String,
        glyph: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.conversation();
        let open = t.menu == key;
        let button = ghost()
            .px(px(6.))
            .gap(px(5.))
            .id(key)
            .when(!glyph.is_empty(), |el| {
                el.child(icon(glyph, MUTED).size(px(14.))).child(title)
            })
            .child(motion::dropdown(open))
            .when(open, |el| el.bg(rgb(ACTIVE)))
            .on_click(cx.listener(move |b, _, _, cx| {
                if b.just_closed(key) {
                    return;
                }
                b.chat_mut().menu = if open { "" } else { key };
                cx.notify()
            }));
        let field = col().flex_none().child(button);
        if !open {
            return field;
        }
        let tree = t.tree.as_ref().unwrap();
        let mut popup = select_list("tree-menu", if key == "tree-editors" { 210. } else { 370. });
        match key {
            "tree-editors" => {
                for (i, editor) in self.chat.editors.iter().cloned().enumerate() {
                    popup = popup.child(
                        select_option(("launch", i), false)
                            .child(editor.icon())
                            .child(editor.name)
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.open_tree_editor(editor.clone(), cx)
                            })),
                    );
                }
            }
            _ => {
                let mut files = col()
                    .id("worktree-files")
                    .max_h(px(268.))
                    .overflow_y_scroll();
                if !self.chat.store.projects.contains(&tree.project) {
                    files = files
                        .child(label("Reconnect this project in Settings.", MUTED, 13.).p(px(8.)));
                } else if let Some(e) = t.live.error {
                    files = files.child(label(e, RED, 12.).whitespace_normal().p(px(8.)));
                } else if t.live.files.is_empty() {
                    files = files.child(
                        label(
                            if t.live.loaded {
                                "No uncommitted changes"
                            } else {
                                "Reading worktree…"
                            },
                            MUTED,
                            13.,
                        )
                        .p(px(8.)),
                    );
                } else {
                    for (i, file) in t.live.files.iter().enumerate() {
                        let name = file.name.clone();
                        files = files.child(
                            select_option(("changed", i), false)
                                .child(file.title())
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.open_changes(Some(&name), cx);
                                })),
                        );
                    }
                }
                popup = popup.child(files);
                popup = popup.child(self.manage_changes(cx));
            }
        }
        field.child(floating(popup.on_mouse_down_out(cx.listener(
            move |b, _, _, cx| {
                if b.conversation().menu == key {
                    b.chat_mut().menu = "";
                    b.note_closed(key.into());
                    cx.notify();
                }
            },
        ))))
    }
    fn manage_changes(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        select_option("manage-changes", false)
            .child(icon("branch", MUTED))
            .child("Review & manage changes")
            .on_click(cx.listener(|b, _, _, cx| {
                b.open_changes(None, cx);
            }))
    }
    fn open_changes(&mut self, file: Option<&str>, cx: &mut Context<Self>) {
        let t = self.chat_mut();
        let Some(tree) = t.tree.as_ref() else { return };
        t.menu = "";
        let (id, name) = (t.id, tree.project.name.clone());
        self.tabs.changes(id, name);
        self.populate_changes(file);
        cx.notify();
    }
    pub(super) fn populate_changes(&mut self, focus: Option<&str>) {
        let Some(t) = self.tabs.changes_id().and_then(|id| self.chat.get(id)) else {
            return;
        };
        let files = t.live.files.iter().map(Change::review_file).collect();
        let state = self.tabs.review_mut();
        let before = state
            .files
            .get(state.file)
            .map(|f| text(f, "filename").to_owned());
        state.set_files(files);
        let target = focus.or(before.as_deref());
        let index = state
            .files
            .iter()
            .position(|f| Some(text(f, "filename")) == target)
            .unwrap_or_default();
        if focus.is_some()
            || state.files.get(index).map(|f| text(f, "filename")) != before.as_deref()
        {
            state.diff_scroll = Default::default();
        }
        state.file = index;
        if focus.is_some() || !state.loaded {
            state.reveal_file();
        }
        state.loaded = true;
    }
}
#[test]
fn diff_groups_files_and_counts_only_hunks() {
    let files=parse("some file.rs\0new.txt\0","diff --git a/some file.rs b/some file.rs\n--- a/some file.rs\n+++ b/some file.rs\n@@ -1 +1 @@\n-before\n+after\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n@@ -0,0 +1 @@\n+new").unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!((files[0].added, files[0].removed), (1, 1));
    assert_eq!(files[1].status, "A");
    let live = Live {
        files,
        ..Default::default()
    };
    assert!(live.local_message().contains("Add new.txt (+1, -0)"));
}
