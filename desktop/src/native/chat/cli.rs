use super::*;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};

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
pub struct Invocation {
    pub verified: Verified,
    pub model: String,
    pub input: String,
    pub images: Vec<Vec<u8>>,
    pub cwd: Option<PathBuf>,
    pub write: bool,
    pub full: bool,
}
#[derive(Clone, Default)]
pub struct Progress {
    pub text: String,
    pub steps: Vec<(usize, String)>,
    pub active: bool,
    pub details: BTreeMap<usize, String>,
    tool_input: String,
    tool_step: Option<usize>,
    message_start: usize,
}
impl Progress {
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
        match (v["method"].as_str(), v["type"].as_str()) {
            (Some("item/started"), _) => match item["type"].as_str() {
                Some("agentMessage") => self.begin(),
                Some("reasoning") => self.status("Denke nach"),
                Some("commandExecution") => {
                    self.tool(COMMAND, item["command"].as_str().unwrap_or_default())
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
                Some("agentMessage") => {
                    if let Some(full) = item["text"].as_str()
                        && let Some(suffix) = full.strip_prefix(&self.text[self.message_start..])
                    {
                        self.add(suffix);
                    }
                    self.status("Denke nach");
                }
                Some("commandExecution" | "fileChange" | "mcpToolCall" | "dynamicToolCall") => {
                    self.status("Denke nach")
                }
                _ => return false,
            },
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
fn codex_start(req: &Invocation) -> Value {
    let sandbox = if req.full {
        "danger-full-access"
    } else if req.write {
        "workspace-write"
    } else {
        "read-only"
    };
    json!({"method":"thread/start","id":2,"params":{
        "ephemeral":true,"approvalPolicy":"never","sandbox":sandbox,
        "modelProvider":"openai","model":(!req.model.is_empty()).then_some(&req.model),
        "cwd":req.cwd,"experimentalRawEvents":false,"persistExtendedHistory":false
    }})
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
pub fn chat(
    req: Invocation,
    cancel: &AtomicBool,
    mut partial: impl FnMut(Progress),
) -> Result<Progress, &'static str> {
    let provider = req.verified.0;
    if req.write && req.cwd.is_none() || req.full && !req.write {
        return Err(INVALID);
    }

    if cancel.load(Ordering::Relaxed) {
        return Err("Stopped.");
    }
    let mut cmd = provider.command()?;
    if let Some(dir) = &req.cwd {
        cmd.current_dir(dir);
    }
    let mut input = String::new();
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
            if req.images.is_empty() {
                input = req.input.clone();
            } else {
                cmd.args(["--input-format", "stream-json"]);
                input = claude_input(&input, &req.images);
            }
            let tools = if req.full {
                "Read,Grep,Glob,Edit,Write,Bash"
            } else if req.write {
                "Read,Grep,Glob,Edit,Write"
            } else if req.cwd.is_some() {
                "Read,Grep,Glob"
            } else {
                ""
            };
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
                "dontAsk",
                "--tools",
                tools,
            ]);
            if !tools.is_empty() {
                cmd.args(["--allowedTools", tools]);
            }
        }
    }
    if provider == Provider::Claude && !req.model.is_empty() {
        cmd.args(["--model", &req.model]);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let mut stdin = child.stdin.take().unwrap();
    let mut rpc = if provider == Provider::Codex {
        Some(stdin)
    } else {
        thread::spawn(move || stdin.write_all(input.as_bytes()));
        None
    };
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
        if let Some(stream) = rpc.as_mut() {
            writeln!(stream,"{}",json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"gitboard","version":env!("CARGO_PKG_VERSION")}}})).map_err(|_|FAILED)?;
        }
        let start = Instant::now();
        let mut last = start;
        let mut progress = Progress::default();
        progress.status("Denke nach");
        partial(progress.clone());
        let mut dirty = false;
        let mut phase = 1;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Stopped. Check the worktree for partial changes.");
            }
            if start.elapsed().as_secs() > 1200 || progress.text.len() > 1_000_000 {
                return Err("Time or output limit reached.");
            }
            if dirty && last.elapsed().as_millis() >= 32 {
                partial(progress.clone());
                dirty = false;
                last = Instant::now();
            }
            let line = match rx.recv_timeout(Duration::from_millis(32)) {
                Ok(line) => line,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(FAILED),
            };
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(stream) = rpc.as_mut() {
                if v.get("id").is_some() && v.get("method").is_some() {
                    writeln!(stream,"{}",json!({"id":v["id"],"error":{"code":-32601,"message":"Unsupported request"}})).map_err(|_|FAILED)?;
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
                    let thread = v["result"]["thread"]["id"].as_str().ok_or(FAILED)?;
                    writeln!(stream, "{}", codex_turn(thread, &req.input, &req.images))
                        .map_err(|_| FAILED)?;
                    phase = 3;
                } else if v["method"] == "turn/completed" {
                    if v["params"]["turn"]["status"] != "completed" {
                        return Err(FAILED);
                    }
                    return progress.finish();
                }
            } else if v["type"] == "result" {
                if v["is_error"] != false {
                    return Err(FAILED);
                }
                progress.update(&v);
                return progress.finish();
            }
            dirty |= progress.update(&v);
        }
    })();
    drop(rpc);
    let _ = child.kill();
    let _ = child.wait();
    result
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
