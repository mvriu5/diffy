use super::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Decision {
    Once,
    Chat,
    FullAccess,
    Deny,
}

// Shared only by invocations of this thread. Never persist or propagate to child chats.
#[derive(Clone, Default)]
pub struct Grants(Arc<Mutex<Vec<(PathBuf, Value)>>>);

pub struct Prompt {
    pub cwd: PathBuf,
    pub input: Value,
    pub id: String,
    wire: Wire,
    pub title: String,
    selected: Mutex<Vec<String>>,
    answer: std::sync::OnceLock<Decision>,
}

enum Wire {
    Bash,
    ClaudeTool,
    Questions(Option<Value>),
    CodexApproval(Value),
    CodexPermissions(Value),
    Mcp(Value),
}

pub struct Question {
    pub index: usize,
    pub text: String,
    pub options: Vec<(String, String)>,
}

impl Prompt {
    pub fn allow_label(&self) -> &'static str {
        match &self.wire {
            Wire::CodexPermissions(_) => "Allow for this turn",
            Wire::CodexApproval(_) if self.input["grantRoot"].is_string() => {
                "Allow for this session"
            }
            _ => "Allow once",
        }
    }

    pub fn answered(&self) -> bool {
        self.answer.get().is_some()
    }

    pub fn bash(&self) -> bool {
        matches!(self.wire, Wire::Bash)
    }

    pub fn question(&self) -> Option<Question> {
        if !matches!(self.wire, Wire::Questions(_)) {
            return None;
        }
        let index = self.selected.lock().unwrap().len();
        let list = self.input["questions"].as_array()?;
        let item = list.get(index)?;
        let options = item["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| {
                Some((
                    o["label"].as_str()?.to_owned(),
                    o["description"].as_str().unwrap_or_default().to_owned(),
                ))
            })
            .collect();
        Some(Question {
            index,
            text: format!(
                "{}/{}  {}",
                index + 1,
                list.len(),
                item["question"].as_str()?
            ),
            options,
        })
    }

    pub fn select(&self, index: usize, text: &str) -> bool {
        let mut answers = self.selected.lock().unwrap();
        if !matches!(self.wire, Wire::Questions(_))
            || answers.len() != index
            || self.answer.get().is_some()
            || text.trim().is_empty()
            || text.len() > 16_000
        {
            return false;
        }
        answers.push(text.trim().to_string());
        if answers.len() == self.input["questions"].as_array().unwrap().len() {
            return self.answer.set(Decision::Once).is_ok();
        }
        true
    }

    pub fn answer(&self, decision: Decision) -> bool {
        if (matches!(self.wire, Wire::Questions(_)) && decision != Decision::Deny)
            || (!self.bash() && matches!(decision, Decision::Chat | Decision::FullAccess))
        {
            return false;
        }
        self.answer.set(decision).is_ok()
    }

    fn send(&self, decision: Decision, out: &mut impl Write) -> Result<(), &'static str> {
        let allow = decision != Decision::Deny;
        let codex = |out: &mut dyn Write, id: &Value, result: Value| {
            writeln!(out, "{}", json!({"id":id, "result":result})).map_err(|_| FAILED)
        };
        let mut input = self.input.clone();
        match &self.wire {
            Wire::Questions(rpc) => {
                let mut answers = json!({});
                if allow {
                    let values = self.selected.lock().unwrap();
                    for (item, value) in input["questions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .zip(values.iter())
                    {
                        if rpc.is_some() {
                            answers[item["id"].as_str().unwrap()] = json!({"answers":[value]});
                        } else {
                            answers[item["question"].as_str().unwrap()] = json!(value);
                        }
                    }
                }
                if let Some(id) = rpc {
                    return codex(out, id, json!({"answers":answers}));
                }
                input["answers"] = answers;
            }
            Wire::CodexApproval(id) => {
                return codex(
                    out,
                    id,
                    json!({"decision":if allow {"accept"} else {"decline"}}),
                );
            }
            Wire::CodexPermissions(id) => {
                return codex(
                    out,
                    id,
                    json!({"scope":"turn","permissions": if allow {input["permissions"].clone()} else {json!({})}}),
                );
            }
            Wire::Mcp(id) => {
                return codex(
                    out,
                    id,
                    json!({"action":if allow {"accept"} else {"decline"}, "content":if allow {json!({})} else {Value::Null}}),
                );
            }
            Wire::Bash | Wire::ClaudeTool => {}
        }
        reply(
            out,
            &self.id,
            if allow {
                json!({"behavior":"allow","updatedInput":input})
            } else {
                denied()
            },
        )
    }

    fn key(&self) -> (PathBuf, Value) {
        let mut input = self.input.clone();
        // Claude may describe an identical command differently on a retry.
        input.as_object_mut().unwrap().remove("description");
        (self.cwd.clone(), input)
    }
}

#[derive(Default)]
pub(super) struct Requests {
    pub(super) caps: Capabilities,
    pub(super) writable: bool,
    // The current Claude process was started in manual mode.
    full_access: bool,
    queue: VecDeque<Arc<Prompt>>,
    waiting_since: Option<Instant>,
}

fn reply(out: &mut impl Write, id: &str, response: Value) -> Result<(), &'static str> {
    let v = json!({"type":"control_response","response":{
        "subtype":"success","request_id":id,"response":response
    }});
    writeln!(out, "{v}").map_err(|_| FAILED)
}

fn denied() -> Value {
    json!({"behavior":"deny","message":"Permission denied. Do not retry this operation. Continue with other permitted work."})
}

impl Requests {
    fn question_list(input: &Value, codex: bool) -> bool {
        input["questions"].as_array().is_some_and(|list| {
            !list.is_empty()
                && list.len() <= 12
                && list.iter().all(|q| {
                    q["isSecret"] != true
                        && q["question"].as_str().is_some_and(|s| !s.trim().is_empty())
                        && (!codex || q["id"].as_str().is_some_and(|s| !s.trim().is_empty()))
                })
        })
    }

    pub(super) fn codex(
        &mut self,
        v: &Value,
        cwd: Option<&std::path::Path>,
        out: &mut impl Write,
    ) -> Result<bool, &'static str> {
        let args = &v["params"];
        let id = v["id"].clone();
        let key = id.to_string();
        if self.queue.iter().any(|p| p.id == key) {
            return Err(FAILED);
        }
        let enabled = self.caps.approvals && self.writable;
        let (wire, title) = match v["method"].as_str() {
            Some("item/tool/requestUserInput")
                if self.caps.approvals && Self::question_list(args, true) =>
            {
                (Wire::Questions(Some(id)), "Codex needs your input")
            }
            Some("item/commandExecution/requestApproval")
                if enabled
                    && (args["command"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty())
                        || args["networkApprovalContext"].is_object()) =>
            {
                (
                    Wire::CodexApproval(id),
                    "Allow this Codex command or network request outside the sandbox?",
                )
            }
            Some("item/fileChange/requestApproval") if enabled && args["grantRoot"].is_string() => {
                (
                    Wire::CodexApproval(id),
                    "Allow Codex to write under this root for the session?",
                )
            }
            Some("item/permissions/requestApproval")
                if enabled && args["permissions"].is_object() =>
            {
                (
                    Wire::CodexPermissions(id),
                    "Grant these Codex permissions for this turn?",
                )
            }
            Some("mcpServer/elicitation/request")
                if self.caps.mcp
                    && args["mode"] == "form"
                    && args["requestedSchema"]["properties"]
                        .as_object()
                        .is_some_and(|o| o.is_empty()) =>
            {
                (Wire::Mcp(id), "Approve this MCP server request?")
            }
            Some(
                "item/commandExecution/requestApproval"
                | "item/fileChange/requestApproval"
                | "item/tool/requestUserInput"
                | "item/permissions/requestApproval"
                | "mcpServer/elicitation/request",
            ) => {
                let result = match v["method"].as_str() {
                    Some("item/tool/requestUserInput") => json!({"answers":{}}),
                    Some("item/permissions/requestApproval") => json!({"permissions":{}}),
                    Some("mcpServer/elicitation/request") => json!({"action":"decline"}),
                    _ => json!({"decision":"decline"}),
                };
                writeln!(out, "{}", json!({"id":id,"result":result})).map_err(|_| FAILED)?;
                return Ok(true);
            }
            _ => return Ok(false),
        };
        self.queue.push_back(Arc::new(Prompt {
            id: key,
            cwd: cwd.unwrap_or_else(|| std::path::Path::new("")).to_owned(),
            input: args.clone(),
            wire,
            title: title.to_owned(),
            selected: Default::default(),
            answer: Default::default(),
        }));
        Ok(true)
    }

    pub(super) fn resolve_codex(&mut self, id: &Value) {
        let key = id.to_string();
        self.queue.retain(|p| p.id != key);
    }

    pub(super) fn receive(
        &mut self,
        v: &Value,
        cwd: Option<&std::path::Path>,
        out: &mut impl Write,
    ) -> Result<(), &'static str> {
        let id = v["request_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(FAILED)?;
        if v["type"] == "control_cancel_request" {
            self.queue.retain(|p| p.id != id);
            return Ok(());
        }
        let r = &v["request"];
        if r["subtype"] != "can_use_tool" || !r["input"].is_object() {
            return reply(out, id, denied());
        }
        let (wire, title) = match r["tool_name"].as_str() {
            Some("Bash")
                if self.writable
                    && cwd.is_some()
                    && r["input"]["command"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty()) =>
            {
                (Wire::Bash, "Allow Claude to run this Bash command?".into())
            }
            Some("AskUserQuestion")
                if self.caps.approvals && Self::question_list(&r["input"], false) =>
            {
                (Wire::Questions(None), "Claude needs your input".into())
            }
            Some(name)
                if self.writable
                    && ((self.caps.approvals && matches!(name, "Write" | "Edit"))
                        || (self.caps.skills && name == "Skill")
                        || (self.caps.mcp && name.starts_with("mcp__"))) =>
            {
                (Wire::ClaudeTool, format!("Allow Claude to use {name}?"))
            }
            _ => return reply(out, id, denied()),
        };
        if self.queue.iter().any(|p| p.id == id) {
            return Err(FAILED);
        }
        self.queue.push_back(Arc::new(Prompt {
            cwd: cwd.unwrap_or_else(|| std::path::Path::new("")).to_owned(),
            wire,
            title,
            selected: Default::default(),
            id: id.into(),
            input: r["input"].clone(),
            answer: Default::default(),
        }));
        Ok(())
    }

    // Keep draining stdout while a prompt is visible. Claude can cancel requests
    // and send parallel tool calls before the user answers the first one.
    pub(super) fn poll(
        &mut self,
        grants: &Grants,
        out: &mut impl Write,
        progress: &mut Progress,
        start: &mut Instant,
    ) -> Result<bool, &'static str> {
        if let Some(current) = &progress.permission
            && self.queue.front().is_some_and(|p| Arc::ptr_eq(current, p))
            && current.answer.get().is_none()
        {
            return Ok(false);
        }
        let mut changed = progress.permission.is_some();
        while let Some(p) = self.queue.front() {
            let decision = if let Some(answer) = p.answer.get() {
                *answer
            } else if p.bash() && (self.full_access || grants.0.lock().unwrap().contains(&p.key()))
            {
                Decision::Once
            } else {
                break;
            };
            p.send(decision, out)?;
            if decision == Decision::FullAccess {
                self.full_access = true;
            } else if decision == Decision::Chat {
                grants.0.lock().unwrap().push(p.key());
            }
            self.queue.pop_front();
            changed = true;
        }
        let next = self.queue.front();
        progress.permission = next.cloned();
        if next.is_some() {
            changed = true;
            self.waiting_since.get_or_insert_with(Instant::now);
        } else if let Some(since) = self.waiting_since.take() {
            *start += since.elapsed();
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[derive(Default)]
    struct Run {
        pending: Requests,
        grants: Grants,
        progress: Progress,
        out: Vec<u8>,
    }
    impl Run {
        fn receive(&mut self, id: &str, cwd: &str, input: Value) {
            self.pending.writable = true;
            self.pending
                .receive(
                    &json!({"type":"control_request","request_id":id,
                "request":{"subtype":"can_use_tool","tool_name":"Bash","input":input}}),
                    Some(Path::new(cwd)),
                    &mut self.out,
                )
                .unwrap();
            self.poll();
        }
        fn poll(&mut self) {
            self.pending
                .poll(
                    &self.grants,
                    &mut self.out,
                    &mut self.progress,
                    &mut Instant::now(),
                )
                .unwrap();
        }
        fn choose(&mut self, d: Decision) {
            self.progress.permission.as_ref().unwrap().answer(d);
            self.poll();
        }
        fn response(&mut self) -> Value {
            let v: Value = serde_json::from_slice(&std::mem::take(&mut self.out)).unwrap();
            assert_eq!(v["type"], "control_response");
            assert_eq!(v["response"]["subtype"], "success");
            v["response"].clone()
        }
    }

    #[test]
    fn command_approval_preserves_rpc_id_and_never_expands_chat_grant() {
        let mut run = Run::default();
        let v = json!({"id":23,"method":"item/commandExecution/requestApproval","params":{
            "command":"cargo test","cwd":"repo","threadId":"abc"}});
        run.pending.caps.approvals = true;
        run.pending.codex(&v, None, &mut run.out).unwrap();
        let reply: Value = serde_json::from_slice(&std::mem::take(&mut run.out)).unwrap();
        assert_eq!(reply, json!({"id":23,"result":{"decision":"decline"}}));
        run.pending.writable = true;
        run.pending.codex(&v, None, &mut run.out).unwrap();
        run.poll();
        let prompt = run.progress.permission.as_ref().unwrap();
        assert!(!prompt.answer(Decision::Chat));
        assert!(!prompt.answer(Decision::FullAccess));
        run.choose(Decision::Once);
        let reply: Value = serde_json::from_slice(&run.out).unwrap();
        assert_eq!(reply, json!({"id":23,"result":{"decision":"accept"}}));
        assert!(run.grants.0.lock().unwrap().is_empty());
    }

    #[test]
    fn codex_multi_question_uses_ids_and_honors_cancellation() {
        let mut run = Run::default();
        let mut v = json!({"id":"q", "method":"item/tool/requestUserInput","params":{
            "questions":[{"id":"a","question":"One?","options":[{"label":"Yes","description":"Continue"}]},
                {"id":"b","question":"Two?"}]}});
        run.pending.caps.approvals = true;
        run.pending.codex(&v, None, &mut run.out).unwrap();
        run.poll();
        let prompt = run.progress.permission.as_ref().unwrap().clone();
        assert_eq!(prompt.question().unwrap().options[0].0, "Yes");
        assert!(!prompt.answer(Decision::Once));
        assert!(prompt.select(0, "Yes"));
        assert!(!prompt.select(0, "stale"));
        run.poll();
        assert!(run.out.is_empty());
        assert!(prompt.select(1, "Later"));
        run.poll();
        let reply: Value = serde_json::from_slice(&std::mem::take(&mut run.out)).unwrap();
        assert_eq!(
            reply,
            json!({"id":"q","result":{"answers":{"a":{"answers":["Yes"]},"b":{"answers":["Later"]}}}})
        );
        run.pending.codex(&v, None, &mut run.out).unwrap();
        run.poll();
        run.pending.resolve_codex(&v["id"]);
        run.poll();
        assert!(run.progress.permission.is_none() && run.out.is_empty());
        v["params"]["questions"][0]["isSecret"] = json!(true);
        run.pending.codex(&v, None, &mut run.out).unwrap();
        let reply: Value = serde_json::from_slice(&run.out).unwrap();
        assert_eq!(reply, json!({"id":"q","result":{"answers":{}}}));
    }

    #[test]
    fn claude_questions_do_not_inherit_full_access() {
        let mut run = Run::default();
        run.pending.caps.approvals = true;
        run.pending.full_access = true;
        let request = json!({"type":"control_request","request_id":"form","request":{
            "subtype":"can_use_tool","tool_name":"AskUserQuestion",
            "input":{"questions":[{"question":"Which?"}]}}});
        run.pending.receive(&request, None, &mut run.out).unwrap();
        run.poll();
        assert!(run.progress.permission.as_ref().unwrap().select(0, "First"));
        run.poll();
        assert_eq!(
            run.response()["response"]["updatedInput"]["answers"]["Which?"],
            "First"
        );
    }

    #[test]
    fn once_and_deny_reply_to_the_correct_live_request() {
        let mut run = Run::default();
        let input = json!({"command":"pnpm test -- parser","timeout":12000});
        run.receive("a", "repo", input.clone());
        run.receive("b", "repo", input.clone());
        assert!(run.out.is_empty());
        let first = run.progress.permission.clone().unwrap();
        run.choose(Decision::Once);
        assert_eq!(
            run.response(),
            json!({"subtype":"success","request_id":"a","response":{"behavior":"allow","updatedInput":input}})
        );
        first.answer(Decision::Chat);
        run.poll();
        assert!(run.out.is_empty());
        run.choose(Decision::Deny);
        let v = run.response();
        assert_eq!(v["request_id"], "b");
        assert_eq!(v["response"]["behavior"], "deny");
        assert!(run.progress.permission.is_none());
        assert!(run.grants.0.lock().unwrap().is_empty());
    }

    #[test]
    fn full_access_allows_queued_and_future_commands_only_for_this_process() {
        let mut run = Run::default();
        run.receive("a", "repo", json!({"command":"npm test"}));
        run.receive("b", "repo", json!({"command":"npm run lint"}));
        run.choose(Decision::FullAccess);
        assert!(run.progress.permission.is_none());
        let replies: Vec<_> = serde_json::Deserializer::from_slice(&run.out)
            .into_iter::<Value>()
            .map(|v| v.unwrap()["response"].clone())
            .collect();
        assert_eq!(replies.len(), 2);
        for (reply, id) in replies.iter().zip(["a", "b"]) {
            assert_eq!(reply["request_id"], id);
            assert_eq!(reply["response"]["behavior"], "allow");
        }
        run.out.clear();
        run.receive("c", "repo", json!({"command":"npm run build"}));
        assert_eq!(run.response()["response"]["behavior"], "allow");
        // After revocation a new manual process reuses only exact grants.
        run.pending = Requests::default();
        run.receive("d", "repo", json!({"command":"npm test"}));
        assert!(run.progress.permission.is_some());
    }

    #[test]
    fn chat_grant_matches_only_the_same_execution_in_this_chat() {
        let mut run = Run::default();
        let input = json!({"command":"pnpm exec vitest run a"});
        run.receive("a", "repo", input.clone());
        run.choose(Decision::Chat);
        assert_eq!(run.response()["response"]["behavior"], "allow");
        let mut next = Run {
            grants: run.grants.clone(),
            ..Default::default()
        };
        next.receive(
            "b",
            "repo",
            json!({"command":"pnpm exec vitest run a","description":"Run again"}),
        );
        assert_eq!(next.response()["request_id"], "b");
        assert!(next.progress.permission.is_none());
        for (dir, other) in [
            ("repo2", input.clone()),
            ("repo", json!({"command":"pnpm exec vitest run b"})),
            (
                "repo",
                json!({"command":"pnpm exec vitest run a","run_in_background":true}),
            ),
        ] {
            next.receive("c", dir, other);
            assert!(next.out.is_empty());
            next.choose(Decision::Deny);
            next.response();
        }
        let mut unrelated = Run::default();
        unrelated.receive("other", "repo", input);
        assert!(unrelated.progress.permission.is_some());
    }

    #[test]
    fn cancellation_and_non_bash_requests_never_get_grants() {
        let mut run = Run::default();
        run.receive("a", "repo", json!({"command":"node -p 12345"}));
        let stale = run.progress.permission.clone().unwrap();
        run.pending
            .receive(
                &json!({"type":"control_cancel_request","request_id":"a"}),
                None,
                &mut run.out,
            )
            .unwrap();
        stale.answer(Decision::Chat);
        run.poll();
        assert!(run.progress.permission.is_none() && run.out.is_empty());
        assert!(run.grants.0.lock().unwrap().is_empty());
        run.pending
            .receive(
                &json!({"type":"control_request","request_id":"b","request":{
            "subtype":"can_use_tool","tool_name":"Write","input":{"command":"node -p 12345"}}}),
                Some(Path::new("repo")),
                &mut run.out,
            )
            .unwrap();
        assert_eq!(run.response()["response"]["behavior"], "deny");
    }
}
