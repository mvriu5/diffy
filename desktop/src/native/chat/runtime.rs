use std::io::Read;
use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, sync_channel};

// Errors can echo arguments, source files or credentials. Only fixed text
// crosses into the conversation, even for malformed protocol responses.
pub(super) fn diagnostic(raw: &str) -> Option<&'static str> {
    let message = raw[..raw.floor_char_boundary(8192.min(raw.len()))].to_ascii_lowercase();
    if let Some(hint) = super::codex_config_issue(&message) {
        return Some(hint);
    }
    let has = |patterns: &[&str]| patterns.iter().any(|s| message.contains(s));
    Some(
        if has(&[
            "no conversation found",
            "session not found",
            "no session found",
            "failed to resume session",
        ]) {
            "The saved CLI session could not be opened. Retry to continue from local chat history."
        } else if has(&[
            "context_length",
            "contextwindow",
            "context window",
            "prompt is too long",
            "too many input tokens",
        ]) {
            "The model's context is full. Reduce the attached material or start a new chat."
        } else if has(&[
            "rate limit",
            "rate_limit",
            "ratelimit",
            "quota",
            "usage limit",
            "usagelimit",
            "status 429",
            "http 429",
            "\"status\":429",
        ]) {
            "The provider's usage or rate limit was reached. Check usage and retry later or choose another model."
        } else if has(&[
            "unauthorized",
            "authentication",
            "not logged in",
            "invalid api key",
            "token expired",
            "status 401",
            "http 401",
            "\"status\":401",
        ]) {
            "The provider rejected the sign-in. Reconnect it in Settings → AI and retry."
        } else if has(&[
            "model_not_found",
            "unknown model",
            "unsupported model",
            "model is not",
            "model does not exist",
        ]) {
            "The selected model is unavailable. Refresh the model list or choose another model."
        } else if has(&[
            "unknown option",
            "unrecognized option",
            "unexpected argument",
            "method not found",
            "invalid params",
            "invalid value for",
        ]) {
            "The CLI rejected a required option or protocol request. Update the provider CLI and check its configuration."
        } else if has(&["sandbox", "permission denied", "access denied", "eacces"]) {
            "The agent was denied access. Check the workspace path and the permissions for this chat."
        } else if has(&[
            "overloaded",
            "service unavailable",
            "server error",
            "502 bad gateway",
            "503 service",
        ]) {
            "The provider is temporarily unavailable. Retry later or switch providers."
        } else if has(&[
            "timed out",
            "timeout",
            "network error",
            "disconnected",
            "connection refused",
            "econnreset",
            "enotfound",
        ]) {
            "The provider connection was interrupted. Check network and proxy settings before retrying."
        } else {
            return None;
        },
    )
}

pub(super) fn diagnostics(mut pipe: impl Read + Send + 'static) -> Receiver<&'static str> {
    let (tx, rx) = sync_channel(1);
    std::thread::spawn(move || {
        // Drain stderr even if a tool writes a huge line or keeps its pipe open.
        let mut bytes = [0; 4096];
        let mut carry = 0;
        while let Ok(n) = pipe.read(&mut bytes[carry..]) {
            if n == 0 {
                break;
            }
            let end = carry + n;
            if let Some(message) = diagnostic(&String::from_utf8_lossy(&bytes[..end])) {
                let _ = tx.send(message);
                drop(tx);
                let _ = std::io::copy(&mut pipe, &mut std::io::sink());
                break;
            }
            carry = end.min(96);
            bytes.copy_within(end - carry..end, 0);
        }
    });
    rx
}

#[cfg(windows)]
pub(super) fn stop_tree(child: &mut Child, job: Option<&super::ProcessJob>) {
    use std::os::windows::{io::AsRawHandle, process::CommandExt};
    use windows_sys::Win32::System::JobObjects::TerminateJobObject;
    if let Some(handle) = job.and_then(|j| j.0.get()) {
        // SAFETY: the dedicated job is owned for the duration of this call.
        if unsafe { TerminateJobObject(handle.as_raw_handle(), 1) } != 0 {
            return;
        }
    }
    // Some hosts prohibit nested jobs. Only target the still-running child,
    // never a process name or a shared preview job.
    if matches!(child.try_wait(), Ok(None))
        && let Some(root) = std::env::var_os("SystemRoot")
    {
        let _ = Command::new(std::path::PathBuf::from(root).join("System32/taskkill.exe"))
            .creation_flags(0x08000000)
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .output();
    }
}

#[cfg(unix)]
pub(super) fn stop_tree(child: &mut Child) {
    // The CLI was started in its own process group. Signal it before wait(),
    // while the group leader's PID still belongs to us.
    let _ = Command::new("/bin/kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .output();
}

#[test]
fn diagnostics_expose_categories_only() {
    let incompatible = diagnostic("Error loading configuration: private/config.toml: invalid type: expected struct AgentRoleToml").unwrap();
    assert!(incompatible.contains("Update Codex"));
    assert!(!incompatible.contains("private"));
    assert!(
        diagnostic("TOML parse error: config.toml")
            .unwrap()
            .contains("features list")
    );
    let problem = diagnostics(std::io::Cursor::new(
        b"authorization: private-value\nrate limit reached",
    ));
    let hint = problem.recv().unwrap();
    assert!(hint.contains("usage"));
    assert!(!hint.contains("private-value"));
    assert!(diagnostic("private-value").is_none());
    assert!(
        diagnostic("unknown option --unsafe")
            .unwrap()
            .contains("Update")
    );
    assert!(
        diagnostic("context_length_exceeded")
            .unwrap()
            .contains("context")
    );
}

#[test]
fn stopping_a_run_closes_the_nested_shells_stdout() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    use std::time::Duration;
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/q", "/d"]).creation_flags(0x08000000);
        cmd
    };
    #[cfg(unix)]
    let mut command = {
        use std::os::unix::process::CommandExt;
        let mut cmd = Command::new("/bin/sh");
        cmd.process_group(0);
        cmd
    };
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    #[cfg(windows)]
    let job = super::ProcessJob::default();
    #[cfg(windows)]
    job.attach(&child).unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = sync_channel(1);
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            if String::from_utf8_lossy(&line)
                .trim()
                .ends_with("nested-ready")
            {
                let _ = tx.send("started");
            }
        }
        let _ = tx.send("closed");
    });
    #[cfg(windows)]
    writeln!(
        stdin,
        "cmd.exe /q /d /c \"echo nested-ready & set /p value=\"\r"
    )
    .unwrap();
    #[cfg(unix)]
    writeln!(stdin, "/bin/sh -c 'echo nested-ready; read value'").unwrap();
    let started = rx.recv_timeout(Duration::from_secs(5));
    #[cfg(windows)]
    stop_tree(&mut child, Some(&job));
    #[cfg(unix)]
    stop_tree(&mut child);
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(started.unwrap(), "started");
    // Keep stdin open. Only termination of both processes can release stdout.
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "closed");
}
