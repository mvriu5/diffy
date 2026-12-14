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
    pub branch: String,
    pub base: String,
    pub start: String,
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
fn git(dir: &Path, args: &[&str]) -> Result<String> {
    git_index(dir, args, None)
}
fn git_index(dir: &Path, args: &[&str], index: Option<&Path>) -> Result<String> {
    let mut cmd = Command::new("git");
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
    let out = cmd
        .current_dir(dir)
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
        ])
        .args(args)
        .output()
        .map_err(|_| "Could not run Git. Check the folder and Git installation.")?;
    if !out.status.success() {
        return Err("Git operation failed. Check permissions, branch, remote and Git credentials.");
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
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
    pub fn check(&self) -> Result<()> {
        if !inspect(&self.path)?.name.eq_ignore_ascii_case(&self.name) {
            return Err("Origin changed. Reconnect this repository in Settings.");
        }
        Ok(())
    }
    pub fn create(&self, id: u64, generation: u64, requested: &str) -> Result<Tree> {
        self.check()?;
        let base = if requested.is_empty() {
            git(&self.path, &["symbolic-ref", "--short", "HEAD"])?
        } else {
            requested.into()
        };
        if base.starts_with('-') || base.is_empty() {
            return Err("Select a local base branch.");
        }
        git(&self.path, &["check-ref-format", "--branch", &base])?;
        let start = git(
            &self.path,
            &[
                "rev-parse",
                "--verify",
                &format!("refs/heads/{base}^{{commit}}"),
            ],
        )?;
        let id = format!("{id}-{generation}");
        let branch = format!("codex/gitboard-{id}");
        let path = dirs::data_local_dir()
            .ok_or("Missing application directory.")?
            .join("Gitboard/worktrees")
            .join(&id);
        self.create_at(path, base, branch, start)
    }
    fn create_at(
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
            project: self.clone(),
            path,
            branch,
            base,
            start,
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
    pub fn check(&self) -> Result<()> {
        self.project.check()?;
        if !self.path.join(".git").is_file()
            || !inspect(&self.path)?
                .name
                .eq_ignore_ascii_case(&self.project.name)
            || git(&self.path, &["symbolic-ref", "--short", "HEAD"])? != self.branch
            || git(
                &self.path,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )? != git(
                &self.project.path,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )?
        {
            return Err("Worktree or branch changed. Check the Git worktree before continuing.");
        }
        Ok(())
    }
    // Only rescan file contents when the dirty set or one of its files changes.
    pub(super) fn fingerprint(&self) -> Result<u64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let status = git(
            &self.path,
            &[
                "--no-optional-locks",
                "status",
                "--porcelain=v1",
                "-z",
                "--no-renames",
                "--untracked-files=all",
                "--branch",
            ],
        )?;
        let mut hash = DefaultHasher::new();
        status.hash(&mut hash);
        for entry in status.split_terminator('\0').skip(1) {
            if let Some(path) = entry.get(3..)
                && let Ok(meta) = self.path.join(path).symlink_metadata()
            {
                meta.len().hash(&mut hash);
                meta.modified().ok().hash(&mut hash);
            }
        }
        Ok(hash.finish())
    }
    pub(super) fn live_patch(&self) -> Result<(String, String)> {
        self.check()?;
        // Intent-to-add lets diff include new files without staging their contents.
        let temp = tempfile::tempdir().map_err(|_| "Cannot create a temporary Git index.")?;
        let path = temp.path().join("live");
        let index = Some(path.as_path());
        git_index(&self.path, &["read-tree", "HEAD"], index)?;
        git_index(
            &self.path,
            &["add", "--intent-to-add", "--ignore-removal", "--", "."],
            index,
        )?;
        let names = git_index(
            &self.path,
            &["diff", "--no-renames", "--name-only", "-z", "HEAD", "--"],
            index,
        )?;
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
            index,
        )?;
        Ok((names, patch))
    }
    pub fn diff(&self) -> Result<String> {
        self.check()?;
        // A temporary index includes untracked files without staging anything in the user's index.
        let temp = tempfile::tempdir().map_err(|_| "Cannot create a temporary Git index.")?;
        let index = temp.path().join("preview");
        git_index(&self.path, &["read-tree", "HEAD"], Some(&index))?;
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
        if preview.trim().is_empty() || self.diff()? != preview {
            return Err("Changes differ from preview. Refresh the diff first.");
        }
        git(&self.path, &["add", "-A", "--", "."])?;
        if self.staged(None)? != preview {
            return Err("Staged changes differ from preview. Review the diff again.");
        }
        git(&self.path, &["commit", "-m", msg])?;
        git(&self.path, &["rev-parse", "--short", "HEAD"])
    }
    pub fn push(&self) -> Result<String> {
        self.check()?;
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
        if head == self.start {
            return Err("No new commits to push.");
        }
        git(
            &self.path,
            &[
                "push",
                "--no-follow-tags",
                "--recurse-submodules=no",
                "--",
                &url,
                &format!("{head}:refs/heads/{}", self.branch),
            ],
        )?;
        Ok(head)
    }
    pub fn draft(
        &self,
        api: &api::Backend,
        title: &str,
        sha: &str,
        issue: Option<u64>,
    ) -> Result<String> {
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
        let mut payload = json!({"title":title,"head":self.branch,"base":self.base,"draft":true});
        if let Some(number) = issue {
            payload["body"] = json!(format!("Refs #{number}"));
        }
        let pr = api.json(&format!("/repos/{name}/pulls"), Some(payload))?;
        pr["html_url"]
            .as_str()
            .map(str::to_owned)
            .ok_or("Missing pull request URL.")
    }
    pub fn remove(&self) -> Result<()> {
        self.check()?;
        if !git(&self.path, &["status", "--porcelain", "--ignored"])?.is_empty() {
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
    fn isolated_repository_and_diff() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("source");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-b", "main"]).unwrap();
        git(&root, &["config", "user.email", "fixture@example.invalid"]).unwrap();
        git(&root, &["config", "user.name", "Gitboard Test"]).unwrap();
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
        tree.remove().unwrap();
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
}
