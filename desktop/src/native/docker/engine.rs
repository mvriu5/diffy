use super::*;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

type Output<T> = std::result::Result<T, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a running Docker engine"]
    fn local_inventory() {
        check_inventory(Engine::Current);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Docker Engine in Ubuntu on WSL"]
    fn ubuntu_inventory() {
        check_inventory(Engine::Ubuntu);
    }

    fn check_inventory(engine: Engine) {
        for tab in [Tab::Containers, Tab::Images, Tab::Volumes] {
            let data = engine.snapshot(tab, None).unwrap();
            if let Some(item) = data.items.first()
                && tab != Tab::Containers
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
        let engine = Engine::Current;
        let mut commands = Vec::new();
        for action in [
            Action::Containers("start", vec!["0123456789ab".into(), "123456789abc".into()]),
            Action::Containers("stop", vec!["123456789abc".into()]),
            Action::Containers("restart", vec!["0123456789ab".into()]),
            Action::Containers("rm", vec!["0123456789ab".into()]),
            Action::Build("demo:v1".into(), "folder with spaces".into()),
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
            ["build", "--tag", "demo:v1", "--", "folder with spaces"]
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
    Current,
    Context(String),
    #[cfg(windows)]
    Ubuntu,
}

impl Engine {
    // WSL can suspend a distribution even with systemd-managed containers running.
    // One session per Linux user survives closing Gitboard while services are in use.
    #[cfg(windows)]
    pub(super) fn keep_ubuntu_running(&self) {
        use std::os::windows::process::CommandExt;
        if *self != Self::Ubuntu {
            return;
        }
        let _ = Command::new("wsl.exe")
            .args([
                "--distribution", "Ubuntu", "--cd", "~", "--exec",
                "/usr/bin/flock", "-n", ".gitboard-docker.lock", "/bin/sh", "-c",
                r#"while :; do sleep 60; [ -n "$(/usr/bin/docker -H unix:///var/run/docker.sock ps -q)" ] || exit 0; done"#,
            ])
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Current => "Docker CLI",
            Self::Context(s) => s,
            #[cfg(windows)]
            Self::Ubuntu => "Ubuntu · WSL 2",
        }
    }

    fn command(&self) -> Command {
        #[cfg(windows)]
        if matches!(self, Self::Ubuntu) {
            let mut cmd = Command::new("wsl.exe");
            cmd.args([
                "--distribution",
                "Ubuntu",
                "--exec",
                "/usr/bin/docker",
                "--host",
                "unix:///var/run/docker.sock",
            ]);
            return cmd;
        }
        let mut cmd = Command::new("docker");
        if let Self::Context(name) = self {
            cmd.args(["--context", name]);
        }
        cmd
    }

    fn run(&self, args: &[&str], timeout: u64) -> Output<String> {
        let mut cmd = self.command();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start Docker CLI. {e}"))?;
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
                    return Err("Docker timed out. Check the engine and refresh.".into());
                }
            }
        };
        let stdout = out.join().map_err(|_| "Cannot read Docker output.")??;
        let stderr = err.join().map_err(|_| "Cannot read Docker errors.")??;
        if !status.success() {
            let reason = if stderr.trim().is_empty() {
                &stdout
            } else {
                &stderr
            };
            return Err(format!(
                "Docker failed. {}",
                reason.trim().chars().take(550).collect::<String>()
            ));
        }
        if args.first() == Some(&"logs") {
            let mut lines: Vec<_> = stdout.lines().chain(stderr.lines()).collect();
            lines.sort_by_key(|line| line.split_whitespace().next().unwrap_or_default());
            return Ok(lines.join("\n"));
        }
        Ok(stdout)
    }

    pub fn resolve(&self) -> Output<Self> {
        if *self == Self::Current {
            let context = self.run(&["context", "show"], 10)?;
            if context.trim().is_empty() {
                return Err("No active Docker context.".into());
            }
            // Docker's default context can also point to a DOCKER_HOST override.
            if context.trim() == "default" && std::env::var_os("DOCKER_HOST").is_some() {
                return Ok(Self::Current);
            }
            return Ok(Self::Context(context.trim().to_owned()));
        }
        Ok(self.clone())
    }

    fn capacity(&self) -> Capacity {
        // Query the actual Docker daemon (including WSL and remote contexts).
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
            Tab::Containers => {
                let format = r#"{{json .}}	{{json (.Label "com.docker.compose.project")}}	{{json (.Label "com.docker.compose.project.working_dir")}}	{{json (.Label "com.docker.compose.service")}}"#;
                let raw = engine.run(&["ps", "-a", "--no-trunc", "--format", format], 15)?;
                data.items = containers(&raw)?;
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
                let df: V = serde_json::from_str(&raw)
                    .map_err(|_| "Invalid Docker disk usage response.")?;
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
        let result = self.execute_with(action, |args, timeout| self.run(args, timeout));
        #[cfg(windows)]
        if matches!(action, Action::Containers("start" | "restart", _)) {
            self.keep_ubuntu_running();
        }
        result
    }

    fn execute_with(
        &self,
        action: &Action,
        mut run: impl FnMut(&[&str], u64) -> Output<String>,
    ) -> Output<String> {
        match action {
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
                run(&["build", "--tag", name, "--", &folder], 1800)?;
            }
            Action::Inspect(Tab::Images, id) => {
                let info = run(
                    &[
                        "image",
                        "inspect",
                        "--format",
                        r#"Created: {{.Created}}
Platform: {{.Os}}/{{.Architecture}}
Tags: {{json .RepoTags}}
Digests: {{json .RepoDigests}}
Exposed ports: {{json .Config.ExposedPorts}}
Working directory: {{.Config.WorkingDir}}
Layers: {{len .RootFS.Layers}}"#,
                        id,
                    ],
                    15,
                )?;
                let users = run(
                    &[
                        "ps",
                        "-a",
                        "--filter",
                        &format!("ancestor={id}"),
                        "--format",
                        "{{.Names}}   {{.Status}}",
                    ],
                    15,
                )?;
                return Ok(format!(
                    "{info}\nContainers using this image or its descendants\n{}",
                    if users.trim().is_empty() {
                        "None"
                    } else {
                        &users
                    }
                ));
            }
            Action::Inspect(Tab::Volumes, name) => {
                return run(
                    &[
                        "volume",
                        "inspect",
                        "--format",
                        r#"Name: {{.Name}}
Created: {{.CreatedAt}}
Driver: {{.Driver}}
Scope: {{.Scope}}
Mount point: {{.Mountpoint}}
Project: {{with .Labels}}{{index . "com.docker.compose.project"}}{{end}}"#,
                        name,
                    ],
                    15,
                );
            }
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

    fn build_path(&self, path: &str) -> Output<String> {
        #[cfg(windows)]
        if *self == Self::Ubuntu {
            let path = path.replace('\\', "/");
            if let Some((drive, tail)) = path.split_once(":/")
                && drive.len() == 1
            {
                return Ok(format!("/mnt/{}/{tail}", drive.to_ascii_lowercase()));
            }
            return Err("Select a folder on a Windows drive.".into());
        }
        Ok(path.to_owned())
    }

    fn terminal(&self, id: &str) -> Output<String> {
        if !valid_id(id) {
            return Err("Invalid container ID.".into());
        }
        let docker = self.command();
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
            Err(format!("Run docker exec -it {id} /bin/sh in Terminal."))
        }
    }
}

fn read_pipe(mut pipe: impl Read) -> Output<String> {
    let mut buffer = vec![0; 16384];
    let mut data = Vec::new();
    loop {
        let n = pipe
            .read(&mut buffer)
            .map_err(|_| "Docker output unavailable.")?;
        if n == 0 {
            break;
        }
        if data.len() < 16 * 1024 * 1024 {
            data.extend_from_slice(&buffer[..n]);
        }
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn valid_id(id: &str) -> bool {
    (12..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_hexdigit())
}

fn valid_volume(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn rows(raw: &str) -> Output<Vec<V>> {
    raw.lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| serde_json::from_str(s).map_err(|_| "Invalid Docker response.".into()))
        .collect()
}

fn containers(raw: &str) -> Output<Vec<V>> {
    raw.lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let mut parts = s.split('\t');
            let mut row: V = serde_json::from_str(parts.next().unwrap_or_default())
                .map_err(|_| "Invalid Docker container response.")?;
            for key in ["Project", "Folder", "Service"] {
                row[key] = V::String(
                    serde_json::from_str::<String>(parts.next().unwrap_or_default())
                        .unwrap_or_default(),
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
