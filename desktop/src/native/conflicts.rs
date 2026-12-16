use super::Backend;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    path::Path,
    process::{Command, Output, Stdio},
};

const FAILED: &str = "Could not determine conflicting files. Check Git and repository access.";
type Result<T> = std::result::Result<T, &'static str>;

fn git(dir: &Path, args: &[&str], auth: Option<&str>) -> Result<Output> {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(target_os = "macos")]
    cmd.env(
        "PATH",
        format!(
            "/opt/homebrew/bin:/usr/local/bin:{}",
            std::env::var("PATH").unwrap_or_default()
        ),
    );
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(name);
        }
    }
    cmd.current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "https")
        .args([
            "-c",
            "http.followRedirects=false",
            "-c",
            "http.lowSpeedLimit=100",
            "-c",
            "http.lowSpeedTime=15",
            "-c",
            "gc.auto=0",
        ]);
    if let Some(auth) = auth {
        cmd.env("GITBOARD_AUTH", auth)
            .arg("--config-env=http.https://github.com/.extraHeader=GITBOARD_AUTH");
    }
    let out = cmd
        .args(args)
        .output()
        .map_err(|_| "Install Git 2.40 or newer to see conflict files.")?;
    if out.status.success() || (args.first() == Some(&"merge-tree") && out.status.code() == Some(1))
    {
        Ok(out)
    } else {
        Err(FAILED)
    }
}
// Read existing objects through an alternate. Keep merge results, config and
// merge drivers isolated from the checkout and its linked worktrees.
pub fn local_conflicts(objects: &str, format: &str, base: &str, head: &str) -> Result<String> {
    if objects.contains(['\n', '\r']) || !Path::new(objects).is_absolute() {
        return Err(FAILED);
    }
    let temp = tempfile::tempdir().map_err(|_| FAILED)?;
    let dir = temp.path();
    git(
        dir,
        &[
            "init",
            "--bare",
            "--template=",
            &format!("--object-format={format}"),
        ],
        None,
    )?;
    std::fs::write(dir.join("objects/info/alternates"), format!("{objects}\n"))
        .map_err(|_| FAILED)?;
    merge(dir, None, base, head, None)
}

fn merge(
    dir: &Path,
    ancestor: Option<&str>,
    base: &str,
    head: &str,
    auth: Option<&str>,
) -> Result<String> {
    let ancestor_arg = ancestor.map(|sha| format!("--merge-base={sha}"));
    let mut args = vec![
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        "-z",
    ];
    args.extend(ancestor_arg.as_deref());
    args.extend([base, head]);
    let output = git(dir, &args, auth)?;
    if ancestor.is_none() && output.status.success() {
        return Ok("No merge conflicts.".into());
    }
    let paths = output
        .stdout
        .split(|b| *b == 0)
        .skip(1)
        .take_while(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return Err("No conflict paths reported by Git. Refresh the pull request.");
    }
    Ok(paths.join("\n"))
}
impl Backend {
    pub fn conflict_paths(&self, repo: &str, base: &str, head: &str) -> Result<String> {
        let sha = |v: &str| v.len() == 40 && v.bytes().all(|c| c.is_ascii_hexdigit());
        if !sha(base)
            || !sha(head)
            || repo.split('/').count() != 2
            || !repo
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-/".contains(&c))
        {
            return Err(FAILED);
        }
        let comparison = self.json(
            &format!("/repos/{repo}/compare/{base}...{head}?per_page=1"),
            None,
        )?;
        let ancestor = comparison["merge_base_commit"]["sha"]
            .as_str()
            .filter(|v| sha(v))
            .ok_or(FAILED)?;
        // Isolate Git from the user's checkout. Fetch three trees and let Git request
        // only the blobs needed for the merge. No credentials in arguments or config.
        let temp = tempfile::tempdir().map_err(|_| FAILED)?;
        let dir = temp.path();
        let auth = format!(
            "Authorization: Basic {}",
            STANDARD.encode(format!("x-access-token:{}", self.token))
        );
        git(dir, &["init", "--bare", "--template="], None)?;
        git(
            dir,
            &[
                "remote",
                "add",
                "origin",
                &format!("https://github.com/{repo}.git"),
            ],
            None,
        )?;
        git(dir, &["config", "remote.origin.promisor", "true"], None)?;
        git(
            dir,
            &["config", "remote.origin.partialclonefilter", "blob:none"],
            None,
        )?;
        git(
            dir,
            &[
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                "--depth=1",
                "--filter=blob:none",
                "origin",
                ancestor,
                base,
                head,
            ],
            Some(&auth),
        )?;
        merge(dir, Some(ancestor), base, head, Some(&auth))
    }
}
#[test]
fn lists_conflicts_not_every_changed_file() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let run = |args: &[&str]| git(p, args, None).unwrap();
    run(&["init", "--template="]);
    let commit = |value: &str| {
        std::fs::write(p.join("name with spaces.txt"), value).unwrap();
        run(&["add", "."]);
        run(&[
            "-c",
            "user.email=test@example.org",
            "-c",
            "user.name=Test",
            "commit",
            "-m",
            "fixture",
        ]);
        String::from_utf8(run(&["rev-parse", "HEAD"]).stdout)
            .unwrap()
            .trim()
            .to_owned()
    };
    let ancestor = commit("start\n");
    let base = commit("base\n");
    run(&["checkout", "--detach", &ancestor]);
    std::fs::write(p.join("clean.txt"), "clean").unwrap();
    let head = commit("head\n");
    let objects = String::from_utf8(
        run(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ])
        .stdout,
    )
    .unwrap();
    let format = String::from_utf8(run(&["rev-parse", "--show-object-format"]).stdout).unwrap();
    let preview = |a, b| local_conflicts(objects.trim(), format.trim(), a, b).unwrap();
    let before = run(&["count-objects"]).stdout;
    assert_eq!(preview(&base, &head), "name with spaces.txt");
    assert_eq!(preview(&ancestor, &head), "No merge conflicts.");
    assert_eq!(run(&["count-objects"]).stdout, before);
    assert_eq!(
        merge(p, Some(&ancestor), &base, &head, None).unwrap(),
        "name with spaces.txt"
    );
}
