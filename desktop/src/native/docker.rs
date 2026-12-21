use super::*;
use std::time::{Duration, Instant};
mod charts;
mod engine;
mod tools;
mod view;
use engine::Engine;
use tools::Work;

pub(super) const PAGE: usize = 6;
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Tab {
    #[default]
    Containers,
    Images,
    Volumes,
    Tools,
}

#[derive(Clone, Copy)]
struct Capacity {
    checked: Instant,
    cpu: Option<f64>,
    ram: Option<f64>,
}

#[derive(Default)]
struct Snapshot {
    engine: Engine,
    items: Vec<V>,
    capacity: Option<Capacity>,
    stats: HashMap<String, V>,
    mounts: HashMap<String, Vec<String>>,
    warning: Option<String>,
    services: String,
}

#[derive(Clone)]
enum Action {
    Work(Work),
    Containers(&'static str, Vec<String>),
    Pull(String),
    Build(String, String),
    RemoveVolume(String),
    RemoveImage(String),
    Browse(String),
    Inspect(Tab, String),
    Terminal(String),
}

impl Action {
    fn title(&self) -> &'static str {
        match self {
            Self::Work(work) => work.title(),
            Self::Containers("start", _) => "Start",
            Self::Containers("stop", _) => "Stop",
            Self::Containers("restart", _) => "Restart",
            Self::Containers(_, _) => "Remove container",
            Self::Pull(_) => "Pull image",
            Self::Build(_, _) => "Build image",
            Self::RemoveVolume(_) => "Delete volume",
            Self::RemoveImage(_) => "Remove image",
            Self::Browse(_) => "View files",
            Self::Inspect(..) => "Inspect",
            Self::Terminal(_) => "Terminal",
        }
    }
    fn warning(&self) -> &'static str {
        match self {
            Self::Work(work) => work.warning(),
            Self::RemoveVolume(_) => {
                "All data in this volume will be permanently deleted. Hatch will refuse if it is in use."
            }
            Self::RemoveImage(_) => {
                "Remove this image reference locally. Hatch will keep images that are still required."
            }
            Self::Containers("rm", _) => {
                "The container and its writable layer will be deleted. Volumes are kept."
            }
            Self::Containers(_, _) => {
                "This affects the selected existing containers. No services will be recreated."
            }
            Self::Browse(_) => {
                "List the first 300 entries in the volume root. Hatch will pull busybox:1.37 if missing and run a temporary container without network access. The volume is mounted read-only."
            }
            Self::Build(_, _) => {
                "Hatch will send this folder as build context to the selected engine and execute its Dockerfile. Only build trusted projects."
            }
            Self::Inspect(..) => "Show local metadata.",
            Self::Pull(_) => "Download this image and update its local tag.",
            Self::Terminal(_) => "Open an interactive shell inside the container.",
        }
    }
    fn destructive(&self) -> bool {
        if let Self::Work(work) = self {
            return work.destructive();
        }
        matches!(
            self,
            Self::Containers("rm", _) | Self::RemoveVolume(_) | Self::RemoveImage(_)
        )
    }
}

struct Operation {
    action: Action,
    target: String,
    engine: Engine,
    group: Option<String>,
}

impl Operation {
    fn power(&self) -> Option<(&'static str, &'static str, &[String])> {
        let Action::Containers(verb, ids) = &self.action else {
            return None;
        };
        let status = match *verb {
            "start" => "Starting…",
            "stop" => "Stopping…",
            "restart" => "Restarting…",
            _ => return None,
        };
        Some((verb, status, ids))
    }
    fn container_status(&self, id: &str) -> Option<&'static str> {
        let (_, status, ids) = self.power()?;
        ids.iter().any(|target| target == id).then_some(status)
    }
    fn group_status(&self, key: &str, verb: &str) -> Option<&'static str> {
        let (command, status, _) = self.power()?;
        (self.group.as_deref() == Some(key) && verb == command).then_some(status)
    }
}

#[derive(Default)]
struct Cache {
    snapshot: Option<Snapshot>,
    last: Option<Instant>,
    loading: bool,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    tab: Tab,
    engine: Engine,
    hatch_present: bool,
    cache: [Cache; 4],
    pub resource: String,
    pub directory: String,
    builds: Vec<String>,
    detail: Option<ContainerDetail>,
    history: charts::History,
    sample: usize,
    details_collapsed: bool,
    folded: HashSet<String>,
    generation: u64,
    busy: Option<Operation>,
    notice: Option<std::result::Result<String, String>>,
    expanded: String,
    sidebar_width: Option<f32>,
    log_loading: bool,
    output: Option<String>,
    pending: Option<Operation>,
    pub image: String,
    pub filter: String,
}

struct ContainerDetail {
    id: String,
    directory: Option<String>,
    content: String,
}

impl State {
    fn current(&self) -> &Cache {
        &self.cache[self.tab as usize]
    }

    fn switch(&mut self, tab: Tab) {
        self.tab = tab;
        self.detail = None;
        self.expanded.clear();
        self.output = None;
        self.filter.clear();
        self.notice = None;
    }
}

#[test]
fn switching_tabs_keeps_snapshots_and_collapsed_projects() {
    let mut state = State::default();
    state.cache[0].snapshot = Some(Snapshot {
        items: vec![json!({"Names":"db"})],
        ..Default::default()
    });
    state.cache[0].last = Some(Instant::now());
    state.folded.insert("codezero".into());
    state.switch(Tab::Images);
    state.switch(Tab::Volumes);
    state.switch(Tab::Containers);
    assert!(state.current().last.is_some());
    assert_eq!(
        state.current().snapshot.as_ref().unwrap().items[0]["Names"],
        "db"
    );
    assert!(state.folded.contains("codezero"));
}

fn running(item: &V) -> bool {
    item["State"] == "running"
}

fn image_ref(v: &V) -> String {
    let name = text(v, "Repository");
    let tag = text(v, "Tag");
    if name.is_empty() || name == "<none>" || tag.is_empty() || tag == "<none>" {
        text(v, "ID").to_string()
    } else {
        format!("{name}:{tag}")
    }
}

fn valid_image(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.len() <= 512
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"./_:-@".contains(&c))
}

fn groups(items: &[V]) -> BTreeMap<&str, Vec<&V>> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for item in items {
        let project = text(item, "Project");
        if !project.is_empty() {
            groups.entry(project).or_default().push(item);
        }
    }
    groups
}

impl Board {
    pub(super) fn docker_visible(&self) -> bool {
        self.tab == PAGE && self.tabs.current().is_none() && self.api.is_some()
    }

    pub(super) fn watch_docker(&mut self, cx: &mut Context<Self>) {
        // Start Hatch lazily when the container page opens.
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            loop {
                executor.timer(Duration::from_secs(3)).await;
                if this
                    .update(cx, |b, cx| {
                        if !b.docker_visible() || !b.panel.is_empty() || b.docker.busy.is_some() {
                            return;
                        }
                        let interval = match b.docker.tab {
                            Tab::Containers => 4,
                            _ => 60,
                        };
                        if b.docker
                            .current()
                            .last
                            .is_none_or(|last| last.elapsed().as_secs() >= interval)
                        {
                            b.refresh_docker(cx);
                        }
                        b.refresh_logs(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn change_docker(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.docker.busy.is_some() {
            return;
        }
        self.docker.switch(tab);
        if tab == Tab::Tools {
            self.load_docker(tab, cx);
        }
        self.scroll[PAGE].set_offset(Default::default());
        self.warm_docker(cx);
        cx.notify();
    }

    fn warm_docker(&mut self, cx: &mut Context<Self>) {
        for tab in [Tab::Containers, Tab::Images, Tab::Volumes] {
            if self.docker.cache[tab as usize].last.is_none() {
                self.load_docker(tab, cx);
            }
        }
    }

    pub(super) fn refresh_docker(&mut self, cx: &mut Context<Self>) {
        let Some(worker) = engine::binary() else {
            if self.docker.hatch_present {
                self.docker = State {
                    generation: self.docker.generation + 1,
                    ..Default::default()
                };
            }
            cx.notify();
            return;
        };
        if !self.docker.hatch_present {
            self.docker.hatch_present = true;
            #[cfg(windows)]
            cx.background_spawn(async move {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new(worker)
                    .arg("daemon")
                    .creation_flags(0x08000000)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn();
            })
            .detach();
            #[cfg(not(windows))]
            let _ = worker;
        }
        self.load_docker(self.docker.tab, cx);
        self.warm_docker(cx);
    }

    fn load_docker(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let d = &mut self.docker;
        let cache = &mut d.cache[tab as usize];
        if cache.loading || d.busy.is_some() {
            return;
        }
        self.request_snapshot(tab, cx);
    }

    fn request_snapshot(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let d = &mut self.docker;
        d.cache[tab as usize].loading = true;
        let generation = d.generation;
        let engine = d.engine.clone();
        let capacity = d.cache[tab as usize]
            .snapshot
            .as_ref()
            .and_then(|s| Some((s.engine.clone(), s.capacity?)));
        let task = cx.background_spawn(async move { engine.snapshot(tab, capacity) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                let d = &mut b.docker;
                if d.generation != generation {
                    return;
                }
                // Keep the affected rows busy until the updated snapshot replaces their old state.
                if tab == Tab::Containers && d.busy.as_ref().and_then(Operation::power).is_some() {
                    d.busy = None;
                }
                let cache = &mut d.cache[tab as usize];
                cache.loading = false;
                cache.last = Some(Instant::now());
                match result {
                    Ok(snapshot) => {
                        if tab == d.tab
                            && (cache
                                .snapshot
                                .as_ref()
                                .is_some_and(|s| s.engine != snapshot.engine)
                                || (tab == Tab::Containers
                                    && !snapshot
                                        .items
                                        .iter()
                                        .any(|item| text(item, "ID") == d.expanded)))
                        {
                            d.expanded.clear();
                            d.output = None;
                        }
                        if tab == Tab::Containers {
                            if cache
                                .snapshot
                                .as_ref()
                                .is_some_and(|s| s.engine != snapshot.engine)
                            {
                                d.history = charts::History::default();
                            }
                            d.history.sample(&snapshot);
                            d.sample = d.sample.wrapping_add(1);
                        }
                        cache.error = None;
                        cache.snapshot = Some(snapshot);
                    }
                    Err(e) => {
                        if tab == Tab::Containers {
                            d.history = charts::History::default();
                            if d.tab == tab {
                                d.expanded.clear();
                                d.output = None;
                            }
                        }
                        cache.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn refresh_logs(&mut self, cx: &mut Context<Self>) {
        if !self.docker.hatch_present {
            return;
        }
        let d = &mut self.docker;
        let Some(snapshot) = &d.current().snapshot else {
            return;
        };
        if d.tab != Tab::Containers || d.expanded.is_empty() || d.log_loading {
            return;
        }
        let id = d.expanded.clone();
        let engine = snapshot.engine.clone();
        d.log_loading = true;
        let generation = d.generation;
        let task = cx.background_spawn({
            let id = id.clone();
            async move { engine.logs(&id) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                let d = &mut b.docker;
                if d.generation != generation {
                    return;
                }
                d.log_loading = false;
                if d.tab == Tab::Containers && d.expanded == id {
                    d.output = Some(result.unwrap_or_else(|e| e));
                    cx.notify();
                } else {
                    b.refresh_logs(cx);
                }
            });
        })
        .detach();
    }

    fn ask_docker(&mut self, action: Action, target: String, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.docker.current().snapshot else {
            return;
        };
        if self.docker.busy.is_some() {
            return;
        }
        let inspect = matches!(
            action,
            Action::Inspect(..) | Action::Work(Work::NetworkInfo(_) | Work::Usage)
        );
        self.docker.pending = Some(Operation {
            action,
            target,
            engine: snapshot.engine.clone(),
            group: None,
        });
        if inspect {
            self.execute_docker(cx);
            return;
        }
        self.panel = "docker".into();
        cx.notify();
    }

    fn execute_docker(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.docker;
        let Some(operation) = d.pending.take() else {
            return;
        };
        let action = operation.action.clone();
        let engine = operation.engine.clone();
        self.panel.clear();
        if d.current().error.is_some()
            || !d
                .current()
                .snapshot
                .as_ref()
                .is_some_and(|s| s.engine == engine)
        {
            d.notice = Some(Err(
                "Hatch is unavailable. Select the resource again.".into()
            ));
            cx.notify();
            return;
        }
        d.generation += 1;
        for entry in &mut d.cache {
            entry.loading = false;
            if matches!(
                action,
                Action::Containers("rm", _) | Action::Build(..) | Action::Pull(_) | Action::Work(_)
            ) {
                entry.last = None;
            }
        }
        d.log_loading = false;
        d.busy = Some(operation);
        d.notice = None;
        if d.tab != Tab::Containers {
            d.output = None;
        }
        let browse = matches!(
            action,
            Action::Browse(_)
                | Action::Inspect(..)
                | Action::Work(
                    Work::NetworkInfo(_) | Work::Usage | Work::Files(..) | Work::Reveal(_)
                )
        );
        let detail = match &action {
            Action::Inspect(Tab::Containers, id) | Action::Work(Work::Reveal(id)) => {
                Some((id.clone(), None))
            }
            Action::Work(Work::Files(id, path)) => Some((id.clone(), Some(path.clone()))),
            _ => None,
        };
        let build = matches!(
            action,
            Action::Build(..) | Action::Work(Work::Compose("rebuild", _))
        );
        let terminal = matches!(action, Action::Terminal(_));
        let title = action.title();
        let task = cx.background_spawn(async move { engine.execute(&action) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                let d = &mut b.docker;
                if result.is_ok() && d.busy.as_ref().and_then(Operation::power).is_some() {
                    b.request_snapshot(Tab::Containers, cx);
                    b.refresh_logs(cx);
                    cx.notify();
                    return;
                }
                let Some(Operation { target, .. }) = d.busy.take() else {
                    return;
                };
                if build {
                    let (status, log) = match &result {
                        Ok(s) => ("Succeeded", s),
                        Err(s) => ("Failed", s),
                    };
                    d.builds.insert(
                        0,
                        format!(
                            "{} · {status} · {target}\n{}",
                            jiff::Zoned::now().strftime("%H:%M:%S"),
                            tools::tail(log, 12000)
                        ),
                    );
                    d.builds.truncate(12);
                }
                match result {
                    Ok(s) if detail.is_some() => {
                        d.detail =
                            detail
                                .filter(|(id, _)| *id == d.expanded)
                                .map(|(id, directory)| {
                                    if let Some(path) = &directory {
                                        d.directory = path.clone();
                                    }
                                    ContainerDetail {
                                        id,
                                        directory,
                                        content: s,
                                    }
                                });
                    }
                    Ok(s) if browse => d.output = Some(s),
                    Ok(_) => d.notice = Some(Ok(format!("{title} · {target} · Done"))),
                    Err(e) => d.notice = Some(Err(if build { tools::tail(&e, 550) } else { e })),
                }
                b.refresh_logs(cx);
                if !browse && !terminal {
                    b.refresh_docker(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn choose_build(&mut self, cx: &mut Context<Self>) {
        let name = self.docker.image.trim().to_owned();
        if !valid_image(&name) {
            self.docker.notice = Some(Err("Enter an image name and optional tag first.".into()));
            cx.notify();
            return;
        }
        let generation = self.docker.generation;
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose Dockerfile folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Some(path) = pick
                .await
                .ok()
                .and_then(|v| v.ok())
                .flatten()
                .and_then(|v| v.into_iter().next())
            {
                let _ = this.update(cx, |b, cx| {
                    if !b.docker_visible() || generation != b.docker.generation {
                        return;
                    }
                    let folder = path.display().to_string();
                    let target = format!("{name} · {folder}");
                    b.ask_docker(Action::Build(name, folder), target, cx)
                });
            }
        })
        .detach();
    }
}

#[test]
fn power_progress_is_local_to_selected_containers_and_trigger() {
    let mut op = Operation {
        action: Action::Containers("stop", vec!["a".into(), "b".into()]),
        target: "App".into(),
        engine: Engine::default(),
        group: Some("group-app".into()),
    };
    assert_eq!(op.container_status("a"), Some("Stopping…"));
    assert_eq!(op.container_status("b"), Some("Stopping…"));
    assert_eq!(op.container_status("c"), None);
    assert_eq!(op.group_status("global", "stop"), None);
    assert_eq!(op.group_status("group-app", "start"), None);
    assert_eq!(op.group_status("group-app", "stop"), Some("Stopping…"));
    op.action = Action::Containers("start", vec!["b".into()]);
    assert_eq!(op.container_status("b"), Some("Starting…"));
    op.action = Action::Containers("rm", vec!["b".into()]);
    assert!(op.power().is_none());
}
