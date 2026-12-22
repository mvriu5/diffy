use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    time::Duration,
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const ASSET: &str = if cfg!(windows) {
    "Diffy-Windows-X64-Setup.exe"
} else {
    "Diffy-macOS-ARM64.pkg"
};
const MAX: u64 = 300 * 1024 * 1024;
#[derive(Clone, Debug)]
struct Release {
    tag: String,
    digest: String,
    size: u64,
}
#[derive(Default)]
pub(super) struct Updates {
    release: Option<Release>,
    busy: bool,
    status: &'static str,
}
fn version(raw: &str) -> Option<[u32; 3]> {
    let mut parts = raw.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let p = parts.next()?;
        *n = p.parse().ok()?;
        if n.to_string() != p {
            return None;
        }
    }
    parts.next().is_none().then_some(v)
}
pub(super) fn supported() -> bool {
    #[cfg(windows)]
    {
        cfg!(target_arch = "x86_64") && pip::taskbar::unpackaged()
    }
    #[cfg(not(windows))]
    {
        cfg!(all(target_os = "macos", target_arch = "aarch64"))
    }
}
fn parse(v: &V, current: &str) -> Result<Option<Release>> {
    let tag = text(v, "tag_name");
    let ver = tag
        .strip_prefix('v')
        .and_then(version)
        .ok_or("Invalid release version.")?;
    if v["draft"] != false
        || v["prerelease"] != false
        || ver <= version(current).ok_or("Invalid app version.")?
    {
        return Ok(None);
    }
    let asset = nodes(&v["assets"])
        .iter()
        .find(|a| a["name"] == ASSET)
        .ok_or("Installer unavailable for this platform.")?;
    let digest = text(asset, "digest")
        .strip_prefix("sha256:")
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Missing installer checksum.")?;
    let size = asset["size"]
        .as_u64()
        .filter(|s| (1..=MAX).contains(s))
        .ok_or("Unexpected installer size.")?;
    Ok(Some(Release {
        tag: tag.to_owned(),
        digest: digest.into(),
        size,
    }))
}
fn get(url: &str, seconds: u64) -> Result<reqwest::blocking::Response> {
    reqwest::blocking::Client::builder()
        .https_only(true)
        .user_agent(concat!("Diffy/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(seconds))
        .build()
        .and_then(|c| c.get(url).send())
        .and_then(|r| r.error_for_status())
        .map_err(|_| "Could not reach GitHub Releases.")
}
fn latest() -> Result<Option<Release>> {
    let res = get(
        "https://api.github.com/repos/mvriu5/diffy/releases/latest",
        15,
    )?;
    let v: V =
        serde_json::from_reader(res.take(1024 * 1024)).map_err(|_| "Invalid release data.")?;
    parse(&v, CURRENT)
}
fn verify(mut input: impl Read, mut out: impl Write, release: &Release) -> Result<()> {
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    let mut total = 0;
    loop {
        let n = input.read(&mut buf).map_err(|_| "Download interrupted.")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > release.size {
            return Err("Unexpected download size.");
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n])
            .map_err(|_| "Cannot write installer.")?;
    }
    if total != release.size || format!("{:x}", hash.finalize()) != release.digest {
        return Err("Installer verification failed.");
    }
    Ok(())
}
fn download(r: Release) -> Result<std::path::PathBuf> {
    let url = format!(
        "https://github.com/mvriu5/diffy/releases/download/{}/{ASSET}",
        r.tag
    );
    let dir = dirs::cache_dir()
        .ok_or("Missing cache directory.")?
        .join("Diffy/updates");
    std::fs::create_dir_all(&dir).map_err(|_| "Cannot create update folder.")?;
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| "Cannot create installer.")?;
    verify(get(&url, 180)?, &mut tmp, &r)?;
    let path = dir.join(ASSET);
    tmp.persist(&path).map_err(|_| "Cannot save installer.")?;
    Ok(path)
}
impl Board {
    pub(super) fn schedule_updates(&self, cx: &mut Context<Self>) {
        if !supported() || cfg!(test) {
            return;
        }
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let mut delay = 5;
            loop {
                executor.timer(Duration::from_secs(delay)).await;
                if this
                    .update(cx, |b, cx| {
                        if b.preferences.automatic_updates {
                            b.check_updates(cx)
                        }
                    })
                    .is_err()
                {
                    break;
                }
                delay = 86400;
            }
        })
        .detach();
    }
    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.updates.busy {
            return;
        }
        self.updates.busy = true;
        self.updates.status = "Checking GitHub Releases…";
        let task = cx.background_spawn(async { latest() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.updates.busy = false;
                match result {
                    Ok(r) => {
                        b.updates.status = if r.is_some() {
                            "Update available"
                        } else {
                            "Up to date"
                        };
                        b.updates.release = r
                    }
                    Err(e) => b.updates.status = e,
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn install_update(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.updates.release.clone() else {
            return;
        };
        if self.updates.busy {
            return;
        }
        self.updates.busy = true;
        self.updates.status = "Downloading and verifying…";
        let task = cx.background_spawn(async move { download(r) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.updates.busy = false;
                b.updates.status = match result {
                    Err(e) => e,
                    Ok(path) => {
                        if !b.ready_to_exit() {
                            b.updates.status = b.error.unwrap_or("Could not quit.");
                            cx.notify();
                            return;
                        }
                        #[cfg(windows)]
                        let launch = {
                            let mut installer = std::process::Command::new(path);
                            // Existing Inno installations can upgrade without a second wizard.
                            if std::env::current_exe()
                                .ok()
                                .and_then(|p| p.parent().map(|d| d.join("unins000.exe")))
                                .is_some_and(|p| p.is_file())
                            {
                                installer.args(["/SILENT", "/NORESTART"]);
                            }
                            installer.spawn()
                        };
                        #[cfg(not(windows))]
                        let launch = std::process::Command::new("/usr/bin/open")
                            .arg(path)
                            .spawn();
                        if launch.is_ok() {
                            cx.quit();
                            return;
                        }
                        "Could not open installer."
                    }
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn ready_to_exit(&mut self) -> bool {
        if self.chat.has_running_session() || self.tabs.reviews().any(|s| s.sending) {
            self.error = Some("Wait for active chats and review submissions before quitting.");
        } else if self.notes.flush()
            && self.tabs.save(self.tab).is_ok()
            && (self.api.is_none() || self.chat.save().is_ok())
        {
            return true;
        } else {
            self.error = Some("Could not save your work. Retry before quitting.")
        }
        false
    }
    pub(super) fn update_settings(&self, cx: &mut Context<Self>) -> Div {
        let mut group = settings::group().child(label(format!("Diffy {CURRENT}"), FG, 14.));
        #[cfg(any(windows, target_os = "macos"))]
        if self.tray.is_some() {
            group = group.child(self.setting(
                "tray",
                preferences::pref_row("Keep running in tray when closed").child(
                    self.preference_toggle(
                        "tray".into(),
                        self.preferences.close_to_tray,
                        |p| p.close_to_tray = !p.close_to_tray,
                        cx,
                    ),
                ),
                cx,
            ));
        }
        if !supported() {
            return group.child(label(
                "Use your distribution channel for updates.",
                MUTED,
                12.,
            ));
        }
        group = group.child(self.setting(
            "auto-update",
            preferences::pref_row("Check for updates automatically").child(self.preference_toggle(
                "auto-update".into(),
                self.preferences.automatic_updates,
                |p| p.automatic_updates = !p.automatic_updates,
                cx,
            )),
            cx,
        ));
        let mut actions = row().gap(px(8.)).flex_wrap();
        if !self.updates.busy {
            actions = actions.child(
                button("Check for updates")
                    .id("check-update")
                    .on_click(cx.listener(|b, _, _, cx| b.check_updates(cx))),
            );
            if let Some(r) = &self.updates.release {
                actions = actions
                    .child(
                        button("Quit and install")
                            .id("install-update")
                            .on_click(cx.listener(|b, _, _, cx| b.install_update(cx))),
                    )
                    .child(label(r.tag.clone(), FG, 13.));
            }
        }
        group
            .child(actions)
            .child(label(self.updates.status, MUTED, 12.))
    }
    pub(super) fn update_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let r = self.updates.release.as_ref()?;
        Some(
            row()
                .px(px(24.))
                .pt(px(10.))
                .gap(px(12.))
                .child(label(format!("Diffy {} available", r.tag), FG, 13.))
                .child(
                    button("View update")
                        .id("update-info")
                        .on_click(cx.listener(|b, _, _, cx| b.action("settings", cx))),
                ),
        )
    }
}
#[test]
fn only_new_stable_verified_installers() {
    let mut v = json!({"tag_name":"v1.10.0","draft":false,"prerelease":false,"assets":[{"name":ASSET,"digest":format!("sha256:{:x}",Sha256::digest(b"abc")),"size":3}]});
    let r = parse(&v, "1.9.9").unwrap().unwrap();
    assert!(verify(&b"abc"[..], std::io::sink(), &r).is_ok());
    for bad in ["ab", "abd", "abcd"] {
        assert!(verify(bad.as_bytes(), std::io::sink(), &r).is_err())
    }
    assert!(parse(&v, "1.10.0").unwrap().is_none());
    v["prerelease"] = json!(true);
    assert!(parse(&v, "1.0.0").unwrap().is_none());
    v["prerelease"] = json!(false);
    v["assets"][0]["digest"] = V::Null;
    assert!(parse(&v, "1.0.0").is_err());
    assert!(version("1.2.3/../../").is_none());
}
