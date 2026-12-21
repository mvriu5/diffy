use super::{ai::Provider, preferences::Preferences};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const NAME: &str = "diffy-settings.json";
static LOCATION: OnceLock<Option<PathBuf>> = OnceLock::new();
static WRITER: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Choices {
    pub active: Option<Provider>,
    pub models: BTreeMap<Provider, String>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct File {
    pub preferences: Preferences,
    pub accent: String,
    pub ai: Option<Choices>,
    #[serde(default)]
    pub editor: String,
}
impl Default for File {
    fn default() -> Self {
        Self {
            preferences: Preferences::default(),
            accent: "Green".into(),
            ai: None,
            editor: String::new(),
        }
    }
}
impl File {
    pub fn read(path: &Path) -> io::Result<Self> {
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
}
fn install_dir(exe: &Path) -> Option<&Path> {
    let dir = exe.parent()?;
    // Keep signed application bundles intact.
    if dir.ends_with("Contents/MacOS") && dir.parent()?.parent()?.extension()? == "app" {
        return dir.ancestors().nth(3);
    }
    Some(dir)
}
fn select(install: Option<&Path>, local: Option<&Path>) -> Option<PathBuf> {
    let settings = |dir: &Path| {
        let current = dir.join(NAME);
        let legacy = dir.join("gitboard-settings.json");
        if !current.exists() && legacy.is_file() {
            legacy
        } else {
            current
        }
    };
    let portable = install.map(settings);
    let fallback = local.map(settings);
    for path in [&portable, &fallback].into_iter().flatten() {
        if path
            .try_exists()
            .unwrap_or_else(|e| e.kind() != io::ErrorKind::NotADirectory)
        {
            return Some(path.clone());
        }
    }
    let mut file = File::default();
    if let Some(dir) = local {
        if let Ok(bytes) = fs::read(dir.join("preferences.json")) {
            file.preferences = serde_json::from_slice(&bytes).unwrap_or_default();
        }
        if let Ok(color) = fs::read_to_string(dir.join("primary-color")) {
            file.accent = color.trim().into();
        }
    }
    [portable, fallback]
        .into_iter()
        .flatten()
        .find(|p| file.write(p).is_ok())
}
pub(super) fn path() -> Option<&'static Path> {
    LOCATION
        .get_or_init(|| {
            let exe = std::env::current_exe().ok();
            let local = crate::config_root();
            select(exe.as_deref().and_then(install_dir), local.as_deref())
        })
        .as_deref()
}
pub(super) fn location() -> String {
    static LABEL: OnceLock<String> = OnceLock::new();
    LABEL
        .get_or_init(|| match path() {
            Some(p) if File::read(p).is_ok() => p.display().to_string(),
            Some(p) => format!(
                "Cannot read {}. Repair the file or move it and restart.",
                p.display()
            ),
            None => "Unable to create the settings file.".into(),
        })
        .clone()
}
pub(super) fn load() -> File {
    path().and_then(|p| File::read(p).ok()).unwrap_or_default()
}
pub(super) fn update(change: impl FnOnce(&mut File)) -> io::Result<()> {
    let _guard = WRITER.lock().map_err(|_| io::ErrorKind::Other)?;
    let path = path().ok_or(io::ErrorKind::NotFound)?;
    let mut file = File::read(path)?;
    change(&mut file);
    file.write(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_then_copy_to_another_install() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        fs::write(home.join("primary-color"), "Pink").unwrap();
        fs::write(home.join("preferences.json"), r#"{"chat_sound":false}"#).unwrap();
        let src = select(Some(&home.join("one")), Some(home)).unwrap();
        let mut original = File::read(&src).unwrap();
        original.editor = "Example editor".into();
        original.ai = Some(Choices {
            active: Some(Provider::Codex),
            models: BTreeMap::from([(Provider::Codex, "example".into())]),
        });
        original.write(&src).unwrap();
        let dest = home.join("two");
        fs::create_dir(&dest).unwrap();
        fs::copy(src, dest.join(NAME)).unwrap();
        let file = File::read(&select(Some(&dest), None).unwrap()).unwrap();
        assert_eq!(file.accent, "Pink");
        assert_eq!(file.editor, "Example editor");
        assert_eq!(file.ai.unwrap().models[&Provider::Codex], "example");
        assert!(!file.preferences.chat_sound);
        assert_eq!(
            install_dir(Path::new("Apps/Diffy.app/Contents/MacOS/diffy")),
            Some(Path::new("Apps"))
        );
    }
    #[test]
    fn rename_preserves_settings_and_prefers_diffy_when_both_exist() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("gitboard-settings.json");
        File::default().write(&legacy).unwrap();
        assert_eq!(select(Some(dir.path()), None), Some(legacy));
        let current = dir.path().join(NAME);
        File::default().write(&current).unwrap();
        assert_eq!(select(Some(dir.path()), None), Some(current));
    }
    #[test]
    fn protected_install_and_invalid_files() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let blocked = home.join("blocked");
        fs::write(&blocked, "").unwrap();
        assert_eq!(select(Some(&blocked), Some(home)), Some(home.join(NAME)));
        fs::write(home.join(NAME), "{").unwrap();
        let p = select(Some(home), None).unwrap();
        assert!(File::read(&p).is_err());
        assert_eq!(fs::read_to_string(p).unwrap(), "{");
    }
}
