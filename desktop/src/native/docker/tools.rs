use super::*;
use engine::{valid_id, valid_volume};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
};
type ResultText = std::result::Result<String, String>;

#[derive(Clone)]
pub(super) enum Work {
    Compose(&'static str, String),
    Export(String, PathBuf),
    Import(String, PathBuf),
    Files(String, String),
    Reveal(String),
    NetworkInfo(String),
    Create(String),
    Remove(String),
    Builder(&'static str),
    #[cfg(windows)]
    Service(&'static str),
    Usage,
    CleanImages,
    CleanCache,
}

pub(super) fn tail(s: &str, limit: usize) -> String {
    s[s.floor_char_boundary(s.len().saturating_sub(limit))..]
        .trim()
        .to_owned()
}

fn name_ok(name: &str) -> bool {
    valid_volume(name) && name.len() < 128
}
pub(super) fn custom(name: &str) -> bool {
    name_ok(name) && !matches!(name, "none" | "host" | "bridge" | "default")
}

impl Work {
    pub(super) fn title(&self) -> &'static str {
        match self {
            Self::Compose("up", _) => "Up",
            Self::Compose("down", _) => "Down",
            Self::Compose(..) => "Rebuild",
            Self::Export(..) => "Export TAR",
            Self::Import(..) => "Import TAR",
            Self::Files(..) => "List files",
            Self::Reveal(_) => "Reveal values",
            Self::NetworkInfo(_) => "Network details",
            Self::Create(_) => "Create network",
            Self::Remove(_) => "Remove network",
            Self::Builder("start") => "Start builder",
            Self::Builder("stop") => "Stop builder",
            Self::Builder(_) => "Restart builder",
            #[cfg(windows)]
            Self::Service("start") => "Start service",
            #[cfg(windows)]
            Self::Service("stop") => "Stop service",
            #[cfg(windows)]
            Self::Service(_) => "Restart service",
            Self::Usage => "Disk usage",
            Self::CleanImages => "Clean dangling images",
            Self::CleanCache => "Clean build cache",
        }
    }
    pub(super) fn destructive(&self) -> bool {
        matches!(
            self,
            Self::Compose("down", _) | Self::Remove(_) | Self::CleanImages | Self::CleanCache
        )
    }
    pub(super) fn warning(&self) -> &'static str {
        match self {
            Self::Compose("down", _) => {
                "Remove the project's containers and networks. Writable container layers will be lost. Named volumes are kept."
            }
            Self::Compose(..) => {
                "Use only trusted Compose files. Hatch runs as root and may build images, mount host paths and recreate containers. Changes in writable layers can be lost."
            }
            Self::Export(..) => {
                "Stop writers first for a consistent backup. Uses BusyBox 1.37 with a read-only volume and no network. The unencrypted archive may contain secrets. Existing files are never replaced."
            }
            Self::Import(..) => {
                "Use only trusted TAR archives. Extract with BusyBox 1.37 without network access into a new volume. A failed import can leave a partial volume."
            }
            Self::Files(..) => "Run ls inside the running container. Only use trusted containers.",
            Self::Reveal(_) => {
                "Environment values may contain credentials. They will be visible until you close these details."
            }
            Self::Create(_) => "Create a local bridge network in Hatch.",
            Self::Remove(_) => "Delete this network. Disconnect its containers first.",
            Self::Builder(_) => {
                "Control the dedicated Hatch BuildKit service. Stopping or restarting interrupts active builds."
            }
            #[cfg(windows)]
            Self::Service(_) => {
                "Control the Windows Hatch background service for all clients. Containers keep running."
            }
            Self::CleanImages => {
                "Remove untagged, unused images in Hatch. Volumes and containers are kept."
            }
            Self::CleanCache => {
                "Delete reclaimable cache in Hatch BuildKit. Future builds may need to download layers again."
            }
            _ => "Read local resource details.",
        }
    }
    pub(super) fn execute(
        &self,
        engine: &Engine,
        mut run: impl FnMut(&[&str], u64) -> ResultText,
    ) -> ResultText {
        match self {
            Self::Compose(op, path) => {
                let file = engine.build_path(path)?;
                let (dir, _) = file.rsplit_once('/').ok_or("Choose a Compose file.")?;
                let mut args = vec![
                    "compose",
                    "--project-directory",
                    dir,
                    "--file",
                    file.as_str(),
                ];
                match *op {
                    "up" => args.extend(["up", "--detach"]),
                    "down" => args.push("down"),
                    "rebuild" => args.extend(["up", "--build", "--detach"]),
                    _ => return Err("Invalid Compose command.".into()),
                }
                run(&args, 1800)
            }
            Self::Files(id, path) if valid_id(id) && path.starts_with('/') => {
                let listing = run(&["exec", id, "ls", "-1Ap", path], 20)?;
                Ok(listing.lines().take(500).collect::<Vec<_>>().join("\n"))
            }
            Self::Reveal(id) => inspect(id, true, run),
            Self::Create(n) if custom(n) => run(&["network", "create", n], 30),
            Self::Remove(n) if custom(n) => run(&["network", "rm", n], 30),
            Self::NetworkInfo(n) if name_ok(n) => run(&["network", "inspect", n], 15),
            Self::Builder("restart") => {
                if run(&["builder", "status"], 8).is_ok() {
                    run(&["builder", "stop"], 30)?;
                }
                run(&["builder", "start"], 30)
            }
            Self::Builder(op @ ("start" | "stop")) => run(&["builder", op], 30),
            #[cfg(windows)]
            Self::Service(op) => service(op),
            Self::Usage => run(&["system", "df"], 90),
            Self::CleanImages => run(&["image", "prune", "--force"], 120),
            Self::CleanCache => clean_cache(),
            Self::Export(n, path) if name_ok(n) => {
                run(&["volume", "inspect", n], 15)?;
                archive(engine, n, path, false)
            }
            Self::Import(n, path) if name_ok(n) => {
                if !path.is_file() {
                    return Err("Select a TAR file.".into());
                }
                let names = run(&["volume", "ls", "-q"], 15)?;
                if names.lines().any(|v| v.trim() == n) {
                    return Err("Choose a new volume name.".into());
                }
                run(&["volume", "create", n], 30)?;
                archive(engine, n, path, true)
            }
            _ => Err("Use a valid resource name or an absolute container path.".into()),
        }
    }
}

pub(super) fn inspect(
    id: &str,
    reveal: bool,
    mut run: impl FnMut(&[&str], u64) -> ResultText,
) -> ResultText {
    if !valid_id(id) {
        return Err("Invalid container ID.".into());
    }
    let raw = run(&["container", "inspect", id], 15)?;
    let data: V = serde_json::from_str(&raw).map_err(|_| "Invalid Hatch inspection.")?;
    let item = data.get(0).ok_or("No container found.")?;
    let env = nodes(&item["Config"]["Env"])
        .iter()
        .filter_map(V::as_str)
        .map(|pair| {
            if reveal {
                pair.to_owned()
            } else {
                format!("{}=••••", pair.split('=').next().unwrap_or_default())
            }
        })
        .collect::<Vec<_>>();
    let health = item["State"]["Health"]["Status"]
        .as_str()
        .unwrap_or("Not reported");
    let mounts = nodes(&item["Mounts"])
        .iter()
        .map(|m| {
            format!(
                "{} → {} ({})",
                text(m, "Source"),
                text(m, "Destination"),
                if m["RW"] == false { "ro" } else { "rw" }
            )
        })
        .collect::<Vec<_>>();
    Ok(format!(
        "Health · {health}\nHealth check · {}\n\nMounts\n{}\n\nEnvironment\n{}",
        if item["Config"]["Healthcheck"].is_null() {
            "Not reported"
        } else {
            "Configured"
        },
        mounts.join("\n"),
        env.join("\n")
    ))
}

pub(super) fn services(engine: &Engine) -> String {
    let builder = if engine.run(&["builder", "status"], 8).is_ok() {
        "running"
    } else {
        "stopped or unavailable"
    };
    #[cfg(windows)]
    let prefix = if engine::direct_core() {
        "Hatch Core via WSL · "
    } else if daemon_ready() {
        "Service running · "
    } else {
        "Service unavailable · "
    };
    #[cfg(not(windows))]
    let prefix = "";
    format!("{prefix}BuildKit {builder}")
}

#[cfg(windows)]
fn daemon_ready() -> bool {
    engine::binary()
        .is_some_and(|p| Engine::capture(Command::new(p), &["client", "native"], 4).is_ok())
}

#[cfg(windows)]
fn service(op: &str) -> ResultText {
    use std::os::windows::process::CommandExt;
    let path = engine::binary().ok_or("Hatch missing.")?;
    if op == "stop" || (op == "restart" && daemon_ready()) {
        Engine::capture(Command::new(&path), &["client", "shutdown"], 10)?;
        for _ in 0..20 {
            if !daemon_ready() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if daemon_ready() {
            return Err("Hatch service did not stop.".into());
        }
    }
    if op != "stop" && !daemon_ready() {
        Command::new(path)
            .arg("daemon")
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(200));
            if daemon_ready() {
                return Ok(String::new());
            }
        }
        return Err("Hatch service did not respond.".into());
    }
    Ok(String::new())
}

// Hatch reserves the builder subcommand for service control. Never fall back
// to a system-wide BuildKit socket.
fn clean_cache() -> ResultText {
    const TOOL: &str = "/opt/hatch/tools-2.4.4/bin/buildctl";
    #[cfg(windows)]
    let cmd = {
        let mut c = Command::new("wsl.exe");
        c.args(["-d", "Ubuntu", "-u", "root", "--exec", TOOL]);
        c
    };
    #[cfg(not(windows))]
    let cmd = Command::new(TOOL);
    Engine::capture(
        cmd,
        &[
            "--addr",
            "unix:///run/hatch-buildkit/buildkitd.sock",
            "prune",
        ],
        300,
    )
}

// Mount only the archive file. WSL stdin can truncate binary streams, and
// pulling a missing image can mix progress messages into stdout.
fn archive(engine: &Engine, name: &str, path: &std::path::Path, import: bool) -> ResultText {
    let mut cmd = engine.command()?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mount = format!(
        "type=volume,source={name},target=/data,volume-nocopy{}",
        if import { "" } else { ",readonly" }
    );
    cmd.args([
        "run",
        "--rm",
        "--pull=missing",
        "--network=none",
        "--read-only",
        "--security-opt=no-new-privileges",
        "--mount",
        &mount,
        "--entrypoint=/bin/tar",
    ]);
    let temp = if import {
        None
    } else {
        if path.exists() {
            return Err("Choose a new archive filename.".into());
        }
        let file = tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid archive path.")?)
            .map_err(|e| e.to_string())?;
        Some(file)
    };
    let host = temp.as_ref().map_or(path, |file| file.path());
    let source = engine.build_path(host.to_str().ok_or("Invalid archive path.")?)?;
    if source.contains([',', '"', '\n', '\r']) {
        return Err("Choose an archive path without commas, quotes or line breaks.".into());
    }
    let archive = format!(
        "type=bind,source={source},target=/archive.tar{}",
        if import { ",readonly" } else { "" }
    );
    cmd.args(["--mount", &archive])
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    let output = cmd
        .args([
            "busybox:1.37",
            "-C",
            "/data",
            if import { "-xpkf" } else { "-cf" },
            "/archive.tar",
        ])
        .args(if import { &[][..] } else { &["."][..] })
        .stderr(Stdio::piped())
        .spawn()
        .and_then(|c| c.wait_with_output())
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "Archive transfer failed. {}",
            tail(&String::from_utf8_lossy(&output.stderr), 600)
        ));
    }
    if let Some(file) = temp {
        file.as_file().sync_all().map_err(|e| e.to_string())?;
        file.persist_noclobber(path).map_err(|e| e.to_string())?;
    }
    Ok(String::new())
}

impl Board {
    pub(super) fn choose_hatch_file(&mut self, op: &'static str, cx: &mut Context<Self>) {
        let name = self.docker.resource.trim().to_owned();
        if op == "import" && !name_ok(&name) {
            self.docker.notice = Some(Err("Enter a new volume name first.".into()));
            cx.notify();
            return;
        }
        let generation = self.docker.generation;
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                if op == "import" {
                    "Choose TAR archive"
                } else {
                    "Choose Compose YAML"
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |b, cx| {
                if !b.docker_visible()
                    || b.docker.tab != Tab::Tools
                    || b.docker.generation != generation
                {
                    return;
                }
                let file = path.display().to_string();
                let (work, target) = if op == "import" {
                    (Work::Import(name.clone(), path), format!("{file} → {name}"))
                } else {
                    (Work::Compose(op, file.clone()), file)
                };
                b.ask_docker(Action::Work(work), target, cx);
            });
        })
        .detach();
    }
    pub(super) fn export_hatch(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
            return;
        };
        let generation = self.docker.generation;
        let pick = cx.prompt_for_new_path(&dir, Some(&format!("{name}.tar")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = pick.await else {
                return;
            };
            let _ = this.update(cx, |b, cx| {
                if !b.docker_visible()
                    || b.docker.tab != Tab::Volumes
                    || b.docker.generation != generation
                {
                    return;
                }
                let target = format!("{name} → {}", path.display());
                b.ask_docker(Action::Work(Work::Export(name, path)), target, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    #[ignore = "requires Hatch and BusyBox in Ubuntu, creates temporary native resources"]
    fn live_hatch_roundtrip() {
        let dir = tempfile::Builder::new()
            .prefix("diffycheck")
            .tempdir_in(std::env::current_dir().unwrap())
            .unwrap();
        let name = dir
            .path()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_ascii_lowercase();
        let file = dir.path().join("compose.yaml");
        let archive = dir.path().join("sample.tar");
        let restored = format!("{name}-restored");
        let volume = format!("{name}-source");
        let engine = Engine::Hatch;
        let exec = |work| engine.execute(&Action::Work(work));
        let compose = |op| exec(Work::Compose(op, file.display().to_string()));
        std::fs::write(&file,format!("services:\n  probe:\n    image: busybox:1.37\n    container_name: {name}\n    network_mode: none\n    command: ['sleep','180']\n    environment: ['DIFFY_CHECK=sample']\n")).unwrap();
        let names = engine.run(&["volume", "ls", "-q"], 15).unwrap();
        assert!(!names.lines().any(|v| v == volume || v == restored));
        let result = (|| -> ResultText {
            compose("up")?;
            let id = engine.run(&["container", "inspect", "--format", "{{.Id}}", &name], 15)?;
            let id = id.trim().to_owned();
            let masked = engine.execute(&Action::Inspect(Tab::Containers, id.clone()))?;
            let listing = exec(Work::Files(id, "/".into()))?;
            if !masked.contains("DIFFY_CHECK=")
                || masked.contains("sample")
                || !listing.contains("bin")
            {
                return Err("Missing container details".into());
            }
            engine.run(&["volume", "create", &volume], 20)?;
            engine.run(
                &[
                    "run",
                    "--rm",
                    "--network=none",
                    "-v",
                    &format!("{volume}:/data"),
                    "busybox:1.37",
                    "cp",
                    "/bin/busybox",
                    "/data/probe",
                ],
                60,
            )?;
            exec(Work::Export(volume.clone(), archive.clone()))?;
            exec(Work::Import(restored.clone(), archive))?;
            engine.run(
                &[
                    "run",
                    "--rm",
                    "--network=none",
                    "-v",
                    &format!("{restored}:/data:ro"),
                    "busybox:1.37",
                    "cmp",
                    "/bin/busybox",
                    "/data/probe",
                ],
                60,
            )
        })();
        let down = compose("down");
        for v in [volume, restored] {
            if engine
                .run(&["volume", "ls", "-q"], 15)
                .unwrap()
                .lines()
                .any(|line| line == v)
            {
                engine.execute(&Action::RemoveVolume(v)).unwrap();
            }
        }
        result.unwrap();
        down.unwrap();
    }
    #[test]
    fn compose_keeps_paths_together_and_preserves_volumes() {
        let (path, dir) = if cfg!(windows) {
            ("C:/my project/compose.yaml", "/mnt/c/my project")
        } else {
            ("/my project/compose.yaml", "/my project")
        };
        for (verb, expected) in [
            ("up", vec!["up", "--detach"]),
            ("down", vec!["down"]),
            ("rebuild", vec!["up", "--build", "--detach"]),
        ] {
            Work::Compose(verb, path.into())
                .execute(&Engine::Hatch, |args, _| {
                    assert_eq!(args[..4], ["compose", "--project-directory", dir, "--file"]);
                    assert_eq!(args[4], format!("{dir}/compose.yaml"));
                    assert_eq!(args[5..], expected);
                    Ok(String::new())
                })
                .unwrap();
        }
    }
    #[test]
    fn invalid_targets_never_run() {
        for w in [
            Work::Remove("bridge".into()),
            Work::Create("--help".into()),
            Work::Files("0123456789ab".into(), "-R".into()),
            Work::Reveal("bad".into()),
        ] {
            assert!(w.execute(&Engine::Hatch, |_, _| panic!()).is_err());
        }
    }
    #[test]
    fn existing_volume_is_never_imported_over() {
        let file = tempfile::NamedTempFile::new().unwrap();
        assert!(
            Work::Import("db".into(), file.path().into())
                .execute(&Engine::Hatch, |args, _| {
                    assert_eq!(args, ["volume", "ls", "-q"]);
                    Ok("db\n".into())
                })
                .is_err()
        );
    }
    #[test]
    fn inspection_masks_environment_by_default() {
        let value=inspect("0123456789ab",false,|_,_|Ok(r#"[{"Config":{"Env":["KEY=private=value"]},"State":{"Health":{"Status":"healthy"}}}]"#.into())).unwrap();
        assert!(value.contains("KEY=") && value.contains("healthy") && !value.contains("private"));
    }
}
