use super::*;
use projects::{git, git_index};
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Snapshot {
    oid: String,
    head: String,
    turn: usize,
    label: String,
}
#[derive(Clone, Copy)]
enum Action {
    Save,
    Diff,
    Restore,
    Fork,
}

pub(super) fn capture(tree: &Tree, turn: usize) -> Result<Snapshot> {
    let existing = tree.verify()?;
    if tree.merging() || !git(&tree.path, &["ls-files", "-u"])?.is_empty() {
        return Err("Finish the merge first.");
    }
    let temp = tempfile::tempdir().map_err(|_| "Cannot create a temporary index.")?;
    let index = temp.path().join("capture");
    projects::head_index(&tree.path, &existing, &index)?;
    git_index(&tree.path, &["add", "-A", "--", "."], Some(&index))?;
    let oid = git_index(&tree.path, &["write-tree"], Some(&index))?;
    let head = git(&tree.path, &["rev-parse", "HEAD"])?;
    let label = format!(
        "Turn {turn} · {} · {}",
        &oid[..8],
        jiff::Zoned::now().strftime("%d %b %H:%M")
    );
    Ok(Snapshot {
        oid,
        head,
        turn,
        label,
    })
}
impl Snapshot {
    fn keep(&self, tree: &Tree) -> Result<()> {
        git(
            &tree.path,
            &[
                "update-ref",
                &format!("refs/diffy/checkpoints/{}", self.oid),
                &self.oid,
            ],
        )?;
        Ok(())
    }
    fn valid(&self) -> bool {
        [&self.oid, &self.head]
            .iter()
            .all(|v| matches!(v.len(), 40 | 64) && v.bytes().all(|c| c.is_ascii_hexdigit()))
    }
}
pub(super) fn restore(tree: &Tree, old: &Snapshot, target: &Snapshot) -> Result<()> {
    if old.oid == target.oid {
        return Ok(());
    }
    // Apply a binary patch against the captured files. Git rejects conflicting
    // edits and newly occupied paths. Neither operation touches the real index.
    let dir = tempfile::tempdir().map_err(|_| "Cannot prepare restore.")?;
    let patch = dir.path().join("changes.patch");
    let output = std::fs::File::create(&patch).map_err(|_| "Cannot write patch.")?;
    let status = projects::prepare(std::process::Command::new("git"), &tree.path, None)
        .args([
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--binary",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &old.oid,
            &target.oid,
            "--",
        ])
        .stdout(output)
        .status()
        .map_err(|_| "Cannot generate patch.")?;
    if !status.success() {
        return Err("Cannot generate patch.");
    }
    let path = patch.to_str().ok_or("Invalid patch path.")?;
    git(
        &tree.path,
        &["apply", "--check", "--whitespace=nowarn", path],
    )?;
    git(&tree.path, &["apply", "--whitespace=nowarn", path])?;
    Ok(())
}
impl Board {
    fn checkpoint(&mut self, action: Action, i: usize, cx: &mut Context<Self>) {
        let t = self.chat_mut();
        if t.tools.saving || t.busy {
            return;
        }
        let Some(tree) = t.tree.clone() else { return };
        let id = t.id;
        let turn = t.turns.len();
        let target = t.checkpoints.get(i).cloned().filter(Snapshot::valid);
        t.tools.saving = true;
        t.tools.report = "Checking worktree…".into();
        t.tools.confirm = None;
        let task = cx.background_spawn(async move {
            let mut saved = None;
            let mut fork = None;
            let result = (|| -> Result<String> {
                let now = capture(&tree, turn)?;
                if matches!(action, Action::Save | Action::Restore) {
                    now.keep(&tree)?;
                    saved = Some(now.clone())
                }
                if matches!(action, Action::Save) {
                    return Ok("Checkpoint saved locally.".into());
                }
                let goal = target.ok_or("Missing checkpoint.")?;
                match action {
                    Action::Diff => {
                        let d = git(
                            &tree.path,
                            &[
                                "diff",
                                "--no-ext-diff",
                                "--no-textconv",
                                "--stat",
                                "-p",
                                &now.oid,
                                &goal.oid,
                                "--",
                            ],
                        )?;
                        Ok(if d.is_empty() {
                            "No differences.".into()
                        } else {
                            d.chars().take(24000).collect()
                        })
                    }
                    Action::Restore => {
                        restore(&tree, &now, &goal)?;
                        Ok("Restored files. Previous state saved as a checkpoint.".into())
                    }
                    Action::Fork => {
                        let name = format!(
                            "checkpoint-{}-{}",
                            id,
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_micros()
                        );
                        let path = dirs::data_local_dir()
                            .ok_or("Missing app directory.")?
                            .join("Diffy/worktrees")
                            .join(&name);
                        let next = tree.project.create_at(
                            path,
                            tree.base.clone(),
                            format!("codex/{name}"),
                            goal.head.clone(),
                        )?;
                        let initial = capture(&next, goal.turn)?;
                        restore(&next, &initial, &goal)?;
                        fork = Some((next, goal.turn));
                        Ok("Fork created.".into())
                    }
                    _ => unreachable!(),
                }
            })();
            (result, saved, fork)
        });
        cx.spawn(async move |this, cx| {
            let (result, saved, fork) = task.await;
            let _ = this.update(cx, |b, cx| {
                let Some(t) = b.chat.get_mut(id) else { return };
                t.tools.saving = false;
                t.tools.report = result.unwrap_or_else(String::from);
                if let Some(s) = saved {
                    t.checkpoints.push(s)
                }
                if let Some((tree, turn)) = fork {
                    let thread = Thread {
                        title: title(&format!("Checkpoint · {}", t.title)),
                        parent: Some(delegation::Parent { id, turn }),
                        project: Some(tree.project.clone()),
                        tree: Some(tree),
                        provider: t.provider.clone(),
                        model: t.model.clone(),
                        mode: t.mode,
                        ..Default::default()
                    };
                    b.start_thread(thread)
                }
                b.save_chat();
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn checkpoint_panel(&self, t: &Thread, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .id("checkpoint-list")
            .max_h(px(186.))
            .overflow_y_scroll()
            .gap(px(4.));
        if t.busy || t.tools.saving {
            return col().child(label(
                if t.busy {
                    "Wait for this run to finish."
                } else {
                    "Checking worktree…"
                },
                MUTED,
                12.,
            ));
        }
        list = list.child(
            row()
                .child(
                    button("Save checkpoint")
                        .id("snapshot")
                        .on_click(cx.listener(|b, _, _, cx| b.checkpoint(Action::Save, 0, cx))),
                )
                .child(label(
                    "Includes non-ignored new files · local Git storage",
                    MUTED,
                    12.,
                )),
        );
        if !t.tools.report.is_empty() {
            list = list.child(label(t.tools.report.clone(), FG, 12.).whitespace_normal())
        }
        for (i, s) in t.checkpoints.iter().enumerate().rev() {
            let mut r = row()
                .flex_wrap()
                .child(label(s.label.clone(), FG, 12.).flex_1());
            for (name, action) in [
                ("Diff", Action::Diff),
                ("Fork", Action::Fork),
                ("Restore", Action::Restore),
            ] {
                r = r.child(
                    ghost()
                        .id((name, i))
                        .child(label(name, MUTED, 12.))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            if matches!(action, Action::Restore) {
                                b.chat_mut().tools.confirm = Some(i);
                                cx.notify()
                            } else {
                                b.checkpoint(action, i, cx)
                            }
                        })),
                )
            }
            list = list.child(r);
            if t.tools.confirm == Some(i) {
                list = list.child(
                    row()
                        .flex_wrap()
                        .child(label(
                            "Replace worktree files after saving a backup?",
                            GOLD,
                            12.,
                        ))
                        .child(button("Restore files").id("restore-yes").on_click(
                            cx.listener(move |b, _, _, cx| b.checkpoint(Action::Restore, i, cx)),
                        ))
                        .child(button("Cancel").id("restore-no").on_click(cx.listener(
                            |b, _, _, cx| {
                                b.chat_mut().tools.confirm = None;
                                cx.notify()
                            },
                        ))),
                )
            }
        }
        div().child(list)
    }
}
