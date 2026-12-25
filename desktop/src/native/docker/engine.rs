use super::*;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

type Output<T> = std::result::Result<T, String>;

#[cfg(windows)]
static DIRECT_CORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
pub(super) fn direct_core() -> bool {
    DIRECT_CORE.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(windows)]
fn core_command() -> Command {
    // Same distribution, user and installed worker as Hatch for Windows.
    let mut cmd = Command::new(r"C:\Windows\System32\wsl.exe");
    cmd.args([
        "-d",
        "Ubuntu",
        "-u",
        "root",
        "--exec",
        "/opt/hatch/hatch-core-linux",
    ]);
    if std::env::var_os("HATCH_CORE_ONLY").as_deref() == Some(std::ffi::OsStr::new("1")) {
        cmd.arg("--core-only");
    }
    cmd
}

#[cfg(windows)]
fn blocked_native_launch(cmd: &Command, error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(4551)
        && cmd.get_args().next() == Some(std::ffi::OsStr::new("native"))
        && std::path::Path::new(cmd.get_program()).file_name()
            == Some(std::ffi::OsStr::new("hatch.exe"))
        && std::env::var_os("HATCH_LINUX").is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn only_blocked_native_launches_use_direct_core() {
        let blocked = std::io::Error::from_raw_os_error(4551);
        let mut cmd = Command::new("hatch.exe");
        cmd.args(["native", "ps"]);
        assert_eq!(
            blocked_native_launch(&cmd, &blocked),
            std::env::var_os("HATCH_LINUX").is_none()
        );
        assert!(!blocked_native_launch(
            &cmd,
            &std::io::Error::from_raw_os_error(5)
        ));
        assert!(!blocked_native_launch(
            Command::new("hatch.exe").arg("client"),
            &blocked
        ));
        assert!(!blocked_native_launch(&core_command(), &blocked));
    }

    #[test]
    fn only_installed_hatch_is_eligible() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("hatch.exe");
        assert_eq!(select_binary([path.clone()]), None);
        std::fs::write(root.path().join("docker.exe"), b"").unwrap();
        assert_eq!(select_binary([path.clone()]), None);
        std::fs::write(&path, b"").unwrap();
        assert_eq!(select_binary([path.clone()]), Some(path));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Hatch in Ubuntu"]
    fn hatch_inventory() {
        check_inventory(Engine::Hatch);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires the Hatch Windows daemon"]
    fn hatch_daemon_matches_cli() {
        let direct = daemon_inventory().expect("Hatch not running");
        let cli = Engine::Hatch
            .run(&["ps", "-a", "--no-trunc", "--format", "{{json .}}"], 15)
            .unwrap();
        let expected = rows(&cli).unwrap();
        assert_eq!(direct.len(), expected.len());
        for row in direct {
            assert!(
                expected
                    .iter()
                    .any(|v| v["ID"] == row["ID"] && v["Names"] == row["Names"])
            );
        }
    }

    #[cfg(windows)]
    fn check_inventory(engine: Engine) {
        for tab in [Tab::Containers, Tab::Images, Tab::Volumes, Tab::Tools] {
            let data = engine.snapshot(tab, None).unwrap();
            if let Some(item) = data.items.first()
                && matches!(tab, Tab::Images | Tab::Volumes)
            {
                let key = if tab == Tab::Images { "ID" } else { "Name" };
                let info = engine
                    .execute(&Action::Inspect(tab, text(item, key).into()))
                    .unwrap();
                assert!(info.lines().count() > 2);
            }
            assert!(data.warning.is_none(), "{:?}", data.warning);
            eprintln!(
                "{tab:?}: {} records, {} stats, {} linked volumes, {} projects",
                data.items.len(),
                data.stats.len(),
                data.mounts.len(),
                groups(&data.items).len()
            );
            for item in &data.items {
                match tab {
                    Tab::Tools => assert!(item["Name"].is_string()),
                    Tab::Containers => {
                        assert!(valid_id(text(item, "ID")));
                        assert!(item["Names"].is_string());
                        assert!(item["Command"].is_null());
                    }
                    Tab::Images => assert!(!image_ref(item).is_empty()),
                    Tab::Volumes => {
                        assert!(valid_volume(text(item, "Name")));
                        assert!(item["Size"].is_string());
                    }
                }
            }
        }
    }

    #[test]
    fn compose_groups_and_named_mounts_are_exact() {
        let rows = containers("{\"ID\":\"0123456789ab\",\"Names\":\"demo-1\",\"State\":\"running\"}\t\"demo\"\t\"/work/demo\"\t\"web\"\n{\"Names\":\"other\"}\t\"\"\t\"\"\t\"\"").unwrap();
        let projects = groups(&rows);
        assert_eq!(projects.len(), 1);
        assert!(running(projects["demo"][0]));
        assert_eq!(projects["demo"][0]["Service"], "web");
        let mut data = Snapshot::default();
        collect_mounts(
            &mut data,
            "\"/demo-1\"\t[{\"Type\":\"volume\",\"Name\":\"db\",\"Destination\":\"/data\"},{\"Type\":\"bind\",\"Destination\":\"/app\"}]",
        );
        assert_eq!(data.mounts["db"], ["demo-1 → /data"]);
        assert_eq!(data.mounts.len(), 1);
    }

    #[test]
    fn commands_target_exact_resources_without_executing_them() {
        let engine = Engine::Hatch;
        let mut commands = Vec::new();
        for action in [
            Action::Containers("start", vec!["0123456789ab".into(), "123456789abc".into()]),
            Action::Containers("stop", vec!["123456789abc".into()]),
            Action::Containers("restart", vec!["0123456789ab".into()]),
            Action::Containers("rm", vec!["0123456789ab".into()]),
            Action::Build("demo:v1".into(), "C:/folder with spaces".into()),
            Action::Pull("demo:v2".into()),
            Action::RemoveImage("demo:v1".into()),
            Action::RemoveVolume("db".into()),
            Action::Browse("cache".into()),
        ] {
            engine
                .execute_with(&action, |args, _| {
                    commands.push(args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>());
                    Ok(String::new())
                })
                .unwrap();
        }
        assert_eq!(
            commands[0],
            ["container", "start", "0123456789ab", "123456789abc"]
        );
        assert_eq!(commands[1], ["container", "stop", "123456789abc"]);
        assert_eq!(commands[2][1], "restart");
        assert_eq!(commands[3], ["container", "rm", "0123456789ab"]);
        assert_eq!(
            commands[4],
            [
                "build",
                "--tag",
                "demo:v1",
                "--",
                if cfg!(windows) {
                    "/mnt/c/folder with spaces"
                } else {
                    "C:/folder with spaces"
                }
            ]
        );
        assert_eq!(commands[5], ["pull", "--", "demo:v2"]);
        assert_eq!(commands[6], ["image", "rm", "--", "demo:v1"]);
        assert_eq!(commands[7], ["volume", "rm", "--", "db"]);
        assert_eq!(commands[8], ["volume", "inspect", "cache"]);
        assert!(
            commands[9]
                .iter()
                .any(|arg| arg.contains("source=cache,target=/data,readonly"))
        );
        assert!(!commands.iter().flatten().any(|arg| arg == "--force"));
    }

    #[test]
    fn resource_arguments_are_validated() {
        assert!(valid_image("registry:5000/org/app:v2"));
        assert!(!valid_image("--all"));
        assert!(!valid_image("image; echo"));
        assert!(!valid_id("bad id"));
        assert!(!valid_volume("a,target=/tmp"));
        assert_eq!(
            image_ref(&json!({"Repository":"<none>","Tag":"<none>","ID":"sha256:abc"})),
            "sha256:abc"
        );
        assert!(Action::RemoveVolume("db".into()).destructive());
        assert!(Action::Containers("rm", vec![]).destructive());
        assert!(!Action::Containers("stop", vec![]).destructive());
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Engine {
    #[default]
    Hatch,
}

fn select_binary(
    candidates: impl IntoIterator<Item = std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    candidates
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
}

pub(super) fn binary() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        let adjacent = std::env::current_exe()
            .ok()
            .map(|p| p.with_file_name("hatch.exe"));
        let installed = dirs::data_local_dir().map(|p| p.join("Hatch").join("hatch.exe"));
        select_binary([adjacent, installed].into_iter().flatten())
    }
    #[cfg(not(windows))]
    select_binary([std::path::PathBuf::from("/opt/hatch/hatch-core-linux")])
}

impl Engine {
    pub fn name(&self) -> &str {
        "Hatch Core"
    }

    pub(super) fn command(&self) -> Output<Command> {
        #[cfg(windows)]
        if direct_core() {
            return Ok(core_command());
        }
        let path = binary().ok_or_else(|| "Hatch is not installed.".to_owned())?;
        #[cfg(windows)]
        {
            let mut cmd = Command::new(path);
            cmd.arg("native");
            Ok(cmd)
        }
        #[cfg(not(windows))]
        Ok(Command::new(path))
    }

    pub(super) fn run(&self, args: &[&str], timeout: u64) -> Output<String> {
        Self::capture(self.command()?, args, timeout)
    }

    pub(super) fn capture(mut cmd: Command, args: &[&str], timeout: u64) -> Output<String> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let child = cmd
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        // Only retry a blocked launch. Once a child starts, replaying a command
        // could perform a container operation twice.
        #[cfg(windows)]
        if matches!(&child, Err(e) if blocked_native_launch(&cmd, e)) {
            let output = Self::capture(core_command(), args, timeout).map_err(|e| {
                format!("Windows blocked hatch.exe (4551). Direct Hatch Core in Ubuntu: {e}")
            })?;
            DIRECT_CORE.store(true, std::sync::atomic::Ordering::Relaxed);
            return Ok(output);
        }
        let mut child = child.map_err(|e| format!("Cannot start Hatch. {e}"))?;
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let out = std::thread::spawn(move || read_pipe(stdout));
        let err = std::thread::spawn(move || read_pipe(stderr));
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) if start.elapsed().as_secs() < timeout => {
                    std::thread::sleep(Duration::from_millis(40))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("Hatch timed out. Check the engine and refresh.".into());
                }
            }
        };
        let stdout = out.join().map_err(|_| "Cannot read Hatch output.")??;
        let stderr = err.join().map_err(|_| "Cannot read Hatch errors.")??;
        let build = args.first() == Some(&"build") || args.contains(&"--build");
        if !status.success() {
            if build {
                return Err(tools::tail(&format!("{stdout}\n{stderr}"), 12000));
            }
            let reason = if stderr.trim().is_empty() {
                &stdout
            } else {
                &stderr
            };
            return Err(format!(
                "Hatch failed. {}",
                reason.trim().chars().take(550).collect::<String>()
            ));
        }
        if args.first() == Some(&"logs") {
            let mut lines: Vec<_> = stdout.lines().chain(stderr.lines()).collect();
            lines.sort_by_key(|line| line.split_whitespace().next().unwrap_or_default());
            return Ok(lines.join("\n"));
        }
        if build {
            return Ok(tools::tail(&format!("{stdout}\n{stderr}"), 12000));
        }
        Ok(stdout)
    }

    fn resolve(&self) -> Output<Self> {
        binary()
            .map(|_| Self::Hatch)
            .ok_or_else(|| "Hatch is not installed.".to_string())
    }

    fn capacity(&self) -> Capacity {
        // Read capacity from Hatch.
        // Cache failed lookups too so a missing field never stalls every poll.
        let info = self
            .run(&["info", "--format", "{{.NCPU}} {{.MemTotal}}"], 3)
            .unwrap_or_default();
        let mut fields = info.split_whitespace();
        let mut next = || {
            fields
                .next()?
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .map(|n| n as f64)
        };
        Capacity {
            checked: Instant::now(),
            cpu: next().map(|cores| cores * 100.),
            ram: next(),
        }
    }

    pub fn snapshot(&self, tab: Tab, cached: Option<(Engine, Capacity)>) -> Output<Snapshot> {
        let engine = self.resolve()?;
        let mut data = Snapshot {
            engine: engine.clone(),
            ..Default::default()
        };
        match tab {
            Tab::Tools => {
                data.services = tools::services(self);
                match engine
                    .run(&["network", "ls", "--format", "{{json .}}"], 15)
                    .and_then(|s| rows(&s))
                {
                    Ok(v) => data.items = v,
                    Err(e) => data.warning = Some(e),
                }
            }
            Tab::Containers => {
                let format = r#"{{json .}}	{{json (.Label "com.docker.compose.project")}}	{{json (.Label "com.docker.compose.project.working_dir")}}	{{json (.Label "com.docker.compose.service")}}"#;
                #[cfg(windows)]
                let direct = if direct_core() {
                    None
                } else {
                    daemon_inventory()
                };
                #[cfg(not(windows))]
                let direct: Option<Vec<V>> = None;
                data.items = match direct {
                    Some(items) => items,
                    None => {
                        let raw =
                            engine.run(&["ps", "-a", "--no-trunc", "--format", format], 15)?;
                        containers(&raw)?
                    }
                };
                if data.items.iter().any(running) {
                    data.capacity = cached
                        .filter(|(source, c)| {
                            *source == engine && c.checked.elapsed() < Duration::from_secs(60)
                        })
                        .map(|(_, c)| c)
                        .or_else(|| Some(engine.capacity()));
                    match engine
                        .run(
                            &[
                                "stats",
                                "--no-stream",
                                "--no-trunc",
                                "--format",
                                "{{json .}}",
                            ],
                            12,
                        )
                        .and_then(|s| rows(&s))
                    {
                        Ok(stats) => {
                            for stat in stats {
                                data.stats.insert(text(&stat, "Name").to_owned(), stat);
                            }
                        }
                        Err(e) => data.warning = Some(e),
                    }
                }
            }
            Tab::Images => {
                data.items = rows(&engine.run(
                    &[
                        "image",
                        "ls",
                        "-a",
                        "--no-trunc",
                        "--digests",
                        "--format",
                        "{{json .}}",
                    ],
                    20,
                )?)?
            }
            Tab::Volumes => {
                let raw = engine.run(&["system", "df", "-v", "--format", "{{json .}}"], 90)?;
                let df: V =
                    serde_json::from_str(&raw).map_err(|_| "Invalid Hatch disk usage response.")?;
                data.items = nodes(&df["Volumes"]).to_vec();
                let ids = engine.run(&["ps", "-aq", "--no-trunc"], 15)?;
                for batch in ids
                    .lines()
                    .filter(|id| valid_id(id))
                    .collect::<Vec<_>>()
                    .chunks(60)
                {
                    let mut args = vec![
                        "container",
                        "inspect",
                        "--format",
                        r#"{{json .Name}}	{{json .Mounts}}"#,
                    ];
                    args.extend_from_slice(batch);
                    match engine.run(&args, 20) {
                        Ok(mounts) => collect_mounts(&mut data, &mounts),
                        Err(e) => data.warning = Some(e),
                    }
                }
            }
        }
        Ok(data)
    }

    pub fn logs(&self, id: &str) -> Output<String> {
        if !valid_id(id) {
            return Err("Invalid container ID.".into());
        }
        self.run(&["logs", "--tail", "120", "--timestamps", id], 12)
            .map(|s| {
                s.lines()
                    .rev()
                    .take(120)
                    .map(|line| line.chars().take(500).collect::<String>())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
    }

    pub fn execute(&self, action: &Action) -> Output<String> {
        self.execute_with(action, |args, timeout| self.run(args, timeout))
    }

    fn execute_with(
        &self,
        action: &Action,
        mut run: impl FnMut(&[&str], u64) -> Output<String>,
    ) -> Output<String> {
        match action {
            Action::Work(work) => return work.execute(self, run),
            Action::Containers(verb, ids) => {
                if ids.is_empty() || !ids.iter().all(|id| valid_id(id)) {
                    return Err("Invalid container selection.".into());
                }
                let mut args = vec!["container", verb];
                args.extend(ids.iter().map(String::as_str));
                run(&args, 180)?;
            }
            Action::RemoveImage(name) => {
                run(&["image", "rm", "--", name], 45)?;
            }
            Action::RemoveVolume(name) => {
                run(&["volume", "rm", "--", name], 45)?;
            }
            Action::Pull(name) => {
                run(&["pull", "--", name], 900)?;
            }
            Action::Build(name, path) => {
                let folder = self.build_path(path)?;
                return run(&["build", "--tag", name, "--", &folder], 1800);
            }
            Action::Inspect(Tab::Images, id) => {
                return run(
                    &[
                        "image",
                        "inspect",
                        "--format",
                        r#"Created: {{.Created}}
Platform: {{.Os}}/{{.Architecture}}
Tags: {{json .RepoTags}}
Size: {{.Size}}"#,
                        id,
                    ],
                    15,
                );
            }
            Action::Inspect(Tab::Volumes, name) => {
                if !valid_volume(name) {
                    return Err("Invalid volume".into());
                }
                return run(
                    &[
                        "volume",
                        "inspect",
                        "--format",
                        r#"Name: {{.Name}}
Driver: local
Mount point: {{.Mountpoint}}"#,
                        name,
                    ],
                    15,
                );
            }
            Action::Inspect(Tab::Containers, id) => return tools::inspect(id, false, run),
            Action::Inspect(_, _) => return Err("Unsupported inspection.".into()),
            Action::Browse(name) => {
                if !valid_volume(name) {
                    return Err("Invalid volume name.".into());
                }
                run(&["volume", "inspect", name], 15)?;
                let mount =
                    format!("type=volume,source={name},target=/data,readonly,volume-nocopy");
                let listing = run(
                    &[
                        "run",
                        "--rm",
                        "--pull=missing",
                        "--network=none",
                        "--read-only",
                        "--security-opt=no-new-privileges",
                        "--cap-drop=ALL",
                        "--pids-limit=16",
                        "--memory=32m",
                        "--mount",
                        &mount,
                        "--entrypoint=/bin/ls",
                        "busybox:1.37",
                        "-lan",
                        "/data",
                    ],
                    120,
                )?;
                return Ok(listing.lines().take(300).collect::<Vec<_>>().join("\n"));
            }
            Action::Terminal(id) => return self.terminal(id),
        }
        Ok(String::new())
    }

    pub(super) fn build_path(&self, path: &str) -> Output<String> {
        #[cfg(windows)]
        {
            let path = path.replace('\\', "/");
            if let Some((drive, tail)) = path.split_once(":/")
                && drive.len() == 1
            {
                return Ok(format!("/mnt/{}/{tail}", drive.to_ascii_lowercase()));
            }
            Err("Select a folder on a Windows drive.".into())
        }
        #[cfg(not(windows))]
        Ok(path.to_owned())
    }

    fn terminal(&self, id: &str) -> Output<String> {
        if !valid_id(id) {
            return Err("Invalid container ID.".into());
        }
        let docker = self.command()?;
        #[cfg(windows)]
        let mut cmd = Command::new("wt.exe");
        #[cfg(target_os = "linux")]
        let mut cmd = {
            let mut cmd = Command::new("x-terminal-emulator");
            cmd.arg("-e");
            cmd
        };
        #[cfg(any(windows, target_os = "linux"))]
        {
            cmd.arg(docker.get_program())
                .args(docker.get_args())
                .args(["exec", "-it", id, "/bin/sh"])
                .spawn()
                .map_err(|e| format!("Cannot launch terminal. {e}"))?;
            Ok(String::new())
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = docker;
            Err(format!(
                "Run hatch native exec -it {id} /bin/sh in Terminal."
            ))
        }
    }
}

fn read_pipe(mut pipe: impl Read) -> Output<String> {
    let mut buffer = vec![0; 16384];
    let mut data = Vec::new();
    loop {
        let n = pipe
            .read(&mut buffer)
            .map_err(|_| "Hatch output unavailable.")?;
        if n == 0 {
            break;
        }
        if data.len() < 16 * 1024 * 1024 {
            data.extend_from_slice(&buffer[..n]);
        }
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}

pub(super) fn valid_id(id: &str) -> bool {
    (12..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_hexdigit())
}

pub(super) fn valid_volume(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn rows(raw: &str) -> Output<Vec<V>> {
    raw.lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| serde_json::from_str(s).map_err(|_| "Invalid Hatch response.".into()))
        .collect()
}

fn containers(raw: &str) -> Output<Vec<V>> {
    raw.lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let mut parts = s.split('\t');
            let mut row: V = serde_json::from_str(parts.next().unwrap_or_default())
                .map_err(|_| "Invalid Hatch container response.")?;
            for key in ["Project", "Folder", "Service"] {
                row[key] = V::String(
                    serde_json::from_str::<String>(parts.next().unwrap_or_default())
                        .unwrap_or_default(),
                );
            }
            if row["State"].is_null() {
                let status = text(&row, "Status");
                row["State"] = V::String(
                    if status.contains("Paused") {
                        "paused"
                    } else if status.starts_with("Up") {
                        "running"
                    } else if status.starts_with("Created") {
                        "created"
                    } else {
                        "exited"
                    }
                    .into(),
                );
            }
            row["Labels"] = V::Null;
            row["Command"] = V::Null;
            Ok(row)
        })
        .collect()
}

fn collect_mounts(data: &mut Snapshot, raw: &str) {
    for line in raw.lines() {
        let Some((name, mounts)) = line.split_once('\t') else {
            continue;
        };
        let Ok(name) = serde_json::from_str::<String>(name) else {
            continue;
        };
        let Ok(mounts) = serde_json::from_str::<V>(mounts) else {
            continue;
        };
        for mount in nodes(&mounts).iter().filter(|m| m["Type"] == "volume") {
            data.mounts
                .entry(text(mount, "Name").to_string())
                .or_default()
                .push(format!(
                    "{} → {}",
                    name.trim_start_matches('/'),
                    text(mount, "Destination")
                ));
        }
    }
}

#[cfg(windows)]
fn daemon_inventory() -> Option<Vec<V>> {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    // Never block the refresh loop on an unresponsive local service.
    if BUSY.swap(true, Ordering::AcqRel) {
        return None;
    }
    let (send, recv) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = (|| {
            let mut pipe = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .security_qos_flags(0x0010_0000) // SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS
                .open(r"\\.\pipe\wsl-inventory-v1")
                .ok()?;
            pipe.write_all(b"native\n").ok()?;
            let mut size = [0; 4];
            pipe.read_exact(&mut size).ok()?;
            let n = u32::from_le_bytes(size) as usize;
            if !(1..=16 * 1024 * 1024).contains(&n) {
                return None;
            }
            let mut bytes = vec![0; n];
            pipe.read_exact(&mut bytes).ok()?;
            let response: V = serde_json::from_slice(&bytes).ok()?;
            if response["version"] != 1 || response["source"] != "Hatch" {
                return None;
            }
            let items = response["items"].as_array()?;
            if !items.iter().all(|v| {
                valid_id(text(v, "ID"))
                    && text(v, "ID").len() == 64
                    && [
                        "Names", "State", "Image", "Status", "Ports", "Project", "Folder",
                        "Service",
                    ]
                    .iter()
                    .all(|k| v[*k].is_string())
            }) {
                return None;
            }
            Some(items.clone())
        })();
        BUSY.store(false, Ordering::Release);
        let _ = send.send(result);
    });
    recv.recv_timeout(Duration::from_millis(1200))
        .ok()
        .flatten()
}
