use super::*;

pub(super) fn installed_path() -> Option<PathBuf> {
    Some(
        dirs::data_local_dir()?
            .join("Diffy/grok/node_modules/@xai-official/grok/bin")
            .join(format!("grok-native{}", env::consts::EXE_SUFFIX)),
    )
}

pub(crate) fn install() -> Result<(), &'static str> {
    if Provider::Grok.executable().is_ok() {
        return Ok(());
    }
    let dir = dirs::data_local_dir().ok_or(STORAGE)?.join("Diffy/grok");
    fs::create_dir_all(&dir).map_err(|_| "Could not create the Grok Build installation folder.")?;
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let mut paths: Vec<_> = env::var_os("PATH")
        .map(|p| env::split_paths(&p).filter(|p| p.is_absolute()).collect())
        .unwrap_or_default();
    #[cfg(windows)]
    if let Some(base) = env::var_os("ProgramFiles") {
        paths.push(PathBuf::from(base).join("nodejs"));
    }
    #[cfg(not(windows))]
    paths.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    let executable = paths
        .iter()
        .map(|p| p.join(npm))
        .find(|p| p.is_file())
        .ok_or("Install Node.js with npm, then try again or follow the Grok installation guide.")?;
    let mut cmd = Command::new(executable);
    if let Ok(path) = env::join_paths(paths) {
        cmd.env("PATH", path);
    }
    // Keep the tested CLI local to Diffy, without altering global npm packages.
    cmd.current_dir(&dir).args([
        "install",
        "--prefix",
        ".",
        "--no-audit",
        "--no-fund",
        "--no-save",
        "@xai-official/grok@1.0.122",
    ]);
    run(
        cmd,
        None,
        300,
        "npm could not install Grok Build. Check your connection or follow the installation guide.",
    )?;
    Provider::Grok.executable().map(|_| ()).map_err(|_| "npm did not install the Grok Build executable. Check npm script permissions or follow the installation guide.")
}

pub(super) fn signed_in(out: &str) -> bool {
    out.lines()
        .any(|line| line.starts_with("You are logged in with "))
}

pub(super) fn catalog(out: &str) -> Vec<Model> {
    out.lines()
        .filter_map(|line| {
            let line = line.trim();
            let is_default = line.starts_with("* ");
            let id = line
                .strip_prefix("* ")
                .or_else(|| line.strip_prefix("- "))?
                .split_whitespace()
                .next()?;
            if !id.starts_with("grok-")
                || !id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
            {
                return None;
            }
            Some(Model {
                id: id.into(),
                label: id.into(),
                alias: None,
                is_default,
                efforts: ["low", "medium", "high", "xhigh", "max"]
                    .map(String::from)
                    .into(),
            })
        })
        .collect()
}

static MODELS: std::sync::Mutex<Option<(Instant, Vec<Model>)>> = std::sync::Mutex::new(None);

pub(super) fn options() -> Vec<Model> {
    if let Ok(cache) = MODELS.lock()
        && let Some((at, models)) = cache.as_ref()
        && at.elapsed() < Duration::from_secs(300)
    {
        return models.clone();
    }
    models().unwrap_or_default()
}

pub(super) fn models() -> Result<Vec<Model>, &'static str> {
    let mut cmd = Provider::Grok.command()?;
    cmd.arg("models");
    let (out, _) = run(cmd, None, 25, LOGIN)?;
    if !signed_in(&out) {
        return Err(LOGIN);
    }
    let list = catalog(&out);
    if let Ok(mut cache) = MODELS.lock() {
        *cache = Some((Instant::now(), list.clone()));
    }
    Ok(list)
}

// Grok Build reads headless input from a file, not stdin. Keep it off argv
// and outside the project, and unlink it when the invocation ends.
pub(super) fn prepare(
    cmd: &mut Command,
    input: &str,
    images: &[Vec<u8>],
    model: &str,
    project: bool,
    write: bool,
    full: bool,
) -> Result<tempfile::NamedTempFile, &'static str> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut prompt = tempfile::Builder::new()
        .suffix(".json")
        .tempfile()
        .map_err(|_| STORAGE)?;
    let mut blocks: Vec<_> = images
        .iter()
        .map(|bytes| json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(bytes)}))
        .collect();
    blocks.push(json!({"type":"text","text":input}));
    serde_json::to_writer(&mut prompt, &blocks).map_err(|_| STORAGE)?;
    cmd.arg("--prompt-file")
        .arg(prompt.path())
        .arg("--no-memory");
    if !model.is_empty() {
        cmd.args(["--model", model]);
    }
    if full {
        cmd.arg("--always-approve");
    } else {
        cmd.args([
            "--no-subagents",
            "--disable-web-search",
            "--deny",
            "MCPTool",
            "--permission-mode",
            if write { "acceptEdits" } else { "dontAsk" },
            "--tools",
            if write {
                "read_file,grep,list_dir,search_replace,write_file"
            } else if project {
                "read_file,grep,list_dir"
            } else {
                "none"
            },
        ]);
        if project {
            cmd.args(["--sandbox", if write { "workspace" } else { "read-only" }]);
        } else {
            cmd.args([
                "--deny", "Read", "--deny", "Bash", "--deny", "Edit", "--deny", "Write",
            ]);
        }
    }
    Ok(prompt)
}

pub(super) fn generate(mut cmd: Command, input: &str, model: &str) -> Result<String, &'static str> {
    let _prompt = prepare(&mut cmd, input, &[], model, false, false, false)?;
    cmd.args(["--output-format", "json"]);
    let (out, _) = run(cmd, None, 90, FAILED)?;
    let v: Value = serde_json::from_str(&out).map_err(|_| FAILED)?;
    if v["stopReason"].as_str().is_some_and(|r| r != "end_turn") {
        return Err(FAILED);
    }
    v["text"].as_str().map(str::to_owned).ok_or(FAILED)
}

#[test]
fn grok_subscription_and_catalog() {
    assert!(!signed_in("You are not authenticated."));
    assert!(!signed_in("You are using XAI_API_KEY."));
    let out = "You are logged in with auth.x.ai.\nAvailable models:\n  * grok-build-latest (default)\n  - grok-4.3\n  - --unsafe";
    assert!(signed_in(out));
    let choices = catalog(out);
    assert_eq!(choices.len(), 2);
    assert!(choices[0].is_default);
    assert_eq!(choices[1].id, "grok-4.3");
}
#[test]
fn grok_prompt_is_scoped_and_removed() {
    let mut cmd = Command::new("grok");
    let prompt = prepare(
        &mut cmd,
        "draft",
        &[vec![1, 2, 3]],
        "grok-build-latest",
        true,
        false,
        false,
    )
    .unwrap();
    let path = prompt.path().to_owned();
    let blocks: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(blocks[0]["data"], "AQID");
    assert_eq!(blocks[1]["text"], "draft");
    assert!(cmd.get_args().any(|a| a == "read-only"));
    assert!(
        !cmd.get_args()
            .any(|a| a == "draft" || a == "--always-approve")
    );
    drop(prompt);
    assert!(!path.exists());
}
