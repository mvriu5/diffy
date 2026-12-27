//! Optional provider-side history. Diffy's own transcript stays authoritative
//! across provider changes, failures, branches and permission changes.
use super::{Capabilities, Invocation};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, process::Command};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Scope {
    pub chat: u64,
    pub generation: u64,
    pub provider: String,
    pub model: String,
    pub mode: String,
    pub cwd: Option<PathBuf>,
    pub full: bool,
    pub git_tools: bool,
    pub capabilities: Capabilities,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    scope: Scope,
    id: String,
}

pub struct Request {
    scope: Scope,
    resume: Option<String>,
    // The provider already has previous messages and tool results on resume.
    // The full local prompt remains available for a rejected Codex resume.
    continuation: String,
}

// Both CLIs issue UUIDs. In particular, never let a stored value turn into
// a Claude option, a session name, a URL or a filesystem path.
fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

impl Scope {
    pub fn request(self, previous: Option<Session>, continuation: String) -> Request {
        let resume = previous
            .filter(|s| s.scope == self && valid_id(&s.id))
            .map(|s| s.id);
        Request {
            scope: self,
            resume,
            continuation,
        }
    }
}

impl Invocation {
    pub(super) fn prefix_prompt(&mut self, prefix: &str) {
        self.input.insert_str(0, prefix);
        if let Some(session) = self.session.as_mut() {
            session.continuation.insert_str(0, prefix);
        }
    }

    pub(super) fn resume_id(&self) -> Option<&str> {
        self.session.as_ref()?.resume.as_deref()
    }

    pub(super) fn session_input(&self) -> &str {
        self.session
            .as_ref()
            .filter(|s| s.resume.is_some())
            .map_or(&self.input, |s| &s.continuation)
    }

    pub(super) fn remember(&self, id: &str) -> Option<Session> {
        let session = self.session.as_ref()?;
        if !valid_id(id) || self.resume_id().is_some_and(|expected| id != expected) {
            return None;
        }
        Some(Session {
            scope: session.scope.clone(),
            id: id.into(),
        })
    }

    // A saved thread may also have been opened outside Diffy. Don't send
    // the continuation until the provider confirms the requested policy.
    pub(super) fn accepts_codex_resume(&self, reply: &serde_json::Value) -> bool {
        let Some(id) = self.resume_id() else {
            return true;
        };
        let sandbox = if self.full {
            "dangerFullAccess"
        } else if self.write {
            "workspaceWrite"
        } else {
            "readOnly"
        };
        let policy = self
            .capabilities
            .policy(self.write, self.full, self.grants.is_some());
        reply["thread"]["id"] == id
            && reply["sandbox"]["type"] == sandbox
            && reply["approvalPolicy"] == policy
    }

    pub(super) fn claude_session(&self, cmd: &mut Command) {
        if let Some(id) = self.resume_id() {
            cmd.args(["--resume", id]);
        } else if self.session.is_none() {
            cmd.arg("--no-session-persistence");
        }
    }

    // Called only when thread/resume itself failed, before turn/start. Never
    // replay a submitted turn, including a Claude invocation with piped input.
    pub(super) fn reject_resume(&mut self) -> bool {
        self.session
            .as_mut()
            .and_then(|s| s.resume.take())
            .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Provider, Verified, codex_start};
    use super::*;

    const ID: &str = "12345678-0000-4000-9000-000000000001";

    fn scope(provider: Provider) -> Scope {
        Scope {
            chat: 12,
            generation: 1,
            provider: format!("{provider:?}").to_lowercase(),
            model: "chat".into(),
            mode: "Ask".into(),
            cwd: None,
            full: false,
            git_tools: false,
            capabilities: Capabilities::default(),
        }
    }

    fn invocation(provider: Provider) -> Invocation {
        Invocation {
            verified: Verified(provider),
            model: "chat".into(),
            input: "history+ask".into(),
            images: vec![],
            cwd: None,
            write: false,
            full: false,
            session: None,
            capabilities: Default::default(),
            effort: String::new(),
            grants: None,
            git_tools: None,
            #[cfg(windows)]
            preview_job: None,
        }
    }

    #[test]
    fn codex_resumes_without_replaying_and_can_recover_before_first_turn() {
        let mut req = invocation(Provider::Codex);
        assert_eq!(codex_start(&req)["params"]["ephemeral"], true);
        assert!(req.remember(ID).is_none());
        let scope = scope(Provider::Codex);
        req.session = Some(scope.clone().request(None, "ask".into()));
        assert_eq!(codex_start(&req)["params"]["ephemeral"], false);
        assert_eq!(req.session_input(), "history+ask");
        let saved = serde_json::to_string(&req.remember(ID).unwrap()).unwrap();
        assert!(!saved.contains("history+ask"));
        req.session =
            Some(scope.request(Some(serde_json::from_str(&saved).unwrap()), "ask".into()));
        req.prefix_prompt("guide ");
        let rpc = codex_start(&req);
        assert_eq!(rpc["method"], "thread/resume");
        assert_eq!(rpc["params"]["threadId"], ID);
        assert_eq!(rpc["params"]["sandbox"], "read-only");
        assert_eq!(rpc["params"]["approvalPolicy"], "never");
        assert!(rpc["params"].get("ephemeral").is_none());
        assert_eq!(req.session_input(), "guide ask");
        let mut reply = serde_json::json!({
            "thread": {"id": ID}, "sandbox": {"type": "readOnly"}, "approvalPolicy": "never"
        });
        assert!(req.accepts_codex_resume(&reply));
        reply["sandbox"]["type"] = serde_json::json!("dangerFullAccess");
        assert!(!req.accepts_codex_resume(&reply));
        assert!(req.reject_resume());
        assert!(!req.reject_resume());
        assert_eq!(codex_start(&req)["method"], "thread/start");
        assert_eq!(req.session_input(), "guide history+ask");
    }

    #[test]
    fn claude_persistence_requires_consent_and_an_exact_session_id() {
        fn args(req: &Invocation) -> Vec<String> {
            let mut cmd = Command::new("claude");
            req.claude_session(&mut cmd);
            cmd.get_args()
                .map(|a| a.to_str().unwrap().to_string())
                .collect()
        }
        let mut req = invocation(Provider::Claude);
        let scope = scope(Provider::Claude);
        assert_eq!(args(&req), ["--no-session-persistence"]);
        req.session = Some(scope.clone().request(None, "ask".into()));
        assert!(args(&req).is_empty());
        assert!(req.remember("--settings").is_none());
        req.session = Some(scope.request(req.remember(ID), "ask".into()));
        assert_eq!(args(&req), ["--resume", ID]);
        assert!(
            req.remember("12345678-0000-4000-9000-000000000002")
                .is_none()
        );
    }

    #[test]
    fn resume_cannot_cross_chats_providers_or_authority_boundaries() {
        let current = scope(Provider::Codex);
        let saved = Session {
            id: ID.into(),
            scope: current.clone(),
        };
        let changes: &[fn(&mut Scope)] = &[
            |s| s.chat += 1,
            |s| s.generation += 1,
            |s| s.provider = "claude".into(),
            |s| s.model = "other".into(),
            |s| s.mode = "Agent".into(),
            |s| s.cwd = Some("elsewhere".into()),
            |s| s.full = true,
            |s| s.git_tools = true,
            |s| s.capabilities.web = true,
        ];
        for change in changes {
            let mut next = current.clone();
            change(&mut next);
            assert!(
                next.request(Some(saved.clone()), String::new())
                    .resume
                    .is_none()
            );
        }
        let invalid = Session {
            id: "../other-project".into(),
            ..saved
        };
        assert!(
            current
                .request(Some(invalid), String::new())
                .resume
                .is_none()
        );
    }
}
