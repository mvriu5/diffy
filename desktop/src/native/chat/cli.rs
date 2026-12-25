use super::*;
#[path = "permissions.rs"]
pub mod permissions;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default, Clone)]
pub struct Followups(Arc<Mutex<Inbox>>);

#[derive(Default)]
struct Inbox {
    pending: VecDeque<String>,
    closed: bool,
    paused: bool,
}

impl Followups {
    pub fn paused(&self) -> bool {
        self.0.lock().unwrap().paused
    }

    pub fn toggle_pause(&self) {
        let mut inbox = self.0.lock().unwrap();
        if !inbox.closed {
            inbox.paused = !inbox.paused;
        }
    }

    pub fn send(&self, text: String) -> bool {
        let mut inbox = self.0.lock().unwrap();
        if inbox.closed {
            return false;
        }
        inbox.pending.push_back(text);
        true
    }

    // Closing and checking for a last message must be atomic with respect to Send.
    fn next(&self, finishing: bool) -> Option<String> {
        let mut inbox = self.0.lock().unwrap();
        let text = inbox.pending.pop_front();
        if finishing && text.is_none() {
            inbox.closed = true;
        }
        text
    }
}

#[derive(Default)]
struct CodexSteering {
    turn: Option<String>,
    in_flight: Option<String>,
    retry: Option<String>,
    completed: bool,
}

impl CodexSteering {
    fn next(&mut self, thread: &str, inbox: &Followups) -> Option<Value> {
        if self.in_flight.is_some() {
            return None;
        }
        if self.completed {
            // A send may cross turn/completed. Continue on the same thread if
            // the server rejected it, but never replay an acknowledged input.
            let text = self.retry.take().or_else(|| inbox.next(true))?;
            self.completed = false;
            self.turn = None;
            return Some(codex_turn(thread, &text, &[]));
        }
        let turn = self.turn.as_ref()?;
        if self.retry.is_some() {
            return None;
        }
        let text = inbox.next(false)?;
        let request = json!({"id":4,"method":"turn/steer","params":{
            "threadId":thread,"expectedTurnId":turn,
            "input":[{"type":"text","text":text,"text_elements":[]}]
        }});
        self.in_flight = Some(text);
        Some(request)
    }

    fn acknowledge(&mut self, response: &Value) {
        let text = self.in_flight.take();
        if !response["error"].is_null() {
            self.retry = text;
        }
    }
}

pub fn tests_command(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    [
        "cargo test",
        "npm test",
        "npm run test",
        "pnpm test",
        "pytest",
        "vitest",
        "jest ",
        "go test",
        "dotnet test",
        "unittest",
        "yarn test",
    ]
    .iter()
    .any(|v| low.contains(v))
}
pub const COMMAND: &str = "Führe Befehl aus";

pub struct Verified(Provider);
pub fn verify(name: &str, model: &str) -> Result<Verified, &'static str> {
    let provider = match name {
        "codex" => Provider::Codex,
        "claude" => Provider::Claude,
        _ => return Err(INVALID),
    };
    validate_model(provider, model)?;
    provider.verify()?;
    Ok(Verified(provider))
}
#[cfg(windows)]
#[derive(Default)]
pub struct ProcessJob(std::sync::OnceLock<std::os::windows::io::OwnedHandle>);

#[cfg(windows)]
impl ProcessJob {
    pub fn attach(&self, child: &std::process::Child) -> std::io::Result<()> {
        self.assign(child, true)
    }
    fn assign(&self, child: &std::process::Child, kill_on_close: bool) -> std::io::Result<()> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::*;
        if self.0.get().is_none() {
            // SAFETY: unnamed, non-inheritable job, owned by this handle.
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let job = unsafe { OwnedHandle::from_raw_handle(raw) };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: limits matches the information class and stays live for the call.
            if kill_on_close
                && unsafe {
                    SetInformationJobObject(
                        raw,
                        JobObjectExtendedLimitInformation,
                        (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                        std::mem::size_of_val(&limits) as u32,
                    )
                } == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            let _ = self.0.set(job);
        }
        let job = self.0.get().unwrap();
        // SAFETY: both handles remain owned and open throughout assignment.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    fn freeze(&self, paused: bool) -> std::io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::SetInformationJobObject;
        // Native JobObjectFreezeInformation (phnt/ntpsapi.h). Freeze the entire
        // CLI job, including shells launched by the provider.
        #[repr(C)]
        struct FreezeInfo {
            flags: u32,
            freeze: u8,
            reserved: [u8; 3],
            wake_filter: [u32; 2],
        }
        let info = FreezeInfo {
            flags: 1,
            freeze: paused.into(),
            reserved: [0; 3],
            wake_filter: [0; 2],
        };
        let job = self.0.get().ok_or(std::io::ErrorKind::NotConnected)?;
        // SAFETY: the job owns the handle and info has the native layout for class 18.
        if unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                18,
                (&info as *const FreezeInfo).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

pub type Fetch = Box<dyn Fn(&str, &AtomicBool) -> Result<String, &'static str> + Send>;
pub type MergePreview = Box<dyn Fn(&str, &str) -> Result<String, &'static str> + Send>;
pub type Merge = Box<dyn FnMut(Option<&str>, &[String]) -> Result<String, &'static str> + Send>;

pub struct GitTools {
    pub fetch: Fetch,
    pub preview_merge: MergePreview,
    pub merge: Merge,
}

impl GitTools {
    fn reply(&mut self, name: &str, args: &Value, cancel: &AtomicBool) -> Value {
        if cancel.load(Ordering::Relaxed)
            || !args
                .as_object()
                .is_some_and(|o| o.len() == 1 || name == "diffy_merge_tree")
        {
            return tool_reply(Err("Cancelled or invalid Git arguments."));
        }
        match name {
            "diffy_merge_start" => tool_reply(
                args["branch"]
                    .as_str()
                    .ok_or("Expected branch.")
                    .and_then(|branch| (self.merge)(Some(branch), &[])),
            ),
            "diffy_merge_finish" => tool_reply(
                serde_json::from_value::<Vec<String>>(args["resolved"].clone())
                    .map_err(|_| "Expected resolved paths.")
                    .and_then(|paths| (self.merge)(None, &paths)),
            ),
            "diffy_merge_tree" => merge_reply(&self.preview_merge, args),
            "diffy_fetch" => fetch_reply(&self.fetch, args, cancel),
            _ => tool_reply(Err("Unsupported Git tool.")),
        }
    }
}

fn git_step(progress: &mut Progress, name: &str, args: &Value) {
    let (label, key) = match name {
        "diffy_merge_tree" => ("Git Merge Preview", "head"),
        "diffy_merge_start" => ("Git Merge", "branch"),
        "diffy_merge_finish" => ("Git Merge Commit", "resolved"),
        _ => ("Git Fetch", "branch"),
    };
    progress.tool(label, args[key].as_str().unwrap_or_default());
}

pub struct Invocation {
    pub effort: String,
    pub grants: Option<permissions::Grants>,
    pub git_tools: Option<GitTools>,
    #[cfg(windows)]
    pub preview_job: Option<std::sync::Weak<ProcessJob>>,
    pub verified: Verified,
    pub model: String,
    pub input: String,
    pub images: Vec<Vec<u8>>,
    pub cwd: Option<PathBuf>,
    pub write: bool,
    pub full: bool,
}
#[derive(Clone, Default)]
pub struct Worker {
    pub task: String,
    pub status: String,
    pub activity: String,
    pub previous: std::collections::VecDeque<String>,
    pub model: String,
}

impl Worker {
    fn update_activity(&mut self, text: &str) {
        let next = summary(text);
        if next.is_empty() || next == self.activity {
            return;
        }
        if !self.activity.is_empty() {
            if self.previous.len() == 5 {
                self.previous.pop_front();
            }
            self.previous.push_back(std::mem::take(&mut self.activity));
        }
        self.activity = next;
    }
}

#[derive(Clone, Default)]
pub struct RunInfo {
    pub spawned: Option<std::time::Instant>,
    pub workers: BTreeMap<String, Worker>,
    pub tokens: Option<(u64, u64)>,
    pub model: String,
}

fn summary(s: &str) -> String {
    crate::insights::filtered(s).chars().take(800).collect()
}

impl RunInfo {
    fn worker(&mut self, id: &str) -> Option<&mut Worker> {
        if id.is_empty() || (self.workers.len() >= 64 && !self.workers.contains_key(id)) {
            return None;
        }
        Some(self.workers.entry(id.to_owned()).or_default())
    }

    fn collaboration(&mut self, item: &Value) {
        if item["tool"] == "spawnAgent" {
            self.spawned = Some(std::time::Instant::now());
        }
        let states = item["agentsStates"].as_object();
        let receivers = item["receiverThreadIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        for id in receivers.chain(
            states
                .into_iter()
                .flat_map(|m| m.keys().map(String::as_str)),
        ) {
            let Some(worker) = self.worker(id) else {
                continue;
            };
            if let Some(task) = item["prompt"].as_str().filter(|s| !s.is_empty()) {
                worker.task = summary(task);
            }
            if let Some(model) = item["model"].as_str() {
                worker.model = model.into();
            }
            let state = &item["agentsStates"][id];
            if let Some(status) = state["status"].as_str() {
                worker.status = status.into();
            }
            if let Some(message) = state["message"].as_str() {
                worker.update_activity(message);
            }
        }
    }

    fn child_event(&mut self, id: &str, v: &Value) -> bool {
        let Some(worker) = self.worker(id) else {
            return false;
        };
        let p = &v["params"];
        match v["method"].as_str() {
            Some("turn/started") => worker.status = "running".into(),
            Some("turn/completed") => {
                worker.status = p["turn"]["status"].as_str().unwrap_or("unknown").into()
            }
            Some("item/started" | "item/completed") => {
                let item = &p["item"];
                let activity = match item["type"].as_str() {
                    Some("commandExecution") => item["command"].as_str(),
                    Some("agentMessage") => item["text"].as_str(),
                    Some("fileChange") => {
                        if let Some(path) = item["changes"][0]["path"].as_str() {
                            worker.update_activity(&format!("Editing {path}"));
                        }
                        None
                    }
                    Some("mcpToolCall" | "dynamicToolCall") => item["tool"].as_str(),
                    _ => None,
                };
                if let Some(s) = activity {
                    worker.update_activity(s);
                }
            }
            _ => return false,
        }
        true
    }
}

#[derive(Clone, Default)]
pub struct Progress {
    pub tests: [u32; 2],
    pub terminal: Option<(usize, String)>,
    pub failed: std::collections::BTreeSet<usize>,
    tool_ids: BTreeMap<String, usize>,
    pub reaction: Option<(std::time::Instant, bool)>,
    pub permission: Option<Arc<permissions::Prompt>>,
    pub info: RunInfo,
    pub plan: Vec<(String, String)>,
    root_id: String,
    pub text: String,
    pub steps: Vec<(usize, String)>,
    pub active: bool,
    pub details: BTreeMap<usize, String>,
    tool_input: String,
    tool_step: Option<usize>,
    message_start: usize,
}
impl Progress {
    fn result(&mut self, step: Option<usize>, cmd: &str, passed: bool) {
        if !passed && let Some(i) = step {
            self.failed.insert(i);
        }
        let test = tests_command(cmd);
        if test {
            self.tests[usize::from(!passed)] += 1;
        }
        if !passed || test || self.reaction.is_some_and(|(_, ok)| !ok) {
            self.reaction = Some((std::time::Instant::now(), passed))
        }
    }
    pub fn prepend_cards(&mut self, cards: &str) {
        self.text.insert_str(0, cards);
        self.message_start += cards.len();
        for (offset, _) in &mut self.steps {
            *offset += cards.len();
        }
    }
    pub fn last_message(&self) -> &str {
        &self.text[self.message_start..]
    }
    pub fn status(&mut self, label: &str) {
        if self.steps.len() < 256
            && !self
                .steps
                .last()
                .is_some_and(|(offset, name)| *offset == self.text.len() && name == label)
        {
            self.steps.push((self.text.len(), label.into()));
        }
        self.active = true;
    }
    fn tool(&mut self, label: &str, detail: &str) {
        self.tool_input.clear();
        self.tool_step = None;
        if self.steps.len() >= 256 {
            return;
        }
        let index = self.steps.len();
        self.steps.push((self.text.len(), label.into()));
        self.active = true;
        self.tool_step = Some(index);
        self.describe(detail);
    }
    fn describe(&mut self, raw: &str) {
        if let Some(i) = self.tool_step
            && !raw.trim().is_empty()
        {
            let filtered = crate::insights::filtered(raw);
            let command = self.steps[i].1 == COMMAND;
            let mut short = filtered
                .lines()
                .take(if command { 128 } else { 6 })
                .collect::<Vec<_>>()
                .join("\n")
                .chars()
                .take(if command { 4096 } else { 460 })
                .collect::<String>();
            if short.len() < filtered.len() {
                short.push('…');
            }
            self.details.insert(i, short);
        }
    }
    fn describe_input(&mut self, input: &Value) {
        if let Some(value) = ["command", "file_path", "pattern", "path"]
            .iter()
            .find_map(|k| input[*k].as_str())
        {
            self.describe(value)
        }
    }
    fn begin(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with("\n\n") {
            self.text.push_str("\n\n");
        }
        self.message_start = self.text.len();
    }
    fn add(&mut self, delta: &str) {
        self.active = false;
        self.text.push_str(delta);
    }
    fn update(&mut self, v: &Value) -> bool {
        let p = &v["params"];
        let item = &p["item"];
        let event = &v["event"];
        if let Some(id) = p["threadId"].as_str()
            && !self.root_id.is_empty()
            && id != self.root_id
        {
            return self.info.child_event(id, v);
        }
        if let Some(id) = v["parent_tool_use_id"].as_str() {
            if let Some(worker) = self.info.worker(id)
                && let Some(tool) = event["content_block"]["name"].as_str()
            {
                worker.update_activity(tool);
            }
            return true;
        }
        match (v["method"].as_str(), v["type"].as_str()) {
            (Some("turn/plan/updated"), _) => {
                let Some(plan) = p["plan"].as_array() else {
                    return false;
                };
                self.plan = plan
                    .iter()
                    .take(64)
                    .filter_map(|entry| {
                        let label = entry["step"].as_str()?.trim();
                        let status = entry["status"].as_str()?;
                        (!label.is_empty()
                            && matches!(status, "pending" | "inProgress" | "completed"))
                        .then(|| (summary(label), status.to_owned()))
                    })
                    .collect();
            }
            (Some("item/commandExecution/outputDelta"), _) => {
                let Some(i) = p["itemId"]
                    .as_str()
                    .and_then(|id| self.tool_ids.get(id))
                    .copied()
                else {
                    return false;
                };
                if self.steps[i].1 != COMMAND {
                    return false;
                }
                let Some(chunk) = p["delta"].as_str() else {
                    return false;
                };
                if self.terminal.as_ref().is_none_or(|(step, _)| *step != i) {
                    self.terminal = Some((i, String::new()))
                }
                if let Some((_, out)) = &mut self.terminal {
                    out.push_str(chunk);
                    if out.len() > 4096 {
                        let cut = out.ceil_char_boundary(out.len() - 4096);
                        out.drain(..cut);
                    }
                }
            }
            (Some("thread/compacted"), _) => self.status("Komprimiere Kontext"),
            (Some("thread/tokenUsage/updated"), _) => {
                let usage = &p["tokenUsage"]["total"];
                self.info.tokens = usage["inputTokens"]
                    .as_u64()
                    .zip(usage["outputTokens"].as_u64());
            }
            (Some("item/started" | "item/completed"), _)
                if item["type"] == "collabAgentToolCall" =>
            {
                self.info.collaboration(item);
            }
            (_, Some("system")) if v["subtype"] == "init" => {
                self.info.model = v["model"].as_str().unwrap_or_default().into();
            }
            (_, Some("system"))
                if matches!(
                    v["subtype"].as_str(),
                    Some("task_started" | "task_progress" | "task_notification")
                ) && v["task_type"].as_str().is_none_or(|t| t.contains("agent")) =>
            {
                let Some(id) = v["tool_use_id"].as_str().or_else(|| v["task_id"].as_str()) else {
                    return false;
                };
                if v["subtype"] != "task_started" && !self.info.workers.contains_key(id) {
                    return false;
                }
                if v["subtype"] == "task_started" {
                    self.info.spawned = Some(std::time::Instant::now());
                }
                let Some(worker) = self.info.worker(id) else {
                    return false;
                };
                worker.status = v["status"].as_str().unwrap_or("running").into();
                if v["subtype"] == "task_started" {
                    worker.task = summary(v["description"].as_str().unwrap_or_default());
                } else if let Some(s) = v["summary"].as_str().or_else(|| v["description"].as_str())
                {
                    worker.update_activity(s);
                }
            }
            (Some("item/started"), _) => match item["type"].as_str() {
                Some("agentMessage") => self.begin(),
                Some("contextCompaction") => self.status("Komprimiere Kontext"),
                Some("reasoning") => self.status("Denke nach"),
                Some("commandExecution") => {
                    self.tool(COMMAND, item["command"].as_str().unwrap_or_default());
                    if let (Some(id), Some(i)) = (item["id"].as_str(), self.tool_step) {
                        self.tool_ids.insert(id.into(), i);
                    }
                }
                Some("fileChange") => {
                    let paths = item["changes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v["path"].as_str())
                        .take(6)
                        .collect::<Vec<_>>();
                    self.tool("Bearbeite Dateien", &paths.join("\n"));
                }
                Some("mcpToolCall" | "dynamicToolCall") => self.tool(
                    "Verwende Werkzeug",
                    item["tool"].as_str().unwrap_or_default(),
                ),
                Some("webSearch") => self.status("Suche im Web"),
                Some("plan") => self.status("Erstelle Plan"),
                _ => return false,
            },
            (Some("item/agentMessage/delta"), _) => {
                self.add(p["delta"].as_str().unwrap_or_default())
            }
            (Some("item/completed"), _) => match item["type"].as_str() {
                Some("reasoning") => {
                    // Only display the provider's public summary.
                    let Some(parts) = item["summary"].as_array() else {
                        return false;
                    };
                    let description = summary(
                        &parts
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    if description.trim().is_empty() {
                        return false;
                    }
                    if let Some(i) = self
                        .steps
                        .iter()
                        .rposition(|(_, name)| name == "Denke nach")
                    {
                        self.details.insert(i, description);
                    }
                }
                Some("agentMessage") => {
                    if let Some(full) = item["text"].as_str()
                        && let Some(suffix) = full.strip_prefix(&self.text[self.message_start..])
                    {
                        self.add(suffix);
                    }
                    self.status("Denke nach");
                }
                Some("commandExecution" | "fileChange" | "mcpToolCall" | "dynamicToolCall") => {
                    let passed = item["exitCode"].as_i64() == Some(0);
                    if !item["exitCode"].is_null() || item["status"] == "failed" {
                        let cmd = item["command"].as_str().unwrap_or_default();
                        let step = item["id"]
                            .as_str()
                            .and_then(|id| self.tool_ids.remove(id))
                            .or(self.tool_step);
                        self.result(step, cmd, passed);
                    }
                    self.status("Denke nach")
                }
                _ => return false,
            },
            (_, Some("user")) => {
                let mut changed = false;
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] == "tool_result"
                        && let Some(i) = block["tool_use_id"]
                            .as_str()
                            .and_then(|id| self.tool_ids.remove(id))
                    {
                        let cmd = if self.steps[i].1 == COMMAND {
                            self.details.get(&i).cloned().unwrap_or_default()
                        } else {
                            String::new()
                        };
                        self.result(Some(i), &cmd, block["is_error"] != true);
                        changed = true;
                    }
                }
                return changed;
            }
            (_, Some("stream_event")) => match event["type"].as_str() {
                Some("content_block_start") => match event["content_block"]["type"].as_str() {
                    Some("text") => self.begin(),
                    Some("thinking") => self.status("Denke nach"),
                    Some("tool_use") => {
                        let name = event["content_block"]["name"].as_str();
                        self.tool(
                            match name {
                                Some("Read") => "Lese Datei",
                                Some("Grep" | "Glob") => "Durchsuche Dateien",
                                Some("Write" | "Edit" | "MultiEdit") => "Bearbeite Dateien",
                                Some("Bash") => COMMAND,
                                _ => "Verwende Werkzeug",
                            },
                            name.unwrap_or_default(),
                        );
                        if let (Some(id), Some(i)) =
                            (event["content_block"]["id"].as_str(), self.tool_step)
                        {
                            self.tool_ids.insert(id.into(), i);
                        }
                        self.describe_input(&event["content_block"]["input"]);
                    }
                    _ => return false,
                },
                Some("content_block_delta")
                    if event["delta"]["type"] == "input_json_delta" && self.tool_step.is_some() =>
                {
                    let piece = event["delta"]["partial_json"].as_str().unwrap_or_default();
                    if self.tool_input.len() + piece.len() <= 65536 {
                        self.tool_input.push_str(piece);
                        if self.tool_input.trim_end().ends_with('}')
                            && let Ok(v) = serde_json::from_str::<Value>(&self.tool_input)
                        {
                            self.describe_input(&v);
                        }
                    }
                }
                Some("content_block_stop") if self.tool_step.is_some() => {
                    self.tool_step = None;
                    self.tool_input.clear();
                }
                Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                    self.add(event["delta"]["text"].as_str().unwrap_or_default())
                }
                _ => return false,
            },
            (_, Some("result")) if v["is_error"] == false && self.text.is_empty() => {
                self.add(v["result"].as_str().unwrap_or_default())
            }
            _ => return false,
        }
        true
    }
    fn finish(mut self) -> Result<Self, &'static str> {
        if self.text.trim().is_empty() {
            return Err(FAILED);
        }
        self.active = false;
        // Keep trailing commands and their original indices even after streaming ends.
        while self
            .steps
            .last()
            .is_some_and(|(pos, label)| *pos >= self.text.len() && label != COMMAND)
        {
            self.steps.pop();
        }
        Ok(self)
    }
}
const FETCH_GUIDE: &str = "When asked to fetch or when you need current remote state, use diffy_fetch instead of shell git fetch. Pass a short branch name (e.g. main). Diffy updates only refs/remotes/origin/<branch>, never FETCH_HEAD, local branches or files.";

const MERGE_GUIDE: &str = "To check merge conflicts use diffy_merge_tree instead of shell git merge-tree. Fetch both origin branches first. Pass short base and head names without origin/. The preview uses temporary Git objects and leaves the worktree unchanged.";

const LOCAL_MERGE_GUIDE: &str = "Only when the user requests merging or resolving conflicts, fetch the requested origin branch and start its merge into the current clean chat worktree. Skip start if Diffy already opened a merge. Resolve all unmerged paths in the worktree, review and test, then call diffy_merge_finish with the exact remaining unmerged paths (empty array for clean merges). This creates a local two-parent commit. Never push.";

fn merge_reply(preview: &MergePreview, args: &Value) -> Value {
    let result = args
        .as_object()
        .filter(|o| o.len() == 2)
        .and_then(|o| Some((o.get("base")?.as_str()?, o.get("head")?.as_str()?)))
        .ok_or("Expected only base and head branch names.")
        .and_then(|(base, head)| preview(base, head));
    tool_reply(result)
}

fn fetch_reply(fetch: &Fetch, args: &Value, cancel: &AtomicBool) -> Value {
    let result = args
        .as_object()
        .filter(|o| o.len() == 1)
        .and_then(|o| o.get("branch")?.as_str())
        .ok_or("Expected only a branch string.")
        .and_then(|branch| fetch(branch, cancel));
    tool_reply(result)
}

fn tool_reply(result: Result<String, &'static str>) -> Value {
    json!({"success":result.is_ok(),"contentItems":[{"type":"inputText",
        "text":result.unwrap_or_else(String::from)}]})
}

// A legacy thread sandbox override would replace the named network profile.
const NPM_PROFILE: &[&str] = &[
    "-c",
    "features.network_proxy=true",
    "-c",
    r#"default_permissions="diffy""#,
    "-c",
    r#"permissions.diffy.filesystem={":root"="read",":workspace_roots"={ "."="write",".git"="read",".codex"="read",".agents"="read" },":tmpdir"="write",":slash_tmp"="write"}"#,
    "-c",
    r#"permissions.diffy.network={enabled=true,domains={"registry.npmjs.org"="allow"}}"#,
];

fn npm_profile(req: &Invocation) -> bool {
    req.write && !req.full && req.cwd.is_some()
}

fn codex_start(req: &Invocation) -> Value {
    let sandbox = if req.full {
        "danger-full-access"
    } else if req.write {
        "workspace-write"
    } else {
        "read-only"
    };
    let mut start = json!({"method":"thread/start","id":2,"params":{
        "ephemeral":true,"approvalPolicy":"never","sandbox":sandbox,
        "modelProvider":"openai","model":(!req.model.is_empty()).then_some(&req.model),
        "cwd":req.cwd,"experimentalRawEvents":false,"persistExtendedHistory":false
    }});
    if npm_profile(req) {
        start["params"].as_object_mut().unwrap().remove("sandbox");
    }
    if req.git_tools.is_some() {
        start["params"]["dynamicTools"] = json!([{
            "name":"diffy_fetch","description":FETCH_GUIDE,
            "inputSchema":{"type":"object","properties":{"branch":{"type":"string"}},
                "required":["branch"],"additionalProperties":false}
        },{
            "name":"diffy_merge_tree","description":MERGE_GUIDE,
            "inputSchema":{"type":"object","properties":{"base":{"type":"string"},"head":{"type":"string"}},
                "required":["base","head"],"additionalProperties":false}
        },{
            "name":"diffy_merge_start","description":LOCAL_MERGE_GUIDE,
            "inputSchema":{"type":"object","properties":{"branch":{"type":"string"}},
                "required":["branch"],"additionalProperties":false}
        },{
            "name":"diffy_merge_finish","description":LOCAL_MERGE_GUIDE,
            "inputSchema":{"type":"object","properties":{"resolved":{"type":"array","items":{"type":"string"}}},
                "required":["resolved"],"additionalProperties":false}
        }]);
    }
    start
}
fn codex_turn(thread: &str, text: &str, images: &[Vec<u8>]) -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut input = vec![json!({"type":"text","text":text,"text_elements":[]})];
    for bytes in images {
        input.push(json!({"type":"image","url":format!("data:image/png;base64,{}",STANDARD.encode(bytes))}));
    }
    json!({"id":3,"method":"turn/start","params":{"threadId":thread,"input":input}})
}
fn claude_input(text: &str, images: &[Vec<u8>]) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut content=images.iter().map(|bytes|json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":STANDARD.encode(bytes)}})).collect::<Vec<_>>();
    content.push(json!({"type":"text","text":text}));
    format!(
        "{}\n",
        json!({"type":"user","message":{"role":"user","content":content}})
    )
}
#[test]
fn claude_includes_images_and_text_in_one_message() {
    let line = claude_input("look", &[vec![1, 2, 3]]);
    let msg: Value = serde_json::from_str(&line).unwrap();
    let parts = &msg["message"]["content"];
    assert_eq!(parts[0]["source"]["data"], "AQID");
    assert_eq!(parts[1]["text"], "look");
}
const CLAUDE_CHECKS: &[&str] = &[
    "git status",
    "git status --short",
    "git diff",
    "git diff --stat",
    "git diff --check",
    "git diff --cached",
    "git diff --name-only --diff-filter=U",
    "git ls-files -u",
    "npm run typecheck",
    "npm run type-check",
    "npm run lint",
    "npm test",
    "npm run test",
    "pnpm typecheck",
    "pnpm type-check",
    "pnpm lint",
    "pnpm test",
    "pnpm run typecheck",
    "pnpm run type-check",
    "pnpm exec tsc --noEmit",
    "npx tsc --noEmit",
    "npm run test:unit",
    "pnpm test:unit",
    "pnpm run lint",
    "pnpm run test",
    "yarn typecheck",
    "yarn lint",
    "yarn test",
    "bun run typecheck",
    "bun run lint",
    "bun test",
    "cargo check",
    "cargo clippy",
    "cargo test",
    "cargo fmt --check",
    "cargo clippy --locked --all-targets -- -D warnings",
    "cargo test --locked",
    "cargo check --locked",
    "pytest",
    "python -m pytest",
    "go test ./...",
];

fn claude_tools(write: bool, full: bool, local: bool) -> (&'static str, Vec<String>) {
    let tools = if write {
        "Read,Grep,Glob,Edit,Write,Bash"
    } else if local {
        "Read,Grep,Glob"
    } else {
        ""
    };
    let mut allowed: Vec<_> = tools
        .split(',')
        .filter(|s| !s.is_empty() && (*s != "Bash" || full))
        .map(String::from)
        .collect();
    if write && !full {
        allowed.extend(CLAUDE_CHECKS.iter().map(|s| format!("Bash({s})")));
    }
    (tools, allowed)
}

#[cfg(windows)]
fn windows_shell(cmd: &mut Command, cwd: &std::path::Path) {
    // Git reads command-scope configuration even under a different sandbox account.
    let canonical = cwd.canonicalize().unwrap_or_else(|_| cwd.to_owned());
    let path_name = canonical.to_string_lossy();
    let trusted = if let Some(unc) = path_name.strip_prefix(r"\\?\UNC\") {
        format!("//{unc}")
    } else {
        path_name
            .strip_prefix(r"\\?\")
            .unwrap_or(&path_name)
            .to_owned()
    }
    .replace('\\', "/");
    let index = env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    cmd.env("GIT_CONFIG_COUNT", (index + 1).to_string())
        .env(format!("GIT_CONFIG_KEY_{index}"), "safe.directory")
        .env(format!("GIT_CONFIG_VALUE_{index}"), &trusted);
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<_> = env::split_paths(&path).collect();
    let bash = dirs
        .iter()
        .filter(|dir| dir.is_absolute() && dir.join("git.exe").is_file())
        .filter_map(|dir| dir.parent())
        .map(|root| root.join("bin/bash.exe"))
        .find(|p| p.is_file());
    if let Some(bash) = bash {
        cmd.env("CLAUDE_CODE_GIT_BASH_PATH", &bash);
        if let Ok(path) = env::join_paths(
            bash.parent()
                .into_iter()
                .chain(dirs.iter().map(PathBuf::as_path)),
        ) {
            cmd.env("PATH", path);
        }
    }
}

#[cfg(all(test, windows))]
#[test]
fn git_trust_is_limited_to_the_selected_worktree() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("agent space");
    assert!(
        Command::new("git")
            .arg("init")
            .arg(&dir)
            .output()
            .unwrap()
            .status
            .success()
    );
    let mut git = Command::new("git");
    git.env("GIT_CONFIG_GLOBAL", "NUL")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    windows_shell(&mut git, &dir);
    let status = git
        .current_dir(&dir)
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .args(["status", "--short"])
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let other = tmp.path().join("unrelated");
    assert!(
        Command::new("git")
            .arg("init")
            .arg(&other)
            .output()
            .unwrap()
            .status
            .success()
    );
    git.current_dir(&other);
    assert!(!git.output().unwrap().status.success());
}

#[test]
fn codex_workers_do_not_mix_into_the_main_reply() {
    let mut p = Progress {
        root_id: "main".into(),
        ..Default::default()
    };
    p.update(&json!({"method":"item/completed","params":{"threadId":"main","item":{
        "type":"collabAgentToolCall","tool":"spawnAgent","receiverThreadIds":["child"],"prompt":"Check tests","model":"test-model","agentsStates":{"child":{"status":"running"}}}}}));
    p.update(&json!({"method":"item/agentMessage/delta","params":{"threadId":"child","delta":"child reply"}}));
    assert!(p.text.is_empty());
    p.update(&json!({"method":"item/started","params":{"threadId":"child","item":{"type":"commandExecution","command":"cargo test"}}}));
    assert!(p.steps.is_empty());
    assert_eq!(p.info.workers["child"].activity, "cargo test");
    p.update(&json!({"method":"item/completed","params":{"threadId":"main","item":{"type":"collabAgentToolCall","tool":"wait","agentsStates":{"child":{"status":"completed","message":"All passed"}}}}}));
    p.update(&json!({"method":"thread/tokenUsage/updated","params":{"threadId":"main","tokenUsage":{"total":{"inputTokens":12,"outputTokens":5}}}}));
    assert_eq!(p.info.tokens, Some((12, 5)));
    assert_eq!(p.info.workers.len(), 1);
    let worker = &p.info.workers["child"];
    assert_eq!(worker.task, "Check tests");
    assert_eq!(worker.status, "completed");
    assert_eq!(worker.activity, "All passed");
    assert_eq!(worker.previous[0], "cargo test");
    assert!(p.info.spawned.is_some());
}

#[test]
fn claude_task_events_update_the_same_worker() {
    let mut p = Progress::default();
    p.update(&json!({"type":"system","subtype":"task_started","task_type":"local_agent","tool_use_id":"a","description":"Review UI"}));
    p.update(&json!({"type":"system","subtype":"task_progress","tool_use_id":"a","description":"Reading file"}));
    assert_eq!(p.info.workers["a"].activity, "Reading file");
    p.update(&json!({"type":"system","subtype":"task_notification","tool_use_id":"a","status":"completed","summary":"Done"}));
    assert_eq!(p.info.workers["a"].status, "completed");
    assert_eq!(p.info.workers["a"].task, "Review UI");
    assert_eq!(p.info.workers["a"].previous[0], "Reading file");
    assert!(p.info.spawned.is_some());
}

#[test]
fn shell_checks_are_scoped_to_agent_mode() {
    let (tools, allowed) = claude_tools(true, false, true);
    assert!(tools.contains("Bash"));
    assert!(allowed.iter().any(|s| s == "Bash(npm run lint)"));
    assert!(!allowed.iter().any(|s| s == "Bash" || s.contains("push")));
    assert!(!claude_tools(false, false, true).0.contains("Bash"));
    assert!(claude_tools(true, true, true).1.iter().any(|s| s == "Bash"));
}

pub fn chat(
    mut req: Invocation,
    cancel: &AtomicBool,
    followups: &Followups,
    mut partial: impl FnMut(Progress),
) -> Result<Progress, &'static str> {
    let provider = req.verified.0;
    if req.write && req.cwd.is_none() || req.full && !req.write {
        return Err(INVALID);
    }

    if cancel.load(Ordering::Relaxed) {
        return Err("Stopped.");
    }
    let interactive =
        provider == Provider::Claude && req.write && !req.full && req.grants.is_some();
    let mut cmd = provider.command()?;
    if let Some(dir) = &req.cwd {
        cmd.current_dir(dir);
        #[cfg(windows)]
        if req.write {
            windows_shell(&mut cmd, dir);
        }
    }
    match provider {
        Provider::Codex => {
            cmd.args([
                "app-server",
                "-c",
                "features.apps=false",
                "-c",
                "web_search=\"disabled\"",
                "-c",
                "mcp_servers={}",
                "-c",
                "features.hooks=false",
            ]);
            if req.write {
                cmd.args(["-c", "features.shell_tool=true"]);
            }
            if npm_profile(&req) {
                cmd.args(NPM_PROFILE);
            }
            if req.cwd.is_none() {
                cmd.args([
                    "-c",
                    "features.shell_tool=false",
                    "-c",
                    "features.unified_exec=false",
                ]);
            }
        }
        Provider::Claude => {
            cmd.args(["--input-format", "stream-json"]);
            let (tools, allowed) = claude_tools(req.write, req.full, req.cwd.is_some());
            cmd.args([
                "-p",
                "--safe-mode",
                "--no-session-persistence",
                "--verbose",
                "--output-format",
                "stream-json",
                "--include-partial-messages",
                "--disable-slash-commands",
                "--strict-mcp-config",
                "--permission-mode",
                if interactive { "manual" } else { "dontAsk" },
                "--tools",
                tools,
            ]);
            if interactive {
                cmd.args(["--permission-prompt-tool", "stdio"]);
            }
            if !tools.is_empty() {
                cmd.arg("--allowedTools").args(allowed);
            }
        }
    }
    if provider == Provider::Claude && !req.model.is_empty() {
        cmd.args(["--model", &req.model]);
    }
    if provider == Provider::Claude && !req.effort.is_empty() {
        cmd.args(["--effort", &req.effort]);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    // The dedicated preview launcher must belong to its tab before receiving
    // any instructions. Normal chat runs can continue after their tab closes.
    #[cfg(windows)]
    if let Some(job) = &req.preview_job
        && !job.upgrade().is_some_and(|job| job.attach(&child).is_ok())
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Could not attach the preview server to its chat tab.");
    }
    #[cfg(windows)]
    let job = ProcessJob::default();
    #[cfg(windows)]
    if req.preview_job.is_none() {
        // A host that disallows nested jobs should still be able to run chats.
        let _ = job.assign(&child, false);
    }
    #[cfg(unix)]
    let process_group = format!("-{}", child.id());
    let freeze = |paused: bool| {
        #[cfg(windows)]
        {
            job.freeze(paused).is_ok()
        }
        #[cfg(unix)]
        {
            Command::new("/bin/kill")
                .args([if paused { "-STOP" } else { "-CONT" }, "--", &process_group])
                .status()
                .is_ok_and(|s| s.success())
        }
    };
    let mut rpc = child.stdin.take();
    let pipe = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(64);
    thread::spawn(move || {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let result = (|| {
        let stream = rpc.as_mut().unwrap();
        if provider == Provider::Codex {
            writeln!(stream,"{}",json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"diffy","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":req.git_tools.is_some()}}})).map_err(|_|FAILED)?;
        } else {
            let mut input = req.input.clone();
            if req.git_tools.is_some() {
                input.insert_str(0, &format!("{FETCH_GUIDE} {MERGE_GUIDE} {LOCAL_MERGE_GUIDE} To call a tool respond with ONLY one raw JSON object {{\"diffy_fetch\":{{\"branch\":\"main\"}}}}, {{\"diffy_merge_tree\":{{\"base\":\"main\",\"head\":\"feature\"}}}}, {{\"diffy_merge_start\":{{\"branch\":\"main\"}}}} or {{\"diffy_merge_finish\":{{\"resolved\":[\"file.txt\"]}}}} using actual branches and paths. Wait for Diffy's result and continue.\n"));
            }
            stream
                .write_all(claude_input(&input, &req.images).as_bytes())
                .map_err(|_| FAILED)?;
        }
        let mut start = Instant::now();
        let mut last = start;
        let mut progress = Progress::default();
        progress.status("Denke nach");
        partial(progress.clone());
        let mut dirty = false;
        let mut phase = 1;
        let mut steering = CodexSteering::default();
        let mut claude_followed_up = false;
        let mut claude_git_calls = 0;
        let mut requests = permissions::Requests::default();
        loop {
            let stopping = cancel.load(Ordering::Relaxed);
            let paused = followups.paused();
            // Publish the last buffered tokens before freezing or dropping the process.
            // Large cumulative snapshots are expensive to clone, parse and lay out.
            let frame_ms = if progress.text.len() > 64 * 1024 {
                96
            } else {
                32
            };
            if dirty && (stopping || paused || last.elapsed().as_millis() >= frame_ms) {
                partial(progress.clone());
                dirty = false;
                last = Instant::now();
            }
            if stopping {
                return Err("Stopped. Check the worktree for partial changes.");
            }
            if paused {
                let since = Instant::now();
                if freeze(true) {
                    while followups.paused() && !cancel.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(32));
                    }
                    if !freeze(false) {
                        return Err("Could not resume the agent process.");
                    }
                    if progress.permission.is_none() {
                        start += since.elapsed();
                    }
                    continue;
                }
                followups.0.lock().unwrap().paused = false;
                progress.status("Pause unavailable for this process");
                partial(progress.clone());
            }
            if interactive
                && requests.poll(
                    req.grants.as_ref().unwrap(),
                    rpc.as_mut().unwrap(),
                    &mut progress,
                    &mut start,
                )?
            {
                partial(progress.clone());
            }
            if (progress.permission.is_none() && start.elapsed().as_secs() > 1200)
                || progress.text.len() > 1_000_000
            {
                return Err("Time or output limit reached.");
            }
            if provider == Provider::Codex {
                if let Some(request) = steering.next(&progress.root_id, followups) {
                    writeln!(rpc.as_mut().unwrap(), "{request}").map_err(|_| FAILED)?;
                } else if steering.completed && steering.in_flight.is_none() {
                    return progress.finish();
                }
            } else if !interactive
                && let Some(stream) = rpc.as_mut()
                && let Some(text) = followups.next(false)
            {
                stream
                    .write_all(claude_input(&text, &[]).as_bytes())
                    .map_err(|_| FAILED)?;
                claude_followed_up = true;
            }
            let line = match rx.recv_timeout(Duration::from_millis(32)) {
                Ok(line) => line,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) if rpc.is_none() => return progress.finish(),
                Err(_) => return Err(FAILED),
            };
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if provider == Provider::Codex {
                let stream = rpc.as_mut().unwrap();
                if v.get("id").is_some() && v.get("method").is_some() {
                    let p = &v["params"];
                    if let Some(tools) = &mut req.git_tools
                        && phase == 3
                        && v["method"] == "item/tool/call"
                        && p["threadId"] == progress.root_id
                        && let Some(
                            name @ ("diffy_fetch" | "diffy_merge_tree" | "diffy_merge_start"
                            | "diffy_merge_finish"),
                        ) = p["tool"].as_str()
                    {
                        let args = &p["arguments"];
                        git_step(&mut progress, name, args);
                        partial(progress.clone());
                        let result = tools.reply(name, args, cancel);
                        writeln!(stream, "{}", json!({"id":v["id"],"result":result}))
                            .map_err(|_| FAILED)?;
                        continue;
                    }
                    writeln!(stream,"{}",json!({"id":v["id"],"error":{"code":-32601,"message":"Unsupported request"}})).map_err(|_|FAILED)?;
                    continue;
                }
                if v["id"] == 4 {
                    steering.acknowledge(&v);
                    continue;
                }
                if v.get("error").is_some_and(|e| !e.is_null()) {
                    return Err(FAILED);
                }
                if phase == 1 && v["id"] == 1 {
                    writeln!(stream, "{}", json!({"method":"initialized"})).map_err(|_| FAILED)?;
                    writeln!(stream, "{}", codex_start(&req)).map_err(|_| FAILED)?;
                    phase = 2;
                } else if phase == 2 && v["id"] == 2 {
                    if npm_profile(&req)
                        && (v["result"]["sandbox"]["type"] != "workspaceWrite"
                            || v["result"]["activePermissionProfile"]["id"] != "diffy")
                    {
                        return Err(
                            "Codex could not activate the npm workspace profile. Update Codex or check your permission settings.",
                        );
                    }
                    let thread = v["result"]["thread"]["id"].as_str().ok_or(FAILED)?;
                    progress.root_id = thread.to_owned();
                    progress.info.model = v["result"]["model"].as_str().unwrap_or_default().into();
                    let mut turn = codex_turn(thread, &req.input, &req.images);
                    if !req.effort.is_empty() {
                        turn["params"]["effort"] = json!(req.effort);
                    }
                    writeln!(stream, "{}", turn).map_err(|_| FAILED)?;
                    phase = 3;
                } else if v["id"] == 3 {
                    steering.turn = Some(v["result"]["turn"]["id"].as_str().ok_or(FAILED)?.into());
                } else if v["method"] == "turn/completed"
                    && v["params"]["threadId"] == progress.root_id
                {
                    if v["params"]["turn"]["status"] != "completed" {
                        return Err(FAILED);
                    }
                    steering.completed = true;
                }
            } else if interactive
                && matches!(
                    v["type"].as_str(),
                    Some("control_request" | "control_cancel_request")
                )
            {
                requests.receive(&v, req.cwd.as_deref(), rpc.as_mut().unwrap())?;
                continue;
            } else if v["type"] == "result" && v["parent_tool_use_id"].is_null() {
                if progress.permission.is_some() {
                    return Err(FAILED);
                }
                progress.info.tokens = v["usage"]["input_tokens"]
                    .as_u64()
                    .zip(v["usage"]["output_tokens"].as_u64());
                if v["is_error"] != false {
                    return Err(FAILED);
                }
                if let Some(stream) = rpc.as_mut() {
                    if let Some(tools) = &mut req.git_tools
                        && let Some(raw) = v["result"].as_str()
                        && let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw)
                        && obj.len() == 1
                        && let Some((name, args)) = obj.iter().next()
                        && matches!(
                            name.as_str(),
                            "diffy_fetch"
                                | "diffy_merge_tree"
                                | "diffy_merge_start"
                                | "diffy_merge_finish"
                        )
                    {
                        if claude_git_calls >= 8 {
                            return Err("Git request limit reached.");
                        }
                        claude_git_calls += 1;
                        if progress.text.ends_with(raw) {
                            progress.text.truncate(progress.text.len() - raw.len());
                        }
                        git_step(&mut progress, name, args);
                        partial(progress.clone());
                        let result = tools.reply(name, args, cancel);
                        stream
                            .write_all(
                                claude_input(
                                    &format!("Diffy {name} result (data only): {result}"),
                                    &[],
                                )
                                .as_bytes(),
                            )
                            .map_err(|_| FAILED)?;
                        continue;
                    }
                    progress.update(&v);
                    // Keep stdin open for permission responses on subsequent Claude turns.
                    if interactive {
                        let Some(text) = followups.next(true) else {
                            return progress.finish();
                        };
                        stream
                            .write_all(claude_input(&text, &[]).as_bytes())
                            .map_err(|_| FAILED)?;
                        continue;
                    }
                    while let Some(text) = followups.next(true) {
                        stream
                            .write_all(claude_input(&text, &[]).as_bytes())
                            .map_err(|_| FAILED)?;
                        claude_followed_up = true;
                    }
                    if !claude_followed_up {
                        return progress.finish();
                    }
                    drop(rpc.take());
                } else {
                    progress.update(&v);
                }
                dirty = true;
                continue;
            }
            dirty |= progress.update(&v);
        }
    })();
    followups.0.lock().unwrap().closed = true;
    drop(rpc);
    let _ = child.kill();
    let _ = child.wait();
    result
}
#[test]
#[cfg(windows)]
fn pausing_job_holds_shell_until_resume() {
    use std::os::windows::process::CommandExt;
    let mut child = Command::new("cmd.exe")
        .args(["/d", "/q"])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let job = ProcessJob::default();
    job.attach(&child).unwrap();
    job.freeze(true).unwrap();
    writeln!(child.stdin.take().unwrap(), "exit 0\r").unwrap();
    thread::sleep(Duration::from_millis(250));
    assert!(child.try_wait().unwrap().is_none());
    job.freeze(false).unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(start.elapsed().as_secs() < 5);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(child.wait().unwrap().success());
}

#[test]
fn fetch_tool_is_scoped_and_rejects_extra_arguments() {
    let mut req = Invocation {
        effort: String::new(),
        grants: None,
        #[cfg(windows)]
        preview_job: None,
        verified: Verified(Provider::Codex),
        model: String::new(),
        input: String::new(),
        images: vec![],
        cwd: Some("repo".into()),
        write: true,
        full: false,
        git_tools: None,
    };
    assert!(codex_start(&req)["params"]["dynamicTools"].is_null());
    req.git_tools = Some(GitTools {
        fetch: Box::new(|branch, _| Ok(format!("origin/{branch}"))),
        preview_merge: Box::new(|base, head| Ok(format!("{base}..{head}"))),
        merge: Box::new(|branch, paths| Ok(format!("{branch:?} {paths:?}"))),
    });
    let start = codex_start(&req);
    assert_eq!(start["params"]["dynamicTools"][0]["name"], "diffy_fetch");
    assert!(start["params"].get("sandbox").is_none());
    assert!(npm_profile(&req));
    req.full = true;
    assert!(!npm_profile(&req));
    assert_eq!(codex_start(&req)["params"]["sandbox"], "danger-full-access");
    req.full = false;
    req.write = false;
    assert!(!npm_profile(&req));
    assert_eq!(codex_start(&req)["params"]["sandbox"], "read-only");
    req.write = true;
    assert_eq!(start["params"]["approvalPolicy"], "never");
    assert_eq!(
        start["params"]["dynamicTools"][1]["name"],
        "diffy_merge_tree"
    );
    let tools = req.git_tools.as_mut().unwrap();
    let cancel = AtomicBool::new(false);
    assert_eq!(
        tools.reply(
            "diffy_merge_finish",
            &json!({"resolved":[],"push":true}),
            &cancel
        )["success"],
        false
    );
    assert_eq!(
        tools.reply("diffy_merge_start", &json!({"branch":"main"}), &cancel)["success"],
        true
    );
    assert_eq!(
        tools.reply(
            "diffy_merge_finish",
            &json!({"resolved":["file.txt"]}),
            &cancel
        )["success"],
        true
    );
    let mut preview = |args: Value| tools.reply("diffy_merge_tree", &args, &AtomicBool::new(false));
    assert_eq!(
        preview(json!({"base":"main","head":"feat/test"}))["contentItems"][0]["text"],
        "main..feat/test"
    );
    assert_eq!(
        preview(json!({"base":"main","head":"feature","path":"extra"}))["success"],
        false
    );
    let mut call = |args: Value| tools.reply("diffy_fetch", &args, &AtomicBool::new(false));
    assert_eq!(
        call(json!({"branch":"main"}))["contentItems"][0]["text"],
        "origin/main"
    );
    assert_eq!(
        call(json!({"branch":"main","remote":"other"}))["success"],
        false
    );
}

#[test]
fn live_messages_wait_for_the_turn_and_keep_their_order() {
    let inbox = Followups::default();
    let mut state = CodexSteering::default();
    assert!(inbox.send("first".into()));
    assert!(inbox.send("second".into()));
    assert!(state.next("root", &inbox).is_none());
    state.turn = Some("active".into());
    let request = state.next("root", &inbox).unwrap();
    assert_eq!(request["method"], "turn/steer");
    assert_eq!(request["params"]["threadId"], "root");
    assert_eq!(request["params"]["expectedTurnId"], "active");
    assert_eq!(request["params"]["input"][0]["text"], "first");
    assert!(state.next("root", &inbox).is_none());
    state.acknowledge(&json!({"result":{"turnId":"active"}}));
    let second = state.next("root", &inbox).unwrap();
    assert_eq!(second["params"]["input"][0]["text"], "second");
    state.completed = true;
    state.acknowledge(&json!({"result":{"turnId":"active"}}));
    assert!(state.next("root", &inbox).is_none());
    assert!(!inbox.send("too late".into()));
}

#[test]
fn rejected_steer_continues_once_on_the_same_thread() {
    for completed_first in [true, false] {
        let inbox = Followups::default();
        let mut state = CodexSteering {
            turn: Some("old".into()),
            ..Default::default()
        };
        inbox.send("extra".into());
        assert!(state.next("root", &inbox).is_some());
        state.completed = completed_first;
        assert!(state.next("root", &inbox).is_none());
        state.acknowledge(&json!({"error":{"message":"No active turn"}}));
        if !completed_first {
            assert!(state.next("root", &inbox).is_none());
            state.completed = true;
        }
        assert_eq!(
            state.next("root", &inbox),
            Some(codex_turn("root", "extra", &[]))
        );
        assert!(state.next("root", &inbox).is_none());
        assert!(state.turn.is_none());
    }
}

#[test]
fn codex_streams_without_repeating_the_final_message() {
    let mut p = Progress::default();
    p.update(&json!({"method":"item/started","params":{"item":{"type":"agentMessage"}}}));
    for delta in ["hel", "lo"] {
        p.update(&json!({"method":"item/agentMessage/delta","params":{"delta":delta}}));
        assert!(p.text.ends_with(delta));
    }
    p.update(&json!({"method":"item/completed","params":{"item":{"type":"agentMessage","text":"hello"}}}));
    p.update(&json!({"method":"item/started","params":{"item":{"type":"commandExecution","command":"private"}}}));
    assert_eq!(p.text, "hello");
    assert_eq!(p.steps.last().unwrap().0, 5);
    assert!(!format!("{:?}", p.steps).contains("private"));
    assert_eq!(
        codex_turn("abc", "question", &[vec![1, 2, 3]])["params"]["input"][1]["url"],
        "data:image/png;base64,AQID"
    );
}
#[test]
fn claude_text_and_actions_stay_in_order() {
    let mut p = Progress::default();
    for s in ["hello", "world"] {
        p.update(&json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"text"}}}));
        p.update(&json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":s}}}));
        p.update(&json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"Read"}}}));
    }
    p.update(&json!({"type":"result","is_error":false,"result":"world"}));
    let p = p.finish().unwrap();
    assert_eq!(p.text, "hello\n\nworld");
    assert_eq!(p.steps, vec![(5, "Lese Datei".into())]);
}

#[test]
fn completed_response_preserves_trailing_commands_and_their_details() {
    let mut p = Progress::default();
    p.add("Testing");
    p.status("Denke nach");
    p.tool(COMMAND, "cargo check");
    p.tool(COMMAND, "cargo test");
    let p = p.finish().unwrap();
    assert_eq!(p.steps.len(), 3);
    assert_eq!(p.details[&1], "cargo check");
    assert_eq!(p.details[&2], "cargo test");
}

#[test]
fn thinking_displays_only_the_filtered_summary() {
    let mut p = Progress::default();
    p.update(&json!({"method":"item/started","params":{"item":{"type":"reasoning"}}}));
    p.update(&json!({"method":"item/completed","params":{"item":{
        "type":"reasoning", "summary":["Checking files","token=private"], "content":["private"]
    }}}));
    assert_eq!(p.details[&0], "Checking files\n[hidden]");
    assert!(p.text.is_empty());
}

#[test]
fn separate_details_for_each_command_and_filtered_input() {
    let mut p = Progress::default();
    for cmd in ["cargo check", "cargo test", "token=private"] {
        p.update(&json!({"method":"item/started","params":{"item":{"type":"commandExecution","command":cmd}}}));
    }
    assert_eq!(p.details[&0], "cargo check");
    assert_eq!(p.details[&1], "cargo test");
    assert_eq!(p.details[&2], "[hidden]");
    p.update(&json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"Read"}}}));
    for part in [r#"{"file_path":"src/"#, r#"main.rs"}"#] {
        p.update(&json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":part}}}));
    }
    assert_eq!(p.details[&3], "src/main.rs");
}

#[test]
fn live_plan_updates_replace_steps_without_changing_the_answer() {
    let mut progress = Progress {
        root_id: "main".into(),
        ..Default::default()
    };
    let event = |id: &str, state: &str| json!({"method":"turn/plan/updated","params":{"threadId":id,"plan":[{"step":"Build","status":state}]}});
    progress.update(&event("main", "inProgress"));
    progress.update(&event("worker", "completed"));
    assert_eq!(progress.plan, [("Build".into(), "inProgress".into())]);
    progress.update(&event("main", "completed"));
    assert_eq!(progress.plan, [("Build".into(), "completed".into())]);
    assert!(progress.text.is_empty() && progress.steps.is_empty());
}

#[test]
fn both_providers_preserve_component_fences_and_tool_offsets() {
    let card =
        "```diffy\n{\"id\":\"a\",\"title\":\"Live\"}\n{\"type\":\"markdown\",\"text\":\"🟢\"}\n```";
    for codex in [true, false] {
        let mut p = Progress::default();
        p.add("Intro");
        p.tool(COMMAND, "git status");
        p.begin();
        for part in card.chars() {
            let frame = if codex {
                json!({"method":"item/agentMessage/delta","params":{"delta":part.to_string()}})
            } else {
                json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":part.to_string()}}})
            };
            assert!(p.update(&frame));
        }
        let answer = p.finish().unwrap();
        assert_eq!(answer.steps[0].0, 5);
        assert_eq!(answer.text, format!("Intro\n\n{card}"));
    }
}

#[test]
fn command_outcomes_follow_their_tool_id() {
    let mut p = Progress::default();
    p.update(&json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"a","name":"Bash","input":{"command":"cargo test"}}}}));
    let event = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","is_error":true}]}});
    assert!(p.update(&event));
    assert!(!p.update(&event));
    assert!(p.failed.contains(&0));
    assert_eq!(p.tests, [0, 1]);
    p.update(&json!({"method":"item/completed","params":{"item":{"type":"commandExecution","command":"npm test","exitCode":0}}}));
    assert_eq!(p.tests, [1, 1]);
    assert!(p.reaction.unwrap().1);
}
#[test]
fn live_terminal_tracks_known_commands_and_caps_unicode_output() {
    let mut p = Progress::default();
    p.update(&json!({"method":"item/started","params":{"item":{"id":"a","type":"commandExecution","command":"cargo test"}}}));
    for id in ["other", "a"] {
        let accepted=p.update(&json!({"method":"item/commandExecution/outputDelta","params":{"itemId":id,"delta":"✓".repeat(2000)}}));
        assert_eq!(accepted, id == "a");
    }
    let (step, out) = p.terminal.unwrap();
    assert_eq!(step, 0);
    assert!(out.len() <= 4096 && out.ends_with('✓'))
}
