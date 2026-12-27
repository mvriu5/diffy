use super::*;
use projects::{git, git_index};
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Snapshot {
    oid: String,
    head: String,
    turn: usize,
    label: String,
    #[serde(default)]
    automatic: bool,
    #[serde(default)]
    tracked_only: bool,
}
pub(super) struct FileList {
    index: usize,
    current: String,
    paths: Vec<String>,
}
#[derive(Clone, Copy)]
enum Action {
    Save,
    Diff,
    FileDiff(usize),
    Restore,
    Fork,
}

pub(super) fn capture(tree: &Tree, turn: usize) -> Result<Snapshot> {
    capture_mode(tree, turn, false)
}

const AUTO_LIMIT: usize = 10;

fn private_path(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.split('/').any(|part| {
        part.starts_with(".env")
            || matches!(
                part,
                ".ssh"
                    | ".aws"
                    | ".npmrc"
                    | ".netrc"
                    | ".pypirc"
                    | ".gnupg"
                    | "id_rsa"
                    | "id_ed25519"
            )
    }) || ["secret", "credential", "password", "token", "private_key"]
        .iter()
        .any(|s| p.contains(s))
        || [".pem", ".key", ".p12", ".pfx", ".jks", ".keystore"]
            .iter()
            .any(|s| p.ends_with(s))
}

// Only read modified paths already in HEAD. Explicit pathspecs keep the scope
// fixed if other tools create or edit files between the scan and git add.
fn stage_tracked(dir: &Path, index: &Path) -> Result<()> {
    let files = git_index(
        dir,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "-z",
            "HEAD",
            "--",
        ],
        Some(index),
    )?;
    if files.is_empty() {
        return Ok(());
    }
    let large = "Automatic checkpoint skipped · too many changes or over 8 MiB.";
    let mut budget = 8 * 1024 * 1024u64;
    let mut args = vec!["--literal-pathspecs", "add", "-u", "--"];
    if files.len() > 16_000 {
        return Err(large);
    }
    for name in files.split_terminator('\0') {
        if private_path(name) || name.contains('\u{fffd}') {
            return Err("Automatic checkpoint skipped · potentially sensitive file.");
        }
        match std::fs::symlink_metadata(dir.join(name)) {
            Ok(info) if info.is_file() => {
                budget = budget.checked_sub(info.len()).ok_or(large)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err("Automatic checkpoint skipped · unsupported path."),
        }
        args.push(name);
    }
    git_index(dir, &args, Some(index))?;
    Ok(())
}

pub(super) fn automatic(tree: &Tree, turn: usize) -> Result<Snapshot> {
    capture_mode(tree, turn, true)
}

fn capture_mode(tree: &Tree, turn: usize, automatic: bool) -> Result<Snapshot> {
    let existing = tree.verify()?;
    if tree.merging() || !git(&tree.path, &["ls-files", "-u"])?.is_empty() {
        return Err("Finish the merge first.");
    }
    let temp = tempfile::tempdir().map_err(|_| "Cannot create a temporary index.")?;
    let index = temp.path().join("capture");
    let head = tree.head()?;
    projects::head_index(&tree.path, &existing, &index)?;
    if automatic {
        stage_tracked(&tree.path, &index)?;
    } else {
        git_index(&tree.path, &["add", "-A", "--", "."], Some(&index))?;
    }
    let oid = git_index(&tree.path, &["write-tree"], Some(&index))?;
    if tree.head()? != head {
        return Err("HEAD changed while saving the checkpoint.");
    }
    let label = format!(
        "{} · {} · {}",
        if automatic {
            format!("Auto · before message {}", turn + 1)
        } else {
            format!("Turn {turn}")
        },
        &oid[..8],
        jiff::Zoned::now().strftime("%d %b %H:%M")
    );
    Ok(Snapshot {
        oid,
        head,
        turn,
        label,
        automatic,
        tracked_only: automatic,
    })
}
impl Thread {
    pub(super) fn record_checkpoint(&mut self, result: Result<Snapshot>) {
        self.tools.confirm = None;
        self.tools.checkpoint_diff = None;
        self.tools.restore_file = None;
        self.tools.report.clear();
        let snapshot = match result {
            Ok(s) => s,
            Err(e) => {
                self.tools.report = e.into();
                return;
            }
        };
        // Auto snapshots are temporary Git objects with no permanent refs.
        // A manual Save or pre-restore backup is retained independently.
        self.checkpoints.push(snapshot);
        if self.checkpoints.iter().filter(|s| s.automatic).count() > AUTO_LIMIT
            && let Some(i) = self.checkpoints.iter().position(|s| s.automatic)
        {
            self.checkpoints.remove(i);
        }
    }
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
    restore_path(tree, old, target, None)
}
pub(super) fn restore_path(
    tree: &Tree,
    old: &Snapshot,
    target: &Snapshot,
    file: Option<&str>,
) -> Result<()> {
    if !old.valid()
        || !target.valid()
        || tree.head()? != old.head
        || (target.tracked_only && old.head != target.head)
    {
        return Err("Checkpoint does not match this HEAD. Fork it instead.");
    }
    if old.oid == target.oid {
        return Ok(());
    }
    // Apply a binary patch against the captured files. Git rejects conflicting
    // edits and newly occupied paths. Neither operation touches the real index.
    let dir = tempfile::tempdir().map_err(|_| "Cannot prepare restore.")?;
    let patch = dir.path().join("changes.patch");
    let output = std::fs::File::create(&patch).map_err(|_| "Cannot write patch.")?;
    if let Some(path) = file {
        let paths = git(
            &tree.path,
            &[
                "--literal-pathspecs",
                "diff",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--name-only",
                "-z",
                &old.oid,
                &target.oid,
                "--",
                path,
            ],
        )?;
        if paths != format!("{path}\0") {
            return Err("The selected path is not a single changed file.");
        }
    }
    let status = projects::prepare(std::process::Command::new("git"), &tree.path, None)
        .args([
            "--literal-pathspecs",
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
        .args(file)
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
        let previous = t.tools.checkpoint_diff.take().filter(|f| f.index == i);
        let file = t.tools.restore_file.take();
        if matches!(action, Action::Restore) && t.tools.confirm != Some(i) {
            return;
        }
        t.tools.saving = true;
        t.tools.report = "Checking worktree…".into();
        t.tools.confirm = None;
        let task = cx.background_spawn(async move {
            let mut saved = None;
            let mut fork = None;
            let mut diff = None;
            let result = (|| -> Result<String> {
                if matches!(action, Action::Save) {
                    let now = capture(&tree, turn)?;
                    now.keep(&tree)?;
                    saved = Some(now);
                    return Ok("Checkpoint saved locally.".into());
                }
                let goal = target.ok_or("Missing checkpoint.")?;
                tree.check()?;
                git(
                    &tree.path,
                    &["cat-file", "-e", &format!("{}^{{tree}}", goal.oid)],
                )
                .map_err(|_| "Checkpoint is no longer available in Git.")?;
                match action {
                    Action::Diff | Action::FileDiff(_) => {
                        let now = capture_mode(&tree, turn, goal.tracked_only)?;
                        let paths = git(
                            &tree.path,
                            &[
                                "diff",
                                "--no-ext-diff",
                                "--no-textconv",
                                "--no-renames",
                                "--name-only",
                                "-z",
                                &now.oid,
                                &goal.oid,
                                "--",
                            ],
                        )?;
                        if paths.is_empty() {
                            return Ok("No differences.".into());
                        }
                        let mut args = vec![
                            "--literal-pathspecs",
                            "diff",
                            "--no-ext-diff",
                            "--no-textconv",
                            "--no-renames",
                            "--stat",
                            "-p",
                            &now.oid,
                            &goal.oid,
                            "--",
                        ];
                        if let Action::FileDiff(index) = action {
                            let selected = previous
                                .as_ref()
                                .and_then(|f| f.paths.get(index))
                                .ok_or("Refresh the checkpoint diff.")?;
                            args.push(selected);
                        }
                        diff = Some(FileList {
                            index: i,
                            current: now.oid.clone(),
                            paths: paths
                                .split_terminator('\0')
                                .filter(|s| !s.contains('\u{fffd}'))
                                .take(200)
                                .map(str::to_owned)
                                .collect(),
                        });
                        let d = git(&tree.path, &args)?;
                        let mut excerpt: String = d.chars().take(24000).collect();
                        if excerpt.len() < d.len() {
                            excerpt.push_str("\n[Diff shortened]");
                        }
                        Ok(excerpt)
                    }
                    Action::Restore => {
                        let mut now = capture_mode(&tree, turn, goal.tracked_only)?;
                        if previous.as_ref().is_some_and(|f| f.current != now.oid)
                            || (file.is_some() && previous.is_none())
                        {
                            return Err("Worktree changed. Review the diff again.");
                        }
                        if goal.tracked_only && now.head != goal.head {
                            return Err("HEAD changed. Fork the checkpoint instead.");
                        }
                        if now.oid == goal.oid {
                            return Ok("No differences.".into());
                        }
                        now.automatic = false;
                        now.label = format!("Backup · turn {turn} · {}", &now.oid[..8]);
                        now.keep(&tree)?;
                        saved = Some(now.clone());
                        restore_path(&tree, &now, &goal, file.as_deref())?;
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
            (result, saved, fork, diff)
        });
        cx.spawn(async move |this, cx| {
            let (result, saved, fork, diff) = task.await;
            let _ = this.update(cx, |b, cx| {
                let Some(t) = b.chat.get_mut(id) else { return };
                t.tools.saving = false;
                if matches!(action, Action::Restore) && result.is_ok() && saved.is_some() {
                    t.native_session = None;
                    t.review_threads.clear();
                    t.live.confirm = None;
                    t.diff.clear();
                    t.passed_tests = false;
                    b.chat.watch = None;
                }
                let t = b.chat.get_mut(id).unwrap();
                t.tools.checkpoint_diff = diff;
                t.tools.report = result.unwrap_or_else(String::from);
                if let Some(s) = saved {
                    t.checkpoints.push(s)
                }
                if let Some((tree, turn)) = fork {
                    let mut thread = b.chat.fork_snapshot(id, turn);
                    thread.title =
                        title(&format!("Checkpoint · {}", b.chat.get(id).unwrap().title));
                    thread.project = Some(tree.project.clone());
                    thread.tree = Some(tree);
                    thread.target_pr.clear();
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
        if let Some(i) = t.tools.confirm
            && let Some(s) = t.checkpoints.get(i)
        {
            let scope = t.tools.restore_file.clone().unwrap_or_else(|| {
                if s.tracked_only {
                    "tracked files".into()
                } else {
                    "all non-ignored files".into()
                }
            });
            return col()
                .child(
                    label(
                        format!(
                            "Restore {scope} from {} after saving a Git backup?",
                            s.label
                        ),
                        GOLD,
                        12.,
                    )
                    .whitespace_normal(),
                )
                .child(
                    row()
                        .child(button("Restore").id("restore-yes").on_click(
                            cx.listener(move |b, _, _, cx| b.checkpoint(Action::Restore, i, cx)),
                        ))
                        .child(button("Cancel").id("restore-no").on_click(cx.listener(
                            |b, _, _, cx| {
                                let t = b.chat_mut();
                                t.tools.confirm = None;
                                t.tools.restore_file = None;
                                cx.notify()
                            },
                        ))),
                );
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
        if let Some(files) = &t.tools.checkpoint_diff {
            let i = files.index;
            list = list.child(label(
                "Select a file to inspect its patch · first 200 paths",
                MUTED,
                12.,
            ));
            for (j, path) in files.paths.iter().enumerate() {
                let file = path.clone();
                list = list.child(
                    row()
                        .gap(px(4.))
                        .child(
                            ghost()
                                .id(("checkpoint-file", j))
                                .flex_1()
                                .min_w_0()
                                .justify_start()
                                .child(label(path.clone(), FG, 12.).truncate())
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.checkpoint(Action::FileDiff(j), i, cx)
                                })),
                        )
                        .child(
                            ghost()
                                .id(("restore-file", j))
                                .child("Restore file")
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    let t = b.chat_mut();
                                    t.tools.restore_file = Some(file.clone());
                                    t.tools.confirm = Some(i);
                                    cx.notify();
                                })),
                        ),
                );
            }
        }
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
                                let t = b.chat_mut();
                                t.tools.restore_file = None;
                                t.tools.confirm = Some(i);
                                cx.notify()
                            } else {
                                b.checkpoint(action, i, cx)
                            }
                        })),
                )
            }
            list = list.child(r);
        }
        div().child(list)
    }
}

#[test]
fn automatic_history_is_bounded_and_preserves_explicit_saves() {
    let mut chat = Thread::default();
    for turn in 0..=AUTO_LIMIT + 3 {
        chat.record_checkpoint(Ok(Snapshot {
            turn,
            oid: "a".repeat(40),
            head: "b".repeat(40),
            label: String::new(),
            automatic: turn != 1,
            tracked_only: turn != 1,
        }));
    }
    assert_eq!(chat.checkpoints.len(), AUTO_LIMIT + 1);
    assert_eq!(chat.checkpoints[0].turn, 1);
    assert_eq!(chat.checkpoints[1].turn, 4);
    for name in [
        "src/.env.local",
        "secrets.json",
        "deploy/private.KEY",
        ".aws/config",
    ] {
        assert!(private_path(name));
    }
    assert!(!private_path("src/lib.rs"));
}
