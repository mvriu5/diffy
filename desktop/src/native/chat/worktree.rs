use super::*;
pub(super) type Watch = (u64, usize, u64, bool, gpui::Task<()>);
use std::time::Duration;

#[derive(Default)]
pub(super) struct Live {
    pub head: String,
    pub(super) suggested_target: Option<String>,
    pub confirm: Option<Action>,
    files: Vec<Change>,
    pub(super) error: Option<&'static str>,
    pub(super) loaded: bool,
}
impl Live {
    pub(super) fn summary(&self) -> (usize, usize) {
        self.files
            .iter()
            .fold((0, 0), |(a, b), f| (a + f.added, b + f.removed))
    }
    pub(super) fn current_file(
        &self,
        details: &std::collections::BTreeMap<usize, String>,
    ) -> Option<(&str, usize, usize)> {
        details
            .values()
            .rev()
            .take(12)
            .find_map(|detail| {
                self.files
                    .iter()
                    .filter(|f| detail.contains(&f.name))
                    .max_by_key(|f| f.name.len())
            })
            .or_else(|| self.files.last())
            .map(|f| (f.name.as_str(), f.added, f.removed))
    }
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
        let path = std::path::Path::new(&first.name);
        let area = path
            .ancestors()
            .skip(1)
            .find(|dir| {
                self.files
                    .iter()
                    .all(|file| std::path::Path::new(&file.name).starts_with(dir))
            })
            .and_then(|dir| dir.file_name())
            .or_else(|| path.file_stem().filter(|_| self.files.len() == 1))
            .and_then(|name| name.to_str())
            .unwrap_or("repo");
        let scope = area
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_ascii_lowercase();
        let scope = if scope.is_empty() { "repo" } else { &scope };
        // File status alone cannot establish whether a change fixes a bug.
        let kind = if self.files.iter().any(|file| file.status == "A") {
            "feat"
        } else {
            "fix"
        };
        let prefix = format!("{kind}({scope}):");
        if self.files.len() == 1 {
            let name = first.name.replace(['\r', '\n'], " ");
            return format!("{prefix} {} {name}", verb(first).to_ascii_lowercase());
        }
        let mut msg = format!("{prefix} update {} files", self.files.len());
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
pub(super) struct Change {
    name: String,
    status: &'static str,
    added: usize,
    removed: usize,
    lines: Vec<String>,
    columns: usize,
    truncated: bool,
    colors: review::PatchColors,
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
                columns: 0,
                truncated: false,
                colors: Default::default(),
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
            file.columns = file
                .columns
                .max(shown.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum());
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
pub(super) type Baseline = BTreeMap<String, Change>;

pub(super) fn baseline(tree: &Tree) -> Result<Baseline> {
    let (names, patch) = tree.live_patch()?;
    Ok(parse(&names, &patch)?
        .into_iter()
        .map(|file| (file.name.clone(), file))
        .collect())
}

// Keep a small, session-only excerpt per request. Never serialize patches into chat history.
pub(super) struct Preview {
    count: usize,
    files: Vec<Change>,
}

impl Thread {
    fn update_preview(&mut self, files: &[Change], final_snapshot: bool) {
        let Some(before) = &self.before_run else {
            return;
        };
        if let Some(turn) = self.turns.iter_mut().rev().find(|turn| turn.user) {
            turn.preview = Preview::capture(before, files).map(Arc::new);
        }
        // The watcher restarts with a fresh snapshot after completion, even for short runs.
        if final_snapshot {
            self.before_run = None;
        }
    }
}

impl Preview {
    fn capture(before: &Baseline, files: &[Change]) -> Option<Self> {
        let mut count = 0;
        let mut excerpts = vec![];
        for file in files {
            if before.get(&file.name) == Some(file) {
                continue;
            }
            count += 1;
            if excerpts.len() == 3 {
                continue;
            }
            // Skip lines already present in this file's diff at the start of the run.
            // Count duplicates separately so another identical addition still shows up.
            let mut existing = BTreeMap::new();
            if let Some(old) = before.get(&file.name) {
                for line in old.lines.iter().filter(|s| s.starts_with(['+', '-'])) {
                    *existing.entry(line).or_insert(0usize) += 1;
                }
            }
            let mut lines = vec![];
            let mut truncated = file.truncated;
            for line in file
                .lines
                .iter()
                .filter(|s| s.starts_with(['+', '-']))
                .filter(|line| {
                    if let Some(count) = existing.get_mut(*line)
                        && *count > 0
                    {
                        *count -= 1;
                        return false;
                    }
                    true
                })
                .take(6)
            {
                let end = line.floor_char_boundary(line.len().min(300));
                truncated |= end != line.len();
                lines.push(line[..end].to_owned());
            }
            excerpts.push(Change {
                name: file.name.clone(),
                status: file.status,
                added: file.added,
                removed: file.removed,
                columns: file.columns,
                truncated: truncated || lines.len() < file.added + file.removed,
                lines,
                colors: Default::default(),
            });
        }
        (count > 0).then_some(Self {
            count,
            files: excerpts,
        })
    }

    pub(super) fn render(&self, running: bool) -> Div {
        let title = if running {
            "Live changes"
        } else {
            "Worktree changes"
        };
        let mut panel = col()
            .min_w_0()
            .flex_none()
            .rounded(px(9.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(SURFACE))
            .child(
                row()
                    .gap(px(7.))
                    .when(running, |el| el.child(Refresh::loading(14.)))
                    .child(label(format!("{title} ({})", self.count), FG, 12.))
                    .px(px(10.))
                    .py(px(6.)),
            );
        for file in &self.files {
            panel = panel.child(
                row()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .px(px(10.))
                    .py(px(6.))
                    .child(file.title()),
            );
            for (i, line) in file.lines.iter().enumerate() {
                let color = if line.starts_with('+') { GREEN } else { RED };
                panel = panel.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(FG))
                        .child(file.colors.line(&file.name, &file.lines, i))
                        .font_family("Geist Mono")
                        .line_height(px(19.))
                        .px(px(10.))
                        .truncate()
                        .border_l_2()
                        .border_color(rgb(color))
                        .bg(tinted(color, 0x16)),
                );
            }
            if file.truncated {
                panel = panel.child(label("…", MUTED, 12.).px(px(10.)));
            }
        }
        if self.count > self.files.len() {
            panel = panel.child(
                label(
                    format!("+ {} more files", self.count - self.files.len()),
                    MUTED,
                    12.,
                )
                .p(px(8.)),
            );
        }
        panel
    }
}

#[test]
fn preview_excludes_existing_work_and_limits_long_diffs() {
    let patch = "diff --git a/a b/a\n@@ -0,0 +1 @@\n+old";
    let mut files = parse("a\0", patch).unwrap();
    let before = Baseline::from([("a".into(), files.pop().unwrap())]);
    let files = parse("a\0", patch).unwrap();
    assert!(Preview::capture(&before, &files).is_none());
    let updated = parse(
        "a ",
        &format!(
            "{patch}
+new
+old"
        ),
    )
    .unwrap();
    let preview = Preview::capture(&before, &updated).unwrap();
    assert_eq!(preview.files[0].lines, ["+new", "+old"]);
    let mut t = Thread {
        before_run: Some(Baseline::from([(
            "a".into(),
            files.into_iter().next().unwrap(),
        )])),
        turns: vec![Turn::request("Edit".into(), &[], &[])],
        ..Default::default()
    };
    t.update_preview(&updated, true);
    assert!(t.turns[0].preview.is_some());
    assert!(!serde_json::to_string(&t).unwrap().contains("+new"));
    assert!(t.before_run.is_none());
    let patch = format!(
        "{patch}\ndiff --git a/b b/b\n@@ -0,0 +1,8 @@\n{}",
        "+new\n".repeat(8)
    );
    let files = parse("a\0b\0", &patch).unwrap();
    let preview = Preview::capture(&before, &files).unwrap();
    assert_eq!(preview.count, 1);
    assert_eq!(preview.files[0].name, "b");
    assert_eq!(preview.files[0].lines.len(), 6);
    assert!(preview.files[0].truncated);
}

impl Change {
    fn visible_rows(&self, collapsed: &HashSet<String>) -> usize {
        if collapsed.contains(&self.name) {
            1
        } else {
            1 + self.lines.len() + usize::from(self.truncated)
        }
    }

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
                        t.update_preview(&files, true);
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
        self.watch_storage(cx);
        let active = self
            .tabs
            .current()
            .and_then(|p| Some((p.id, self.tabs.thread_id()?)));
        let adjacent = self
            .tabs
            .adjacent_thread()
            .filter(|(_, id)| Some(*id) != self.tabs.thread_id());
        self.watch_pane(active, false, cx);
        self.watch_pane(adjacent, true, cx);
    }
    fn watch_pane(&mut self, pane: Option<(usize, u64)>, secondary: bool, cx: &mut Context<Self>) {
        let Some((page, t)) = pane
            .and_then(|(page, id)| Some((page, self.chat.get(id)?)))
            .filter(|(_, t)| {
                t.tree
                    .as_ref()
                    .is_some_and(|tree| self.chat.store.projects.contains(&tree.project))
            })
        else {
            if secondary {
                self.chat.other_watch = None
            } else {
                self.chat.watch = None
            }
            return;
        };
        let (id, generation, running) = (t.id, t.generation, t.cancel.is_some());
        let watch = if secondary {
            &self.chat.other_watch
        } else {
            &self.chat.watch
        };
        if watch
            .as_ref()
            .is_some_and(|(i, p, g, r, _)| (*i, *p, *g, *r) == (id, page, generation, running))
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
                        let (stamp, head) = current.fingerprint()?;
                        if Some(stamp) == previous {
                            return Ok(None);
                        }
                        let (patch, target) = std::thread::scope(|s| {
                            let target = previous
                                .is_none()
                                .then(|| s.spawn(|| current.suggested_target()));
                            let patch = current.live_patch();
                            (patch, target.map(|t| t.join().unwrap_or_default()))
                        });
                        let (names, patch) = patch?;
                        parse(&names, &patch)
                            .map(|changes| Some((stamp, head, changes, patch, target)))
                    })
                    .await;
                let Ok(Some(running)) = this.update(cx, |b, cx| {
                    let thread = b.chat.get_mut(id)?;
                    if thread.generation != generation || thread.tree.is_none() {
                        return None;
                    }

                    match result {
                        Ok(Some((stamp, head, files, patch, target))) => {
                            if let Some(target) = target {
                                thread.live.suggested_target = target;
                            }
                            previous = Some(stamp);
                            if thread.live.head != head {
                                thread.live.head = head;
                                thread.live.confirm = None;
                            }
                            if thread.diff != patch {
                                thread.live.confirm = None;
                                if patch.is_empty()
                                    || !matches!(thread.commit_state, changes::CommitState::Edited)
                                {
                                    thread.reset_commit_message();
                                }
                            }
                            if running == thread.cancel.is_some() {
                                thread.update_preview(&files, !running);
                            }
                            thread.diff = patch;
                            let live = &mut thread.live;
                            live.files = files;
                            live.loaded = true;
                            live.error = None;
                            if let Some(page) = b.tabs.visible_changes(id) {
                                b.populate_change_page(page, id, None);
                            }
                            if b.tabs.changes_id() == Some(id) {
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
        let slot = if secondary {
            &mut self.chat.other_watch
        } else {
            &mut self.chat.watch
        };
        *slot = Some((id, page, generation, running, task));
    }
    pub(crate) fn chat_header(&self, cx: &mut Context<Self>) -> Div {
        let t = self.conversation();
        if t.id == 0 {
            return div();
        }
        let mut controls = row().flex_wrap().gap(px(5.));
        if let Some(tree) = &t.tree {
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
                            el.child(self.editor_popup(cx))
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
                    })
                    .child(self.inspector_toggle(cx)),
            )
    }
    pub(super) fn inspector_changes(&self, t: &Thread, cx: &mut Context<Self>) -> Div {
        let mut panel = col().flex_1().min_h_0().overflow_hidden();
        let message = if t.tree.is_none() {
            Some("File changes appear here when the agent works in a worktree.")
        } else if t
            .tree
            .as_ref()
            .is_some_and(|tree| !self.chat.store.projects.contains(&tree.project))
        {
            Some("Reconnect this project in Settings.")
        } else if let Some(e) = t.live.error {
            Some(e)
        } else if !t.live.loaded {
            Some("Reading worktree…")
        } else if t.live.files.is_empty() {
            Some("No uncommitted changes")
        } else {
            None
        };
        if let Some(message) = message {
            panel = panel.child(label(message, MUTED, 13.).whitespace_normal().p(px(16.)));
        } else {
            let id = t.id;
            let (mut count, mut added, mut removed) = (0, 0, 0);
            let mut offsets = Vec::with_capacity(t.live.files.len());
            let mut columns = 0;
            for file in &t.live.files {
                if !t.inspector.collapsed.contains(&file.name) {
                    columns = columns.max(file.columns);
                }
                offsets.push(count);
                count += file.visible_rows(&t.inspector.collapsed);
                added += file.added;
                removed += file.removed;
            }
            let all_closed = t
                .live
                .files
                .iter()
                .all(|file| t.inspector.collapsed.contains(&file.name));
            panel = panel.child(
                row()
                    .flex_none()
                    .p(px(10.))
                    .gap(px(6.))
                    .child(
                        ghost()
                            .id("fold-all-changes")
                            .px(px(5.))
                            .child(motion::chevron(!all_closed, MUTED))
                            .child(if all_closed {
                                "Expand all"
                            } else {
                                "Collapse all"
                            })
                            .on_click(cx.listener(move |b, _, _, cx| {
                                if let Some(thread) = b.chat.get_mut(id) {
                                    thread.inspector.collapsed.clear();
                                    if !all_closed {
                                        thread.inspector.collapsed.extend(
                                            thread.live.files.iter().map(|file| file.name.clone()),
                                        );
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        label(format!("{} files", offsets.len()), MUTED, 12.)
                            .min_w_0()
                            .truncate()
                            .flex_1(),
                    )
                    .child(label(format!("+{added}"), GREEN, 12.))
                    .child(label(format!("−{removed}"), RED, 12.)),
            );
            let list = gpui::uniform_list(
                ("side-diff", id),
                count,
                cx.processor(move |board, range: std::ops::Range<usize>, _, cx| {
                    let Some(thread) = board.chat.get(id) else {
                        return Vec::new();
                    };
                    range
                        .map(|index| {
                            let pos = offsets.partition_point(|start| *start <= index) - 1;
                            let base = row()
                                .h(px(24.))
                                .min_w_full()
                                .w(px(32. + columns as f32 * 7.3))
                                .px(px(10.));
                            let Some(file) = thread.live.files.get(pos) else {
                                return base.into_any_element();
                            };
                            let line = index - offsets[pos];
                            if line == 0 {
                                let name = file.name.clone();
                                let folded = thread.inspector.collapsed.contains(&name);
                                let path = name.clone();
                                return base
                                    .id(("inspect-file", pos))
                                    .child(
                                        ghost()
                                            .id(("fold-file", pos))
                                            .size(px(23.))
                                            .px_0()
                                            .mr(px(4.))
                                            .child(motion::chevron(!folded, FG))
                                            .on_click(cx.listener(move |b, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(thread) = b.chat.get_mut(id) {
                                                    let collapsed = &mut thread.inspector.collapsed;
                                                    if !collapsed.remove(&path) {
                                                        collapsed.insert(path.clone());
                                                    }
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(file.title())
                                    .child(icon("right", DIM))
                                    .bg(rgb(ACTIVE))
                                    .cursor_pointer()
                                    .hover(|el| el.bg(rgb(HOVER)))
                                    .on_middle(cx, {
                                        let name = name.clone();
                                        let thread_id = thread.id;
                                        move |b, _| b.background_changes(thread_id, Some(&name))
                                    })
                                    .on_click(cx.listener(move |b, _, _, cx| {
                                        b.open_changes(Some(&name), cx)
                                    }))
                                    .into_any_element();
                            }
                            let Some(text) = file.lines.get(line - 1) else {
                                return base
                                    .child(label("Preview shortened", GOLD, 12.))
                                    .into_any_element();
                            };
                            let bg = match text.as_bytes().first() {
                                Some(b'+') => 0x102114,
                                Some(b'-') => 0x231211,
                                Some(b'@') => 0x0f1723,
                                _ => BG,
                            };
                            base.bg(rgb(bg))
                                .font_family("Geist Mono")
                                .text_color(rgb(FG))
                                .text_size(px(12.))
                                .whitespace_nowrap()
                                .child(file.colors.line(&file.name, &file.lines, line - 1))
                                .into_any_element()
                        })
                        .collect()
                }),
            )
            .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
            .size_full();
            panel = panel.child(div().flex_1().min_h_0().child(list));
        }
        panel.when(t.tree.is_some(), |el| {
            el.child(
                div()
                    .mt_auto()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .p(px(8.))
                    .child(self.manage_changes(cx)),
            )
        })
    }

    fn editor_popup(&self, cx: &mut Context<Self>) -> Div {
        let key = "tree-editors";
        let t = self.conversation();
        let open = t.menu == key;
        let button = ghost()
            .px(px(6.))
            .gap(px(5.))
            .id(key)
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
        let mut popup = select_list("tree-menu", 210.);
        for (i, editor) in self.chat.editors.iter().cloned().enumerate() {
            popup = popup.child(
                select_option(("launch", i), false)
                    .child(editor.icon())
                    .child(editor.name)
                    .on_click(
                        cx.listener(move |b, _, _, cx| b.open_tree_editor(editor.clone(), cx)),
                    ),
            );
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
        primary(self.accent, button("Review & manage changes").w_full())
            .id("manage-changes")
            .on_middle(cx, {
                let id = self.conversation().id;
                move |b, _| b.background_changes(id, None)
            })
            .on_click(cx.listener(|b, _, _, cx| {
                b.open_changes(None, cx);
            }))
    }
    pub(super) fn background_changes(&mut self, id: u64, file: Option<&str>) {
        let Some(t) = self.chat.get(id) else { return };
        if let Some(tree) = &t.tree {
            self.background_change_page(t.id, tree.project.name.clone(), file);
        }
    }
    pub(super) fn background_change_page(&mut self, id: u64, name: String, file: Option<&str>) {
        if let Some(page) = self.tabs.background_changes(id, name) {
            self.populate_change_page(page, id, file);
        }
    }
    pub(super) fn open_changes(&mut self, file: Option<&str>, cx: &mut Context<Self>) {
        let t = self.chat_mut();
        let Some(tree) = t.tree.as_ref() else { return };
        t.menu = "";
        let (id, name) = (t.id, tree.project.name.clone());
        self.tabs.changes(id, name);
        self.populate_changes(file);
        cx.notify();
    }
    pub(super) fn populate_changes(&mut self, focus: Option<&str>) {
        if let Some(id) = self.tabs.changes_id()
            && let Some(page) = self.tabs.visible_changes(id)
        {
            self.populate_change_page(page, id, focus)
        }
    }
    fn populate_change_page(&mut self, page: usize, id: u64, focus: Option<&str>) {
        let Some(t) = self.chat.get(id) else { return };
        let files = t.live.files.iter().map(Change::review_file).collect();
        let Some(state) = self.tabs.review_by_id(page) else {
            return;
        };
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
fn collapsed_files_keep_the_header_when_the_diff_changes() {
    let mut files = parse("a.rs\0b.rs\0", "diff --git a/a.rs b/a.rs\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/b.rs b/b.rs\n@@ -0,0 +1 @@\n+added").unwrap();
    let closed = HashSet::from(["a.rs".to_string()]);
    files[0].truncated = true;
    assert_eq!(files[0].visible_rows(&closed), 1);
    assert_eq!(files[1].visible_rows(&closed), 3);
    files.swap(0, 1);
    files[1].lines.push("+more".into());
    assert_eq!(files[1].visible_rows(&closed), 1);
    assert_eq!(files[1].visible_rows(&HashSet::new()), 6);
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
    assert!(
        live.local_message()
            .starts_with("feat(repo): update 2 files\n\n")
    );
    assert!(live.local_message().contains("Add new.txt (+1, -0)"));
    let mut live = live;
    live.files.truncate(1);
    live.files[0].name = "src/Sign_In/form.rs".into();
    assert_eq!(
        live.local_message(),
        "fix(sign-in): update src/Sign_In/form.rs"
    );
}
