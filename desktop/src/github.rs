use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

type Result<T> = std::result::Result<T, &'static str>;

fn cli() -> Command {
    #[cfg(windows)]
    let mut gh = {
        let bundled = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("tools/gh.exe")));
        match bundled {
            Some(path) if path.is_file() => Command::new(path),
            _ => Command::new("gh"),
        }
    };
    #[cfg(not(windows))]
    let mut gh = Command::new("gh");
    #[cfg(target_os = "macos")]
    gh.env(
        "PATH",
        format!(
            "/opt/homebrew/bin:/usr/local/bin:{}",
            std::env::var("PATH").unwrap_or_default()
        ),
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        gh.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    gh.env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1");
    gh
}

// gh writes instructions and diagnostics to stderr. Only surface the device code.
fn device_code(line: &str) -> Option<&str> {
    let (_, code) = line.split_once("First copy your one-time code: ")?;
    let code = code.trim();
    let valid = code.len() == 9
        && code.bytes().enumerate().all(|(i, b)| {
            if i == 4 {
                b == b'-'
            } else {
                b.is_ascii_uppercase() || b.is_ascii_digit()
            }
        });
    valid.then_some(code)
}

// A Diffy logout must not revoke the shared gh login used by other tools.
fn session_path() -> Result<std::path::PathBuf> {
    Ok(crate::config_root()
        .ok_or("Configuration folder is missing.")?
        .join("session"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Connected,
    Disconnected,
    Local,
}

impl Session {
    pub fn load() -> Self {
        session_path().map_or(Self::Disconnected, |path| Self::read(&path))
    }

    fn read(path: &std::path::Path) -> Self {
        match std::fs::read(path) {
            Ok(value) if value == b"local" => Self::Local,
            Ok(value) if value == b"connected" => Self::Connected,
            // Existing installations without an explicit choice use the system gh login.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::Connected,
            _ => Self::Disconnected,
        }
    }

    pub fn save(self) -> Result<()> {
        let path = session_path()?;
        let value = match self {
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::Local => "local",
        };
        std::fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| std::fs::write(path, value))
            .map_err(|_| "Could not save the sign-in state.")
    }
}

// Projects need their own permission. The other scopes are gh's defaults.
const LOGIN: [&str; 8] = [
    "auth",
    "login",
    "--hostname",
    "github.com",
    "--web",
    "--clipboard=false",
    "--scopes",
    "project",
];
// Keeps the scopes of the current token. Without a terminal gh prints the code and waits.
const ADD_PROJECTS: [&str; 7] = [
    "auth",
    "refresh",
    "--hostname",
    "github.com",
    "--clipboard=false",
    "--scopes",
    "project",
];

pub fn login(codes: async_channel::Sender<String>) -> Result<()> {
    authorize(
        &LOGIN,
        codes,
        "Sign-in failed or the code expired. Please try again.",
    )
}

/// Adds the project permission to the account that is already signed in.
pub fn add_projects(codes: async_channel::Sender<String>) -> Result<()> {
    authorize(
        &ADD_PROJECTS,
        codes,
        "Project access was not granted or the code expired. Please try again.",
    )
}

fn authorize(
    args: &[&str],
    codes: async_channel::Sender<String>,
    failed: &'static str,
) -> Result<()> {
    // gh refuses to replace a token that comes from the environment.
    if ["GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
    {
        return Err(
            "Your token comes from GH_TOKEN or GITHUB_TOKEN. Change it there and restart Diffy.",
        );
    }
    let mut child = cli()
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Could not start the GitHub CLI.")?;
    let stderr = child.stderr.take().expect("piped stderr");
    for line in BufReader::new(stderr)
        .lines()
        .map_while(std::result::Result::ok)
    {
        if let Some(code) = device_code(&line) {
            let _ = codes.try_send(code.to_owned());
        }
    }
    if child.wait().is_ok_and(|status| status.success()) {
        Ok(())
    } else {
        Err(failed)
    }
}

fn dismissal(root: &std::path::Path, login: &str) -> Option<std::path::PathBuf> {
    let valid = !login.is_empty()
        && login
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'));
    valid.then(|| root.join(format!("project-notice-{}", login.to_ascii_lowercase())))
}

/// Whether this account chose to work without project access.
pub fn projects_declined(login: &str) -> bool {
    crate::config_root()
        .and_then(|root| dismissal(&root, login))
        .is_some_and(|path| path.exists())
}

pub fn decline_projects(login: &str) -> Result<()> {
    let failed = "Could not save this choice.";
    let path = crate::config_root()
        .and_then(|root| dismissal(&root, login))
        .ok_or(failed)?;
    std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| std::fs::write(path, "dismissed"))
        .map_err(|_| failed)
}

type Lookup = std::thread::JoinHandle<Result<Option<String>>>;
static EARLY: std::sync::Mutex<Option<Lookup>> = std::sync::Mutex::new(None);

/// Asks gh for the token while the window opens. The first `token` call takes the answer.
pub fn prepare() {
    if Session::load() == Session::Connected {
        *EARLY.lock().unwrap() = Some(std::thread::spawn(read_token));
    }
}

pub fn token() -> Result<Option<String>> {
    let early = EARLY.lock().unwrap().take();
    match early.map(Lookup::join) {
        Some(Ok(answer)) => answer,
        _ => read_token(),
    }
}

fn read_token() -> Result<Option<String>> {
    let output = cli()
        .args(["auth", "token", "--hostname", "github.com"])
        .output()
        .map_err(|_| "GitHub CLI is missing. Please install gh.")?;
    if !output.status.success() {
        return Ok(None);
    }
    let token = String::from_utf8(output.stdout).map_err(|_| "Invalid GitHub sign-in.")?;
    Ok(Some(token.trim().to_owned()))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_and_signed_out_sessions_skip_github_on_restart() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("session");
        assert_eq!(Session::read(&file), Session::Connected);
        for (marker, expected) in [
            ("local", Session::Local),
            ("disconnected", Session::Disconnected),
            ("connected", Session::Connected),
            ("partial", Session::Disconnected),
        ] {
            std::fs::write(&file, marker).unwrap();
            assert_eq!(Session::read(&file), expected);
        }
    }

    #[test]
    fn project_choices_belong_to_one_account() {
        let root = std::path::Path::new("root");
        assert_eq!(
            dismissal(root, "Some-One"),
            Some(root.join("project-notice-some-one"))
        );
        assert!(dismissal(root, "").is_none());
        assert!(dismissal(root, "../other").is_none());
    }

    #[test]
    fn only_displays_device_codes() {
        assert_eq!(
            device_code("! First copy your one-time code: AB12-CD34"),
            Some("AB12-CD34")
        );
        assert_eq!(device_code("diagnostic: AB12-CD34"), None);
        assert_eq!(
            device_code("! First copy your one-time code: invalid"),
            None
        );
    }
}
