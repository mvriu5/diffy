use super::*;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub name: String,
    pub path: PathBuf,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tree {
    pub project: Project,
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<u64>,
    pub branch: String,
    pub base: String,
    pub start: String,
    #[serde(default)]
    pub merge: Option<PullTarget>,
    #[serde(default)]
    pub local_merge: Option<(String, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PullTarget {
    url: String,
    pub head: String,
    pub(super) base: String,
    pub repo: String,
    pub branch: String,
    pub pending: bool,
    #[serde(default, alias = "feedback")]
    head_only: bool,
}

impl PullTarget {
    pub fn load(api: &api::Backend, project: &Project, url: &str, head_only: bool) -> Result<Self> {
        let (repo, tail) = context::parse(url).ok_or("Invalid pull request.")?;
        if !repo.eq_ignore_ascii_case(&project.name) {
            return Err("Select the local repository that owns this pull request.");
        }
        let number = tail
            .strip_prefix("pull/")
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or("Invalid pull request number.")?;
        let pull = api.json(&format!("/repos/{repo}/pulls/{number}"), None)?;
        let source = text(&pull["head"]["repo"], "full_name");
        let branch = text(&pull["head"], "ref");
        let head = text(&pull["head"], "sha");
        let base = text(&pull["base"], "sha");
        if pull["state"] != "open"
            || !valid(source)
            || ![head, base]
                .iter()
                .all(|sha| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("The pull request is closed or its branches are unavailable.");
        }
        git(
            &project.path,
            &["check-ref-format", &format!("refs/heads/{branch}")],
        )?;
        Ok(Self {
            url: url.into(),
            head: head.into(),
            base: base.into(),
            repo: source.into(),
            branch: branch.into(),
            pending: !head_only,
            head_only,
        })
    }

    fn begin(&mut self, path: &Path) -> Result<()> {
        if self.head_only {
            return Ok(());
        }
        if git(path, &["rev-parse", "HEAD"])? != self.head {
            return Err("The worktree does not match the pull request head.");
        }
        self.pending = begin_merge(path, &self.base)?;
        Ok(())
    }
}

fn begin_merge(path: &Path, base: &str) -> Result<bool> {
    let result = git(
        path,
        &[
            "-c",
            "core.hooksPath=",
            "-c",
            "rerere.enabled=false",
            "merge",
            "--no-commit",
            "--no-ff",
            "--no-edit",
            base,
        ],
    );
    // An already integrated base creates no MERGE_HEAD and needs no merge commit.
    if result.is_ok() && git(path, &["merge-base", "--is-ancestor", base, "HEAD"]).is_ok() {
        return Ok(false);
    }
    // --no-commit leaves a valid merge open even when Git resolved everything.
    if git(path, &["rev-parse", "--verify", "MERGE_HEAD"])? != base
        || (result.is_err() && git(path, &["ls-files", "-u"])?.is_empty())
    {
        return Err("Could not prepare the conflicting merge.");
    }
    Ok(true)
}
pub fn valid(name: &str) -> bool {
    let parts = name.split('/').collect::<Vec<_>>();
    parts.len() == 2
        && parts.iter().all(|s| {
            !s.is_empty()
                && !matches!(*s, "." | "..")
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
}
fn remote(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/');
    let path = [
        "git@github.com:",
        "ssh://git@github.com/",
        "https://github.com/",
        "ssh://git@ssh.github.com:443/",
    ]
    .into_iter()
    .find_map(|p| raw.strip_prefix(p))?;
    let name = path.strip_suffix(".git").unwrap_or(path);
    valid(name).then(|| name.to_owned())
}
pub(super) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    git_index(dir, args, None)
}
pub(super) fn git_index(dir: &Path, args: &[&str], index: Option<&Path>) -> Result<String> {
    let out = prepare(Command::new(program(args)), dir, index)
        .args(args)
        .output()
        .map_err(|_| "Could not run Git. Check the folder and Git installation.")?;
    if !out.status.success() {
        return Err("Git operation failed. Check permissions, branch, remote and Git credentials.");
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}
/// Commands that never start hooks, filters or credential helpers.
const PLAIN: [&str; 8] = [
    "check-ref-format",
    "ls-files",
    "merge-base",
    "read-tree",
    "remote",
    "rev-parse",
    "show-ref",
    "symbolic-ref",
];

/// Git for Windows puts a launcher on the PATH that starts the real program as a second
/// process. Only plain commands skip it, because it also prepares the tools for filters.
#[cfg(windows)]
fn real_git() -> Option<&'static Path> {
    static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let path = std::env::var_os("PATH")?;
        let launcher = std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .find(|dir| dir.join("git.exe").is_file())?;
        if !launcher.file_name()?.eq_ignore_ascii_case("cmd") {
            return None;
        }
        ["mingw64", "clangarm64", "mingw32"]
            .iter()
            .map(|name| launcher.with_file_name(name).join("bin").join("git.exe"))
            .find(|path| path.is_file())
    })
    .as_deref()
}

fn program(args: &[&str]) -> &'static Path {
    #[cfg(windows)]
    if args.first().is_some_and(|name| PLAIN.contains(name))
        && let Some(path) = real_git()
    {
        return path;
    }
    #[cfg(not(windows))]
    let _ = (args, PLAIN);
    Path::new("git")
}

/// Copies a Git index with its time, which Git needs to notice files changed right after it.
fn copy_index(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::io::Read;
    // Time and contents must come from the same file, even if Git replaces it meanwhile.
    let mut source = std::fs::File::open(from)?;
    let modified = source.metadata()?.modified()?;
    let mut bytes = vec![];
    source.read_to_end(&mut bytes)?;
    std::fs::write(to, bytes)?;
    std::fs::File::options()
        .write(true)
        .open(to)?
        .set_modified(modified)
}

/// Prepares `index` with the files of HEAD. Starting from the existing index keeps what Git
/// knows about unchanged files. Without it, Git reads every file of the repository again.
pub(super) fn head_index(dir: &Path, existing: &Path, index: &Path) -> Result<()> {
    let probe = index.with_extension("probe");
    if copy_index(existing, index).is_ok() && copy_index(existing, &probe).is_ok() {
        let (flags, tree) = std::thread::scope(|s| {
            let flags = s.spawn(|| git_index(dir, &["ls-files", "-v", "-z"], Some(&probe)));
            let tree = git_index(dir, &["read-tree", "--reset", "HEAD"], Some(index));
            (flags.join().unwrap_or(Err("Git operation failed.")), tree)
        });
        // Files marked as unchanged or skipped would hide their edits from the preview.
        let complete = flags.is_ok_and(|list| {
            list.split_terminator('\0')
                .all(|entry| entry.starts_with(|c: char| c.is_ascii_uppercase() && c != 'S'))
        });
        if complete && tree.is_ok() {
            return Ok(());
        }
    }
    let _ = std::fs::remove_file(index);
    git_index(dir, &["read-tree", "HEAD"], Some(index)).map(|_| ())
}

fn git_command(dir: &Path, index: Option<&Path>) -> Command {
    prepare(Command::new("git"), dir, index)
}
pub(super) fn prepare(mut cmd: Command, dir: &Path, index: Option<&Path>) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            cmd.env_remove(k);
        }
    }
    if let Some(path) = index {
        cmd.env("GIT_INDEX_FILE", path);
    }
    cmd.current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "Never")
        .env("GIT_ALLOW_PROTOCOL", "https:ssh")
        .stdin(Stdio::null())
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "http.followRedirects=false",
            "-c",
            "push.followTags=false",
        ]);
    cmd
}

fn remote_ref(dir: &Path, branch: &str) -> Result<String> {
    let source = format!("refs/heads/{branch}");
    let dest = format!("refs/remotes/origin/{branch}");
    if branch.starts_with('-')
        || branch.eq_ignore_ascii_case("HEAD")
        || branch.len() > 255
        || git(dir, &["check-ref-format", &source]).is_err()
        || git(dir, &["symbolic-ref", "-q", &dest]).is_ok()
    {
        return Err("Expected a branch name like main, without origin/ or a refspec.");
    }
    Ok(dest)
}

fn fetch_command(dir: &Path, branch: &str) -> Result<Command> {
    let dest = remote_ref(dir, branch)?;
    let source = format!("refs/heads/{branch}");
    // Ignore configured mappings, pruning and tags. Never follow a symbolic destination.
    let mut cmd = git_command(dir, None);
    cmd.args([
        "-c",
        "core.hooksPath=",
        "fetch",
        "--no-write-fetch-head",
        "--no-tags",
        "--no-prune",
        "--no-recurse-submodules",
        "--no-auto-maintenance",
        "--refmap=",
        "origin",
        &format!("+{source}:{dest}"),
    ]);
    Ok(cmd)
}
fn fetch_tip(dir: &Path, branch: &str, cancel: &AtomicBool) -> Result<String> {
    let mut child = fetch_command(dir, branch)?
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Could not start Git fetch.")?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => {
                return Err("Fetch failed. Check the branch, connection and Git credentials.");
            }
            Ok(None) if !cancel.load(Ordering::Relaxed) && start.elapsed().as_secs() < 120 => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Fetch interrupted or timed out.");
            }
        }
    }
    let reference = format!("refs/remotes/origin/{branch}");
    git(
        dir,
        &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
    )
}

fn require_base(dir: &Path, base: &str, head: &str) -> Result<()> {
    git(dir, &["merge-base", "--is-ancestor", base, head])
        .map(|_| ())
        .map_err(|_| "The target branch changed. Ask the agent to merge the updated origin branch into this worktree and rerun checks before publishing.")
}

fn path_str(p: &Path) -> Result<&str> {
    p.to_str().ok_or("Unsupported folder name.")
}
pub fn inspect(dir: &Path) -> Result<Project> {
    if !dir.join(".git").exists() {
        return Err("Select the root of a Git repository.");
    }
    let name = remote(&git(dir, &["remote", "get-url", "origin"])?)
        .ok_or("Expected a GitHub origin (HTTPS or SSH).")?;
    Ok(Project {
        name,
        path: dir.to_owned(),
    })
}
impl Project {
    #[cfg(test)]
    fn local_pull(&self, target: PullTarget) -> Result<Tree> {
        self.check()?;
        if !target.head_only
            || !target.repo.eq_ignore_ascii_case(&self.name)
            || git(&self.path, &["symbolic-ref", "--short", "HEAD"])? != target.branch
        {
            return Err("Check out the pull request branch in the connected repository first.");
        }
        git(
            &self.path,
            &["merge-base", "--is-ancestor", &target.head, "HEAD"],
        )
        .map_err(|_| "Update the local branch to include the latest PR changes first.")?;
        Ok(Tree {
            issue: None,
            project: self.clone(),
            path: self.path.clone(),
            branch: target.branch.clone(),
            base: target.branch.clone(),
            start: target.head.clone(),
            merge: Some(target),
            local_merge: None,
        })
    }

    pub fn check(&self) -> Result<()> {
        if !inspect(&self.path)?.name.eq_ignore_ascii_case(&self.name) {
            return Err("Origin changed. Reconnect this repository in Settings.");
        }
        Ok(())
    }
    pub(super) fn create(
        &self,
        api: &api::Backend,
        id: u64,
        generation: u64,
        requested: &str,
        merge: Option<PullTarget>,
        issue: Option<&IssueBranch>,
    ) -> Result<Tree> {
        self.check()?;
        let (base, start) = if let Some(m) = &merge {
            git(
                &self.path,
                &[
                    "fetch",
                    "--no-tags",
                    "--no-write-fetch-head",
                    "--recurse-submodules=no",
                    "origin",
                    &m.head,
                    &m.base,
                ],
            )?;
            (m.branch.clone(), m.head.clone())
        } else if issue.is_some() {
            let base = if requested.is_empty() {
                let repo = api.json(&format!("/repos/{}", self.name), None)?;
                text(&repo, "default_branch").to_owned()
            } else {
                requested.to_owned()
            };
            let start = fetch_tip(&self.path, &base, &AtomicBool::new(false))?;
            (base, start)
        } else {
            self.local_start(requested, || {
                let repo = api.json(&format!("/repos/{}", self.name), None)?;
                Ok(text(&repo, "default_branch").to_owned())
            })?
        };
        let id = format!("{id}-{generation}");
        let issue = issue.filter(|_| merge.is_none());
        let branch = match issue {
            Some(issue) => self.available_branch(&issue.name)?,
            None => format!("codex/diffy-{id}"),
        };
        let path = dirs::data_local_dir()
            .ok_or("Missing application directory.")?
            .join("Diffy/worktrees")
            .join(&id);
        let mut tree = self.create_at(path, base, branch, start)?;
        tree.issue = issue.map(|i| i.number);
        if let Some(mut m) = merge {
            if let Err(e) = m.begin(&tree.path) {
                // Only discard the freshly created worktree before handing it to the agent.
                git(
                    &self.path,
                    &["worktree", "remove", "--force", path_str(&tree.path)?],
                )?;
                git(
                    &self.path,
                    &[
                        "update-ref",
                        "-d",
                        &format!("refs/heads/{}", tree.branch),
                        &tree.start,
                    ],
                )?;
                return Err(e);
            }
            tree.merge = Some(m);
        }
        Ok(tree)
    }
    fn available_branch(&self, name: &str) -> Result<String> {
        let refs = git(
            &self.path,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes/origin",
            ],
        )?;
        let taken: HashSet<_> = refs
            .lines()
            .filter_map(|line| {
                line.strip_prefix("refs/heads/")
                    .or_else(|| line.strip_prefix("refs/remotes/origin/"))
            })
            .map(str::to_ascii_lowercase)
            .collect();
        for n in 1..=taken.len() + 1 {
            let candidate = if n == 1 {
                name.to_owned()
            } else {
                format!("{name}-{n}")
            };
            if !taken.contains(&candidate) {
                return Ok(candidate);
            }
        }
        Err("No available issue branch name.")
    }

    fn origin_default(&self) -> Option<String> {
        git(
            &self.path,
            &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"],
        )
        .ok()?
        .strip_prefix("refs/remotes/origin/")
        .map(str::to_owned)
    }

    fn local_start(
        &self,
        requested: &str,
        fallback: impl FnOnce() -> Result<String>,
    ) -> Result<(String, String)> {
        if requested.is_empty() {
            let base = match self.origin_default() {
                Some(name) => name,
                None => fallback()
                    .map_err(|_| "Cannot determine the default branch. Select a base branch.")?,
            };
            let reference = remote_ref(&self.path, &base)?;
            let start = git(
                &self.path,
                &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
            )
            .map_err(|_| "Fetch the default branch from origin or select a local base branch.")?;
            return Ok((base, start));
        }
        if requested.starts_with('-') {
            return Err("Select a local base branch.");
        }
        git(&self.path, &["check-ref-format", "--branch", requested])?;
        let start = git(
            &self.path,
            &[
                "rev-parse",
                "--verify",
                &format!("refs/heads/{requested}^{{commit}}"),
            ],
        )?;
        Ok((requested.into(), start))
    }
    pub(super) fn create_at(
        &self,
        path: PathBuf,
        base: String,
        branch: String,
        start: String,
    ) -> Result<Tree> {
        if path.exists() {
            return Err("Worktree path already exists. Start a new chat.");
        }
        std::fs::create_dir_all(path.parent().unwrap())
            .map_err(|_| "Cannot create worktree folder.")?;
        git(
            &self.path,
            &[
                "-c",
                "core.hooksPath=",
                "worktree",
                "add",
                "-b",
                &branch,
                path_str(&path)?,
                &start,
            ],
        )?;
        Ok(Tree {
            issue: None,
            project: self.clone(),
            path,
            branch,
            base,
            start,
            merge: None,
            local_merge: None,
        })
    }
}
pub fn scan(dir: &Path) -> Result<Vec<Project>> {
    let mut stack = vec![(dir.to_owned(), 0)];
    let mut found = Vec::new();
    while let Some((path, depth)) = stack.pop() {
        if path.join(".git").exists() {
            if let Ok(p) = inspect(&path) {
                found.push(p);
            }
            continue;
        }
        if depth >= 6 {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(path) {
            for f in entries.flatten() {
                if f.file_type().is_ok_and(|t| t.is_dir())
                    && !matches!(
                        f.file_name().to_str(),
                        Some(
                            "node_modules"
                                | "target"
                                | "vendor"
                                | ".git"
                                | ".venv"
                                | "dist"
                                | "build"
                        )
                    )
                {
                    stack.push((f.path(), depth + 1));
                }
            }
        }
    }
    if found.is_empty() {
        return Err("No repositories with a GitHub origin found.");
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}
pub fn clone_repo(dir: &Path, name: &str) -> Result<Project> {
    if !valid(name) {
        return Err("Enter owner/repository.");
    }
    let dest = dir.join(name.split_once('/').unwrap().1);
    if dest.exists() {
        return Err("Destination already exists.");
    }
    git(
        dir,
        &[
            "clone",
            "--",
            &format!("https://github.com/{name}.git"),
            path_str(&dest)?,
        ],
    )?;
    inspect(&dest)
}
impl Tree {
    pub(super) fn rename_issue_branch(&mut self, issue: &IssueBranch) -> Result<()> {
        self.check()?;
        if self.direct()
            || self.merge.is_some()
            || self.merging()
            || !self.branch.starts_with("codex/diffy-")
        {
            return Err("Only unpublished issue worktrees can be renamed.");
        }
        let remote = format!("refs/remotes/origin/{}", self.branch);
        if git(&self.path, &["show-ref", "--verify", "--quiet", &remote]).is_ok() {
            return Err("This branch already exists on origin.");
        }
        let branch = self.project.available_branch(&issue.name)?;
        git(&self.path, &["branch", "-m", &self.branch, &branch])?;
        self.branch = branch;
        self.issue = Some(issue.number);
        Ok(())
    }

    pub(super) fn suggested_target(&self) -> Option<String> {
        if self.merge.is_some() || self.direct() {
            return None;
        }
        let base = self.project.origin_default()?;
        if base == self.base || base == self.branch {
            return None;
        }
        // Only offer a metadata-only fix if the original starting commit is
        // already in the default branch. Otherwise a PR could include unrelated work.
        git(
            &self.path,
            &[
                "merge-base",
                "--is-ancestor",
                &self.start,
                &format!("refs/remotes/origin/{base}"),
            ],
        )
        .ok()?;
        Some(base)
    }

    pub fn direct(&self) -> bool {
        self.path == self.project.path
    }

    pub fn head(&self) -> Result<String> {
        git(&self.path, &["rev-parse", "--verify", "HEAD"])
    }

    fn parents(&self) -> Option<(&str, &str)> {
        self.merge
            .as_ref()
            .filter(|m| m.pending)
            .map(|m| (m.head.as_str(), m.base.as_str()))
            .or_else(|| {
                self.local_merge
                    .as_ref()
                    .map(|(h, b)| (h.as_str(), b.as_str()))
            })
    }

    pub fn merging(&self) -> bool {
        self.parents().is_some()
    }

    pub fn merged(&mut self) {
        self.local_merge = None;
        if let Some(m) = &mut self.merge {
            m.pending = false;
        }
    }

    fn check_parents(&self, head: &str, base: &str) -> Result<()> {
        if git(&self.path, &["rev-parse", "--verify", "MERGE_HEAD"])? != base
            || git(&self.path, &["rev-parse", "--verify", "HEAD"])? != head
        {
            return Err("Merge parents changed. Review the worktree.");
        }
        Ok(())
    }

    pub fn agent_merge(&mut self, branch: Option<&str>, resolved: &[String]) -> Result<String> {
        self.check()?;
        if self.direct() || (self.issue.is_none() && !self.branch.starts_with("codex/diffy-")) {
            return Err("Only Diffy chat branches can be merged.");
        }
        let dir = &self.path;
        if let Some(branch) = branch {
            if self.merging()
                || !resolved.is_empty()
                || git(dir, &["rev-parse", "--verify", "MERGE_HEAD"]).is_ok()
            {
                return Err("A merge is already open. Inspect it before finishing.");
            }
            if !git(dir, &["status", "--porcelain", "--untracked-files=all"])?.is_empty() {
                return Err(
                    "Start the merge with a clean worktree and index. Existing changes were preserved.",
                );
            }
            let reference = remote_ref(dir, branch)?;
            let base = git(
                dir,
                &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
            )?;
            let head = git(dir, &["rev-parse", "HEAD"])?;
            if !begin_merge(dir, &base)? {
                return Ok("Already merged. No commit needed.".into());
            }
            self.local_merge = Some((head, base));
            let paths = git(dir, &["diff", "--name-only", "--diff-filter=U", "--"])?;
            return Ok(format!(
                "Merge started from origin/{branch}. Review, resolve and test before finishing. Unmerged paths:\n{paths}"
            ));
        }
        let (head, base) = self.parents().ok_or("No Diffy merge is pending.")?;
        self.check_parents(head, base)?;
        // Only stage explicitly acknowledged conflicts, never unrelated edits or test output.
        let out = git_command(dir, None)
            .args(["diff", "--name-only", "--diff-filter=U", "-z", "--"])
            .output()
            .map_err(|_| "Cannot inspect conflicts.")?;
        if !out.status.success() {
            return Err("Cannot inspect conflicts.");
        }
        let names = std::str::from_utf8(&out.stdout).map_err(|_| "Unsupported conflict path.")?;
        let mut paths: Vec<_> = names.split_terminator('\0').collect();
        let mut confirmed: Vec<_> = resolved.iter().map(String::as_str).collect();
        paths.sort_unstable();
        confirmed.sort_unstable();
        if paths != confirmed {
            return Err(
                "List exactly the resolved paths from git diff --name-only --diff-filter=U.",
            );
        }
        let check = [
            "-c",
            "core.whitespace=-blank-at-eol,-blank-at-eof,-space-before-tab",
            "diff",
            "--check",
        ];
        let markers = "Resolve all remaining conflict markers before committing.";
        if !paths.is_empty() {
            let mut args = check.to_vec();
            args.extend(["HEAD", "--"]);
            git(dir, &args).map_err(|_| markers)?;
            let mut add = vec![
                "--literal-pathspecs",
                "-c",
                "core.hooksPath=",
                "add",
                "-A",
                "--",
            ];
            add.extend(paths);
            git(dir, &add)?;
        }
        let mut args = check.to_vec();
        args.extend(["--cached", "HEAD", "--"]);
        git(dir, &args).map_err(|_| markers)?;
        self.check_parents(head, base)?;
        git(dir, &["-c", "core.hooksPath=", "commit", "--no-edit"])?;
        self.merged();
        Ok(format!(
            "Local merge committed at {}. No push performed.",
            git(&self.path, &["rev-parse", "HEAD"])?
        ))
    }

    pub fn check(&self) -> Result<()> {
        self.verify().map(|_| ())
    }
    /// Checks that this is still the expected worktree and returns the path of its index.
    /// The checks only read settings, so they can run at the same time.
    pub(super) fn verify(&self) -> Result<PathBuf> {
        const COMMON: [&str; 3] = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        const CHANGED: &str =
            "Worktree or branch changed. Check the Git worktree before continuing.";
        let direct = self.direct();
        let (project, own, branch, place, common) = std::thread::scope(|s| {
            let project = s.spawn(|| self.project.check());
            let own = s.spawn(|| (!direct).then(|| inspect(&self.path)).transpose());
            let branch = s.spawn(|| git(&self.path, &["symbolic-ref", "--short", "HEAD"]));
            let common = s.spawn(|| {
                (!direct)
                    .then(|| git(&self.project.path, &COMMON))
                    .transpose()
            });
            let [a, b, c] = COMMON;
            let place = git(&self.path, &[a, b, c, "--git-path", "index"]);
            const FAILED: &str = "Git operation failed.";
            (
                project.join().unwrap_or(Err(FAILED)),
                own.join().unwrap_or(Err(FAILED)),
                branch.join().unwrap_or(Err(FAILED)),
                place,
                common.join().unwrap_or(Err(FAILED)),
            )
        });
        project?;
        if direct {
            if !self.merge.as_ref().is_some_and(|m| {
                m.head_only
                    && m.branch == self.branch
                    && m.repo.eq_ignore_ascii_case(&self.project.name)
            }) || branch? != self.branch
            {
                return Err("Check out the matching pull request branch to review local changes.");
            }
        } else if !self.path.join(".git").is_file()
            || !own?.is_some_and(|own| own.name.eq_ignore_ascii_case(&self.project.name))
            || branch? != self.branch
        {
            return Err(CHANGED);
        }
        let place = place?;
        let (shared, index) = place.split_once('\n').ok_or(CHANGED)?;
        if common?.is_some_and(|common| common != shared.trim_end()) {
            return Err(CHANGED);
        }
        Ok(index.into())
    }
    pub(super) fn merge_preview(&self, base: &str, head: &str) -> Result<String> {
        self.check()?;
        let dir = &self.project.path;
        let resolve = |branch: &str| {
            let reference = remote_ref(dir, branch)?;
            git(
                dir,
                &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
            )
            .map_err(|_| "Missing origin branch. Fetch both branches before checking conflicts.")
        };
        let objects = git(
            dir,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "objects",
            ],
        )?;
        let format = git(dir, &["rev-parse", "--show-object-format"])?;
        api::local_conflicts(&objects, &format, &resolve(base)?, &resolve(head)?)
    }

    pub(super) fn fetch(&self, branch: &str, cancel: &AtomicBool) -> Result<String> {
        self.check()?;
        let dir = &self.project.path;
        let sha = fetch_tip(dir, branch, cancel)?;
        let reference = format!("refs/remotes/origin/{branch}");
        Ok(format!(
            "Fetched {reference} at {sha}. Local branches and worktree unchanged."
        ))
    }
    // Only rescan file contents when the dirty set or one of its files changes.
    pub(super) fn fingerprint(&self) -> Result<(u64, String)> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let status = git(
            &self.path,
            &[
                "--no-optional-locks",
                "status",
                "--porcelain=v2",
                "-z",
                "--no-renames",
                "--untracked-files=all",
                "--branch",
                "--no-ahead-behind",
            ],
        )?;
        let mut hash = DefaultHasher::new();
        status.hash(&mut hash);
        let mut head = None;
        for entry in status.split_terminator('\0') {
            // The path is the last field. It may contain spaces itself.
            let fields = match entry.as_bytes().first() {
                Some(b'1') => 9,
                Some(b'u') => 11,
                Some(b'?') => 2,
                _ => {
                    head = head.or(entry.strip_prefix("# branch.oid "));
                    continue;
                }
            };
            if let Some(path) = entry.splitn(fields, ' ').nth(fields - 1)
                && let Ok(meta) = self.path.join(path).symlink_metadata()
            {
                meta.len().hash(&mut hash);
                meta.modified().ok().hash(&mut hash);
            }
        }
        let head = head
            .filter(|head| *head != "(initial)")
            .ok_or("Git operation failed. Check that the branch has a commit.")?;
        Ok((hash.finish(), head.to_owned()))
    }
    pub(super) fn live_patch(&self) -> Result<(String, String)> {
        // Must finish first: comparing files can run filters from the settings of this folder.
        let existing = self.verify()?;
        // Intent-to-add lets diff include new files without staging their contents.
        let temp = tempfile::tempdir().map_err(|_| "Cannot create a temporary Git index.")?;
        let index = temp.path().join("live");
        head_index(&self.path, &existing, &index)?;
        git_index(
            &self.path,
            &["add", "--intent-to-add", "--ignore-removal", "--", "."],
            Some(&index),
        )?;
        // Both may update their index, so each gets its own.
        let listed = temp.path().join("names");
        copy_index(&index, &listed).map_err(|_| "Cannot create a temporary Git index.")?;
        std::thread::scope(|s| {
            let names = s.spawn(|| {
                git_index(
                    &self.path,
                    &["diff", "--no-renames", "--name-only", "-z", "HEAD", "--"],
                    Some(&listed),
                )
            });
            let patch = git_index(
                &self.path,
                &[
                    "diff",
                    "--no-renames",
                    "--full-index",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                    "--unified=3",
                    "HEAD",
                    "--",
                ],
                Some(&index),
            );
            let names = names.join().unwrap_or(Err("Git operation failed."))?;
            Ok((names, patch?))
        })
    }
    pub fn diff(&self) -> Result<String> {
        let existing = self.verify()?;
        // A temporary index includes untracked files without staging anything in the user's index.
        let temp = tempfile::tempdir().map_err(|_| "Cannot create a temporary Git index.")?;
        let index = temp.path().join("preview");
        head_index(&self.path, &existing, &index)?;
        git_index(&self.path, &["add", "-A", "--", "."], Some(&index))?;
        self.staged(Some(&index))
    }
    fn staged(&self, index: Option<&Path>) -> Result<String> {
        git_index(
            &self.path,
            &[
                "diff",
                "--cached",
                "--no-renames",
                "--unified=3",
                "--no-color",
                "--full-index",
                "--no-ext-diff",
                "--no-textconv",
                "HEAD",
                "--",
            ],
            index,
        )
    }
    pub fn commit(&self, msg: &str, preview: &str) -> Result<String> {
        if msg.trim().is_empty() {
            return Err("Enter a commit message.");
        }
        let pending = self.parents();
        if self.direct() {
            self.check()?;
            if git(&self.path, &["rev-parse", "--verify", "MERGE_HEAD"]).is_ok()
                || !git(&self.path, &["ls-files", "-u"])?.is_empty()
            {
                return Err("Finish the local merge before committing PR changes.");
            }
            git(
                &self.path,
                &[
                    "merge-base",
                    "--is-ancestor",
                    &self.merge.as_ref().unwrap().head,
                    "HEAD",
                ],
            )
            .map_err(|_| "Update the checked-out branch to include the PR head first.")?;
        }
        if (preview.trim().is_empty() && pending.is_none()) || self.diff()? != preview {
            return Err("Changes differ from preview. Refresh the diff first.");
        }
        if let Some((head, base)) = pending {
            self.check_parents(head, base)?;
            git(
                &self.path,
                &[
                    "-c",
                    "core.whitespace=-blank-at-eol,-blank-at-eof,-space-before-tab",
                    "diff",
                    "--check",
                    "HEAD",
                    "--",
                ],
            )
            .map_err(|_| "Resolve all remaining conflict markers before committing.")?;
        }
        git(&self.path, &["add", "-A", "--", "."])?;
        if self.staged(None)? != preview {
            return Err("Staged changes differ from preview. Review the diff again.");
        }
        git(&self.path, &["commit", "-m", msg])?;
        self.head()
    }
    fn check_issue_base(&self, head: &str) -> Result<()> {
        if self.issue.is_some() && self.merge.is_none() {
            let tip = fetch_tip(&self.project.path, &self.base, &AtomicBool::new(false))?;
            require_base(&self.path, &tip, head)?;
        }
        Ok(())
    }

    pub fn push(&self, api: &api::Backend, expected: &str) -> Result<String> {
        self.check()?;
        if self.merging() {
            return Err("Finish the merge before pushing.");
        }
        if !self.diff()?.is_empty() {
            return Err("Commit or resolve pending changes before pushing.");
        }
        let url = git(
            &self.path,
            &["remote", "get-url", "--push", "--all", "origin"],
        )?;
        if !remote(&url).is_some_and(|n| n.eq_ignore_ascii_case(&self.project.name)) {
            return Err("Unexpected push destination.");
        }
        let head = git(&self.path, &["rev-parse", "HEAD"])?;
        if head != expected {
            return Err("The branch changed. Review the latest commit before pushing.");
        }
        if head == self.start {
            return Err("No new commits to push.");
        }
        self.check_issue_base(&head)?;
        let mut destination = url;
        let mut branch = &self.branch;
        if let Some(m) = &self.merge {
            let latest = PullTarget::load(api, &self.project, &m.url, m.head_only)?;
            if latest.repo != m.repo
                || latest.branch != m.branch
                || (!m.head_only && latest.base != m.base)
                || latest.head != m.head
                || m.pending
            {
                return Err(
                    "Pull request changed or merge incomplete. Refresh and review before pushing.",
                );
            }
            for parent in std::iter::once(&m.head).chain((!m.head_only).then_some(&m.base)) {
                git(&self.path, &["merge-base", "--is-ancestor", parent, &head])?;
            }
            branch = &m.branch;
            if !m.repo.eq_ignore_ascii_case(&self.project.name) {
                destination = format!("https://github.com/{}.git", m.repo);
            }
        }
        git(
            &self.path,
            &[
                "push",
                "--no-follow-tags",
                "--recurse-submodules=no",
                "--",
                &destination,
                &format!("{head}:refs/heads/{branch}"),
            ],
        )?;
        Ok(head)
    }
    pub fn create_pr(
        &self,
        api: &api::Backend,
        title: &str,
        sha: &str,
        issue: Option<u64>,
        viewer: &str,
        draft: bool,
    ) -> Result<(V, bool)> {
        self.check()?;
        if title.trim().is_empty()
            || sha != git(&self.path, &["rev-parse", "HEAD"])?
            || !self.diff()?.is_empty()
        {
            return Err("Enter a title and push the latest changes first.");
        }
        let name = &self.project.name;
        let branch = api.json(
            &format!("/repos/{name}/git/ref/heads/{}", self.branch),
            None,
        )?;
        if branch["object"]["sha"] != sha {
            return Err("Remote branch has changed.");
        }
        self.check_issue_base(sha)?;
        let mut payload = json!({"title":title,"head":self.branch,"base":self.base,"draft":draft});
        if let Some(number) = issue {
            payload["body"] = json!(compose::pull_body("", number));
        }
        let pr = api.json(&format!("/repos/{name}/pulls"), Some(payload))?;
        pr["html_url"].as_str().ok_or("Missing pull request URL.")?;
        let assigned =
            compose::assign_created_pr(name, &pr, viewer, |path, body| api.json(path, Some(body)));
        Ok((pr, assigned))
    }
    pub fn cleanup(&self, pushed: &str) -> Result<()> {
        let head = self.head()?;
        if head != self.start && head != pushed {
            return Err("Worktree kept because it may contain unpublished commits.");
        }
        self.remove()
    }
    pub fn remove(&self) -> Result<()> {
        if self.direct() {
            return Err("The connected checkout cannot be removed as a chat worktree.");
        }
        self.check()?;
        let status = git(
            &self.path,
            &[
                "status",
                "--porcelain",
                "--untracked-files=normal",
                "--ignored",
                "--ignore-submodules=none",
            ],
        )?;
        if !status.is_empty() {
            return Err("The worktree has local or ignored files. Keep it or clean it manually.");
        }
        git(
            &self.project.path,
            &["worktree", "remove", path_str(&self.path)?],
        )?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parallel_chats_edit_the_same_file_on_four_distinct_heads() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-b", "main"]).unwrap();
        git(&root, &["config", "user.email", "fixture@example.invalid"]).unwrap();
        git(&root, &["config", "user.name", "Diffy Test"]).unwrap();
        git(&root, &["config", "commit.gpgsign", "false"]).unwrap();
        let project = Project {
            name: "o/r".into(),
            path: root.clone(),
        };
        let mut heads = vec![];
        for i in 0..4 {
            std::fs::write(root.join("test.txt"), i.to_string()).unwrap();
            git(&root, &["add", "test.txt"]).unwrap();
            git(&root, &["commit", "-m", "fixture"]).unwrap();
            heads.push(git(&root, &["rev-parse", "HEAD"]).unwrap());
        }
        std::thread::scope(|scope| {
            for (i, head) in heads.into_iter().enumerate() {
                let project = &project;
                let path = tmp.path().join(format!("chat-{i}"));
                scope.spawn(move || {
                    let tree = project
                        .create_at(
                            path,
                            format!("pr-{i}"),
                            format!("codex/diffy-{i}"),
                            head.clone(),
                        )
                        .unwrap();
                    assert_eq!(tree.head().unwrap(), head);
                    let file = tree.path.join("test.txt");
                    assert_eq!(std::fs::read_to_string(&file).unwrap(), i.to_string());
                    std::fs::write(file, format!("edit-{i}")).unwrap();
                });
            }
        });
        for i in 0..4 {
            assert_eq!(
                std::fs::read_to_string(tmp.path().join(format!("chat-{i}/test.txt"))).unwrap(),
                format!("edit-{i}")
            );
        }
        assert!(git(&root, &["status", "--porcelain"]).unwrap().is_empty());
    }
    #[test]
    fn agent_fetch_only_updates_selected_remote_ref() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path().join("local");
        let upstream = tmp.path().join("upstream");
        for dir in [&local, &upstream] {
            std::fs::create_dir(dir).unwrap();
            git(dir, &["init", "-b", "main"]).unwrap();
            git(dir, &["config", "user.email", "fixture@example.invalid"]).unwrap();
            git(dir, &["config", "user.name", "Diffy Test"]).unwrap();
            git(dir, &["config", "commit.gpgsign", "false"]).unwrap();
            git(
                dir,
                &["commit", "--allow-empty", "-m", path_str(dir).unwrap()],
            )
            .unwrap();
        }
        let run = |args: &[&str]| git(&local, args).unwrap();
        let before = run(&["rev-parse", "HEAD"]);
        let after = git(&upstream, &["rev-parse", "HEAD"]).unwrap();
        run(&["remote", "add", "origin", path_str(&upstream).unwrap()]);
        run(&[
            "config",
            "remote.origin.fetch",
            "+refs/heads/main:refs/heads/unwanted",
        ]);
        run(&["update-ref", "refs/remotes/origin/main", &before]);
        run(&[
            "symbolic-ref",
            "refs/remotes/origin/alias",
            "refs/heads/main",
        ]);
        for bad in [
            "HEAD",
            "alias",
            "",
            "-f",
            "../main",
            "*",
            "main:refs/heads/main",
        ] {
            assert!(fetch_command(&local, bad).is_err(), "{bad}");
        }
        let tree = tmp.path().join("agent");
        run(&["worktree", "add", "-b", "agent", path_str(&tree).unwrap()]);
        let file = tree.join("dirty.txt");
        std::fs::write(&file, "pending").unwrap();
        let fetch_head = local.join(".git/FETCH_HEAD");
        std::fs::write(&fetch_head, "keep").unwrap();
        let out = fetch_command(&local, "main")
            .unwrap()
            .env("GIT_ALLOW_PROTOCOL", "file")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(git(&tree, &["rev-parse", "origin/main"]).unwrap(), after);
        assert!(require_base(&tree, &after, &before).is_err());
        assert!(require_base(&tree, &after, &after).is_ok());
        assert_eq!(run(&["rev-parse", "main"]), before);
        assert_eq!(git(&tree, &["rev-parse", "HEAD"]).unwrap(), before);
        assert!(git(&local, &["rev-parse", "--verify", "refs/heads/unwanted"]).is_err());
        assert_eq!(std::fs::read_to_string(fetch_head).unwrap(), "keep");
        assert_eq!(std::fs::read_to_string(file).unwrap(), "pending");
    }

    #[test]
    fn clean_merge_stays_open_until_committed_and_retry_needs_no_merge() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let run = |args: &[&str]| git(root, args).unwrap();
        run(&["init", "-b", "main"]);
        run(&["config", "user.email", "fixture@example.invalid"]);
        run(&["config", "user.name", "Diffy Test"]);
        run(&["config", "commit.gpgsign", "false"]);
        run(&["commit", "--allow-empty", "-m", "initial"]);
        run(&["branch", "feature"]);
        std::fs::write(root.join("base.txt"), "target\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-m", "base"]);
        let base = run(&["rev-parse", "HEAD"]);
        run(&["switch", "feature"]);
        run(&["commit", "--allow-empty", "-m", "head"]);
        let mut target = PullTarget {
            url: "https://github.com/example/test/pull/42".into(),
            repo: "example/test".into(),
            branch: "feature".into(),
            head: run(&["rev-parse", "HEAD"]),
            base,
            pending: true,
            head_only: false,
        };
        target.begin(root).unwrap();
        assert!(target.pending);
        assert_eq!(run(&["rev-parse", "MERGE_HEAD"]), target.base);
        assert!(run(&["ls-files", "-u"]).is_empty());
        run(&["commit", "-m", "merge"]);
        target.head = run(&["rev-parse", "HEAD"]);
        target.begin(root).unwrap();
        assert!(!target.pending);
        assert!(git(root, &["rev-parse", "--verify", "MERGE_HEAD"]).is_err());
    }

    #[test]
    fn conflict_resolution_preserves_both_parents_and_the_checkout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let run = |args: &[&str]| git(&root, args).unwrap();
        run(&["init", "-b", "main"]);
        run(&["config", "user.email", "fixture@example.invalid"]);
        run(&["config", "user.name", "Diffy Test"]);
        run(&["config", "commit.gpgsign", "false"]);
        run(&[
            "remote",
            "add",
            "origin",
            "https://github.com/example/test.git",
        ]);
        let file = root.join("file.txt");
        std::fs::write(&file, "common\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-m", "initial"]);
        run(&["branch", "feature"]);
        std::fs::write(&file, "target\n").unwrap();
        run(&["commit", "-am", "base"]);
        let base = run(&["rev-parse", "HEAD"]);
        run(&["switch", "feature"]);
        std::fs::write(&file, "source\n").unwrap();
        run(&["commit", "-am", "head"]);
        let head = run(&["rev-parse", "HEAD"]);
        std::fs::write(&file, "unsaved work").unwrap();
        let mut tree = inspect(&root)
            .unwrap()
            .create_at(
                tmp.path().join("agent"),
                "feature".into(),
                "codex/test".into(),
                head.clone(),
            )
            .unwrap();
        let mut merge = PullTarget {
            url: "https://github.com/example/test/pull/42".into(),
            repo: "example/test".into(),
            branch: "feature".into(),
            head: head.clone(),
            base: base.clone(),
            pending: true,
            head_only: false,
        };
        let mut head_only = PullTarget {
            head_only: true,
            pending: false,
            ..merge.clone()
        };
        head_only.begin(&tree.path).unwrap();
        assert!(tree.diff().unwrap().is_empty());
        assert!(git(&tree.path, &["rev-parse", "--verify", "MERGE_HEAD"]).is_err());
        merge.begin(&tree.path).unwrap();
        tree.merge = Some(merge);
        let preview = tree.diff().unwrap();
        assert!(preview.contains("<<<<<<<"));
        assert!(tree.commit("unresolved", &preview).is_err());
        std::fs::write(tree.path.join("file.txt"), "source and target\n").unwrap();
        tree.commit("resolve", &tree.diff().unwrap()).unwrap();
        assert_eq!(
            git(&tree.path, &["show", "-s", "--format=%P"]).unwrap(),
            format!("{head} {base}")
        );
        assert_eq!(run(&["rev-parse", "HEAD"]), head);
        run(&["update-ref", "refs/remotes/origin/main", &base]);
        let mut agent = inspect(&root)
            .unwrap()
            .create_at(
                tmp.path().join("chat"),
                "feature".into(),
                "codex/diffy-42".into(),
                head.clone(),
            )
            .unwrap();
        let unrelated = agent.path.join("notes.txt");
        std::fs::write(&unrelated, "keep").unwrap();
        assert!(agent.agent_merge(Some("main"), &[]).is_err());
        std::fs::remove_file(&unrelated).unwrap();
        assert!(
            agent
                .agent_merge(Some("main"), &[])
                .unwrap()
                .contains("file.txt")
        );
        let mut agent: Tree =
            serde_json::from_str(&serde_json::to_string(&agent).unwrap()).unwrap();
        assert!(agent.merging());
        assert!(agent.agent_merge(None, &[]).is_err());
        let resolved = ["file.txt".to_owned()];
        assert!(agent.agent_merge(None, &resolved).is_err());
        std::fs::write(agent.path.join("file.txt"), "combined\n").unwrap();
        std::fs::write(&unrelated, "keep").unwrap();
        assert!(agent.agent_merge(None, &["notes.txt".into()]).is_err());
        agent.agent_merge(None, &resolved).unwrap();
        assert!(!agent.merging());
        assert_eq!(
            git(&agent.path, &["show", "-s", "--format=%P"]).unwrap(),
            format!("{head} {base}")
        );
        assert_eq!(
            git(&agent.path, &["status", "--porcelain"]).unwrap(),
            "?? notes.txt"
        );
        assert_eq!(run(&["rev-parse", "HEAD"]), head);
        assert_eq!(std::fs::read_to_string(file).unwrap(), "unsaved work");
    }

    #[test]
    fn default_base_ignores_checked_out_feature_and_stale_local_main() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| git(root, args).unwrap();
        run(&["init", "-b", "main"]);
        run(&["config", "user.email", "fixture@example.invalid"]);
        run(&["config", "user.name", "Diffy Test"]);
        run(&["config", "commit.gpgsign", "false"]);
        run(&["commit", "--allow-empty", "-m", "base"]);
        run(&["checkout", "-b", "feature"]);
        run(&["commit", "--allow-empty", "-m", "feature"]);
        let project = Project {
            path: root.to_owned(),
            name: "example/test".into(),
        };
        assert!(project.local_start("", || Err("unknown")).is_err());
        run(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        let feature = run(&["rev-parse", "HEAD"]);
        assert_eq!(
            project.local_start("", || Ok("main".into())).unwrap(),
            ("main".into(), feature.clone())
        );
        run(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ]);
        run(&["commit", "--allow-empty", "-m", "more work"]);
        let head = run(&["rev-parse", "HEAD"]);
        assert!(require_base(root, &feature, &head).is_ok());
        assert!(require_base(root, &head, &feature).is_err());
        assert_eq!(
            project.local_start("", || unreachable!()).unwrap(),
            ("main".into(), feature.clone())
        );
        assert_eq!(
            project.local_start("feature", || unreachable!()).unwrap(),
            ("feature".into(), head.clone())
        );
        let mut tree = Tree {
            issue: None,
            path: root.join("agent"),
            project,
            branch: "codex/diffy-test".into(),
            base: "feature".into(),
            start: feature,
            merge: None,
            local_merge: None,
        };
        std::fs::create_dir(&tree.path).unwrap();
        assert_eq!(tree.suggested_target().as_deref(), Some("main"));
        tree.start = head;
        assert_eq!(tree.suggested_target(), None);
        assert_eq!(run(&["branch", "--show-current"]), "feature");
    }

    #[test]
    fn rename_legacy_issue_branch_preserves_changes_and_avoids_existing_refs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let run = |args: &[&str]| git(&root, args).unwrap();
        run(&["init", "-b", "main"]);
        run(&[
            "remote",
            "add",
            "origin",
            "https://github.com/example/test.git",
        ]);
        run(&["config", "user.email", "fixture@example.invalid"]);
        run(&["config", "user.name", "Diffy Test"]);
        run(&["config", "commit.gpgsign", "false"]);
        run(&["commit", "--allow-empty", "-m", "base"]);
        let project = inspect(&root).unwrap();
        let head = run(&["rev-parse", "HEAD"]);
        let mut tree = project
            .create_at(
                dir.path().join("agent"),
                "main".into(),
                "codex/diffy-17-0".into(),
                head.clone(),
            )
            .unwrap();
        let issue = IssueBranch::from_issue(String::new(), 452, "Fix login", &V::Null);
        assert_eq!(
            project.available_branch(&issue.name).unwrap(),
            "fix/452-login"
        );
        run(&["branch", "fix/452-login"]);
        run(&["update-ref", "refs/remotes/origin/fix/452-login-2", "HEAD"]);
        std::fs::write(tree.path.join("pending.txt"), "pending").unwrap();
        let before = tree.diff().unwrap();
        tree.rename_issue_branch(&issue).unwrap();
        assert_eq!(tree.branch, "fix/452-login-3");
        assert_eq!(tree.issue, Some(452));
        assert_eq!(tree.head().unwrap(), head);
        assert_eq!(tree.diff().unwrap(), before);
        assert_eq!(run(&["branch", "--show-current"]), "main");
        assert!(tree.rename_issue_branch(&issue).is_err());
    }

    #[test]
    fn isolated_repository_and_diff() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("source");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-b", "main"]).unwrap();
        git(&root, &["config", "user.email", "fixture@example.invalid"]).unwrap();
        git(&root, &["config", "user.name", "Diffy Test"]).unwrap();
        git(&root, &["config", "commit.gpgsign", "false"]).unwrap();
        git(
            &root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/example/test.git",
            ],
        )
        .unwrap();
        git(&root, &["commit", "--allow-empty", "-m", "fixture"]).unwrap();
        let project = scan(tmp.path()).unwrap().pop().unwrap();
        let head = git(&root, &["rev-parse", "HEAD"]).unwrap();
        let tree = project
            .create_at(
                tmp.path().join("agent"),
                "main".into(),
                "codex/test".into(),
                head.clone(),
            )
            .unwrap();
        std::fs::write(tree.path.join("test.txt"), "first").unwrap();
        let first = tree.fingerprint().unwrap();
        let (names, patch) = tree.live_patch().unwrap();
        assert_eq!(names, "test.txt\0");
        assert!(patch.contains("+first"));
        let preview = tree.diff().unwrap();
        assert!(preview.contains("+first"));
        assert_eq!(patch, preview);
        assert!(
            git(&tree.path, &["diff", "--cached", "--name-only"])
                .unwrap()
                .is_empty()
        );
        assert!(tree.remove().is_err());
        assert!(tree.cleanup("").is_err());
        std::fs::write(tree.path.join("test.txt"), "second").unwrap();
        assert_ne!(first, tree.fingerprint().unwrap());
        assert!(tree.commit("out of date", &preview).is_err());
        tree.commit("updated", &tree.diff().unwrap()).unwrap();
        assert!(tree.diff().unwrap().is_empty());
        assert_eq!(tree.live_patch().unwrap(), (String::new(), String::new()));
        std::fs::write(tree.path.join("test.txt"), "staged version").unwrap();
        git(&tree.path, &["add", "test.txt"]).unwrap();
        std::fs::write(tree.path.join("test.txt"), "unsaved in index").unwrap();
        let (_, patch) = tree.live_patch().unwrap();
        assert!(patch.contains("-second") && patch.contains("+unsaved in index"));
        assert_eq!(
            git(&tree.path, &["show", ":test.txt"]).unwrap(),
            "staged version"
        );
        git(&tree.path, &["restore", "--staged", "test.txt"]).unwrap();
        std::fs::write(tree.path.join("two words.txt"), "added").unwrap();
        std::fs::remove_file(tree.path.join("test.txt")).unwrap();
        let (names, patch) = tree.live_patch().unwrap();
        assert_eq!(names, "test.txt\0two words.txt\0");
        assert!(patch.contains("-second") && patch.contains("+added"));
        assert!(
            git(&tree.path, &["diff", "--cached", "--name-only"])
                .unwrap()
                .is_empty()
        );
        std::fs::remove_file(tree.path.join("two words.txt")).unwrap();
        std::fs::write(tree.path.join("test.txt"), "second").unwrap();
        assert_eq!(git(&root, &["rev-parse", "HEAD"]).unwrap(), head);
        assert!(!root.join("test.txt").exists());
        assert!(tree.cleanup("").is_err(), "unpublished commit");
        let pushed = tree.head().unwrap();
        let ignored = tmp.path().join("ignore");
        std::fs::write(&ignored, ".env\n").unwrap();
        git(
            &root,
            &["config", "core.excludesFile", ignored.to_str().unwrap()],
        )
        .unwrap();
        std::fs::write(tree.path.join(".env"), "private").unwrap();
        assert!(tree.cleanup(&pushed).is_err());
        assert!(tree.path.join(".env").exists());
        std::fs::remove_file(tree.path.join(".env")).unwrap();
        tree.cleanup(&pushed).unwrap();
        assert!(!tree.path.exists());
        assert_eq!(git(&root, &["rev-parse", &tree.branch]).unwrap(), pushed);
        let target = PullTarget {
            url: "https://github.com/example/test/pull/42".into(),
            repo: project.name.clone(),
            branch: "main".into(),
            head: head.clone(),
            base: head.clone(),
            pending: false,
            head_only: true,
        };
        assert!(
            project
                .local_pull(PullTarget {
                    branch: "other".into(),
                    ..target.clone()
                })
                .is_err()
        );
        let direct = project.local_pull(target).unwrap();
        assert!(direct.direct());
        assert!(direct.cleanup(&head).is_err());
        assert!(direct.remove().is_err());
        std::fs::write(root.join("local.txt"), "review me").unwrap();
        let (_, preview) = direct.live_patch().unwrap();
        assert!(preview.contains("+review me"));
        let committed = direct.commit("Update PR", &preview).unwrap();
        assert_ne!(committed, head);
        assert_eq!(direct.head().unwrap(), committed);
        git(&root, &["switch", "-c", "different"]).unwrap();
        assert!(direct.check().is_err());
        git(
            &root,
            &[
                "remote",
                "set-url",
                "origin",
                "https://github.com/example/other.git",
            ],
        )
        .unwrap();
        assert!(project.check().is_err());
    }
    #[test]
    fn github_remotes() {
        for url in [
            "https://github.com/a/b.git",
            "git@github.com:a/b",
            "ssh://git@github.com/a/b.git",
        ] {
            assert_eq!(remote(url).as_deref(), Some("a/b"));
        }
        for url in [
            "https://github.com.fake/a/b",
            "git@github.com:a/..",
            "https://github.com/a/b/extra",
        ] {
            assert!(remote(url).is_none());
        }
    }

    /// A repository with a worktree of `files` files for the tests below.
    fn sample(root: &Path, files: usize) -> Tree {
        git(root, &["init", "-b", "main"]).unwrap();
        for (key, value) in [
            ("user.email", "fixture@example.invalid"),
            ("user.name", "Diffy Test"),
            ("commit.gpgsign", "false"),
            ("remote.origin.url", "https://github.com/diffy/fixture.git"),
        ] {
            git(root, &["config", key, value]).unwrap();
        }
        for i in 0..files {
            let dir = root.join(format!("d{}", i % 50));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join(format!("f{i}.txt")),
                format!("line {i}\n").repeat(200),
            )
            .unwrap();
        }
        git(root, &["add", "-A"]).unwrap();
        git(root, &["commit", "-m", "fixture"]).unwrap();
        let project = inspect(root).unwrap();
        let start = git(root, &["rev-parse", "HEAD"]).unwrap();
        let path = root.with_extension("tree");
        project
            .create_at(path, "main".into(), "codex/test".into(), start)
            .unwrap()
    }

    #[test]
    fn checkpoints_restore_files_without_staging() {
        use crate::chat::checkpoints::{capture, restore};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let tree = sample(&root, 1);
        let index = git(&tree.path, &["write-tree"]).unwrap();
        let before = capture(&tree, 1).unwrap();
        let added = tree.path.join("new.bin");
        std::fs::write(&added, [0, 2, 3]).unwrap();
        std::fs::remove_file(tree.path.join("d0/f0.txt")).unwrap();
        let after = capture(&tree, 2).unwrap();
        restore(&tree, &after, &before).unwrap();
        assert!(!added.exists());
        assert!(tree.path.join("d0/f0.txt").exists());
        restore(&tree, &before, &after).unwrap();
        assert_eq!(std::fs::read(added).unwrap(), [0, 2, 3]);
        assert_eq!(git(&tree.path, &["write-tree"]).unwrap(), index);
    }
    #[test]
    fn automatic_checkpoints_restore_one_tracked_path_without_touching_the_index() {
        use crate::chat::checkpoints::{automatic, restore_path};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let tree = sample(&root, 2);
        let a = tree.path.join("d0/f0.txt");
        let b = tree.path.join("d1/f1.txt");
        let extra = tree.path.join(".env");
        std::fs::write(&a, "initial local change").unwrap();
        std::fs::write(&extra, "private").unwrap();
        let before = automatic(&tree, 0).unwrap();
        std::fs::write(&a, "first edit").unwrap();
        std::fs::write(&b, "second edit").unwrap();
        std::fs::write(&extra, "leave alone").unwrap();
        git(&tree.path, &["add", "d1/f1.txt"]).unwrap();
        let index = git(&tree.path, &["write-tree"]).unwrap();
        let after = automatic(&tree, 1).unwrap();
        assert!(restore_path(&tree, &after, &before, Some("d0")).is_err());
        restore_path(&tree, &after, &before, Some("d0/f0.txt")).unwrap();
        assert_eq!(std::fs::read_to_string(a).unwrap(), "initial local change");
        assert_eq!(std::fs::read_to_string(b).unwrap(), "second edit");
        assert_eq!(std::fs::read_to_string(extra).unwrap(), "leave alone");
        assert_eq!(git(&tree.path, &["write-tree"]).unwrap(), index);
    }
    #[test]
    fn previews_show_edits_hidden_from_git() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let tree = sample(&root, 3);
        let file = tree.path.join("d1/f1.txt");
        for flag in ["--assume-unchanged", "--skip-worktree"] {
            git(&tree.path, &["update-index", flag, "d1/f1.txt"]).unwrap();
            std::fs::write(&file, flag).unwrap();
            let (names, patch) = tree.live_patch().unwrap();
            assert_eq!(names, "d1/f1.txt\0");
            assert!(patch.contains(&format!("+{flag}")));
            assert_eq!(tree.diff().unwrap(), patch);
            let undo = flag.replace("--", "--no-");
            git(&tree.path, &["update-index", &undo, "d1/f1.txt"]).unwrap();
        }
        // Without an index there is nothing to start from.
        let index = tree.verify().unwrap();
        assert!(index.is_file());
        std::fs::remove_file(index).unwrap();
        assert!(tree.live_patch().unwrap().1.contains("+--skip-worktree"));
    }

    #[test]
    fn fingerprints_follow_edits_and_commits() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let tree = sample(&root, 3);
        let mut seen = std::collections::HashSet::new();
        let mut next = |changed: bool| {
            let (stamp, head) = tree.fingerprint().unwrap();
            assert_eq!(head, tree.head().unwrap());
            assert_eq!(seen.insert(stamp), changed);
        };
        next(true);
        next(false);
        for name in ["d1/f1.txt", "new file with spaces.txt"] {
            for text in ["one", "three"] {
                std::fs::write(tree.path.join(name), text).unwrap();
                next(true);
                next(false);
            }
        }
        git(&tree.path, &["add", "-A"]).unwrap();
        git(&tree.path, &["commit", "-m", "next"]).unwrap();
        next(true);
    }

    /// Run with `cargo test --release measure_worktrees -- --ignored --nocapture`.
    #[test]
    #[ignore = "prints timings"]
    fn measure_worktrees() {
        for files in [100, 3000] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("repo");
            std::fs::create_dir(&root).unwrap();
            let tree = sample(&root, files);
            std::fs::write(tree.path.join("d1/f1.txt"), "changed").unwrap();
            let time = |name: &str, run: &dyn Fn()| {
                let mut times: Vec<_> = (0..5)
                    .map(|_| {
                        let start = std::time::Instant::now();
                        run();
                        start.elapsed()
                    })
                    .collect();
                times.sort();
                println!("{files} files, {name}: {:?}", times[2]);
            };
            time("check", &|| tree.check().unwrap());
            time("fingerprint", &|| drop(tree.fingerprint().unwrap()));
            time("live patch", &|| drop(tree.live_patch().unwrap()));
            time("diff", &|| drop(tree.diff().unwrap()));
        }
    }
}
