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
    answer: std::sync::OnceLock<Decision>,
}

impl Prompt {
    pub fn answer(&self, decision: Decision) -> bool {
        self.answer.set(decision).is_ok()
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
        let Some(cwd) = cwd.filter(|_| {
            r["subtype"] == "can_use_tool"
                && r["tool_name"] == "Bash"
                && r["input"]["command"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
        }) else {
            return reply(out, id, denied());
        };
        if self.queue.iter().any(|p| p.id == id) {
            return Err(FAILED);
        }
        self.queue.push_back(Arc::new(Prompt {
            cwd: cwd.to_owned(),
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
            } else if self.full_access || grants.0.lock().unwrap().contains(&p.key()) {
                Decision::Once
            } else {
                break;
            };
            let response = match decision {
                Decision::Deny => denied(),
                Decision::Chat | Decision::Once | Decision::FullAccess => {
                    json!({"behavior":"allow","updatedInput":p.input})
                }
            };
            reply(out, &p.id, response)?;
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
