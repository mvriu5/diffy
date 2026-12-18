use super::*;
fn revision(t: &Thread) -> Option<String> {
    use sha2::{Digest, Sha256};
    let tree = t.tree.as_ref()?;
    if t.busy
        || tree.direct()
        || tree.merging()
        || t.diff.is_empty()
        || t.diff.len() > 24000
        || t.live.head.is_empty()
        || !t.target_pr.is_empty()
        || !t.pr.is_empty()
    {
        return None;
    }
    Some(format!(
        "{:x}",
        Sha256::digest(format!("{}:{}:{}", tree.branch, t.live.head, t.diff))
    ))
}
impl Board {
    pub(crate) fn mobile_chats(&self) -> Vec<V> {
        self.chat
            .store
            .threads
            .iter()
            .map(|t| json!({"id":t.id.to_string(),"title":t.title,"model":t.model,"busy":t.busy}))
            .collect()
    }
    pub(crate) fn mobile_build(&mut self, item: &V, cx: &mut Context<Self>) -> Result<V> {
        let mut t = self
            .chat
            .issue_thread(text(item, "url"), text(item, "title"))
            .ok_or("Invalid issue.")?;
        let prompt = std::mem::take(&mut t.prompt);
        self.validate_run(&t, self.chat_model(&t).0)?;
        t.id = self.chat.next_id();
        let id = t.id;
        self.chat.store.threads.insert(0, t);
        self.mobile_run(id, prompt, cx)?;
        Ok(json!({"started":id.to_string()}))
    }
    fn mobile_run(&mut self, id: u64, prompt: String, cx: &mut Context<Self>) -> Result<()> {
        let t = self.chat.get(id).ok_or("Chat not found.")?;
        if t.busy || !t.files.is_empty() || t.pending_files > 0 || !t.prompt.is_empty() {
            return Err("Finish the current run or draft on desktop first.");
        }
        if prompt.is_empty() || prompt.chars().count() > 16000 {
            return Err("Use 1–16,000 characters.");
        }
        let (provider, model) = self.chat_model(t);
        self.validate_run(t, provider)?;
        let request = QueuedPrompt {
            prompt,
            effort: self.chat_effort(provider, model).to_owned(),
            provider: provider.into(),
            model: model.into(),
        };
        let t = self.chat.get_mut(id).unwrap();
        t.provider = request.provider.clone();
        t.model = request.model.clone();
        self.start_run(id, self.api.clone().ok_or("Sign in first.")?, request, cx);
        cx.notify();
        Ok(())
    }
    pub(crate) fn mobile_chat(&mut self, body: &V, cx: &mut Context<Self>) -> Result<V> {
        let id = text(body, "thread").parse().map_err(|_| "Invalid chat.")?;
        if body["cmd"] == "send" {
            self.mobile_run(id, text(body, "message").trim().into(), cx)?;
        }
        let t = self.chat.get(id).ok_or("Chat not found.")?;
        let rev = revision(t);
        if body["cmd"] == "commit" {
            let message = text(body, "message").trim();
            if message.is_empty()
                || message.len() > 2048
                || rev.as_deref() != Some(text(body, "revision"))
            {
                return Err("Review the current changes and enter a commit message.");
            }
            self.chat.get_mut(id).unwrap().commit_message = message.into();
            self.git_action_for(id, Action::CommitPush, cx);
            return Ok(json!({"ok":true}));
        }
        let turns = t
            .turns
            .iter()
            .skip(t.turns.len().saturating_sub(100))
            .map(|turn| json!({"user":turn.user,"text":turn.text}))
            .collect::<Vec<_>>();
        Ok(
            json!({"revision":rev,"branch":t.tree.as_ref().map(|tree|&tree.branch),"thread":id.to_string(),"title":t.title,"turns":turns,"busy":t.busy,"partial":t.partial.text,"notice":t.notice,"diff":t.diff,"model":t.model}),
        )
    }
}
