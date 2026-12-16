use super::*;
use std::process::{Command, Stdio};

#[derive(Clone)]
pub(super) struct Editor {
    pub name: &'static str,
    path: PathBuf,
    image: Option<Arc<gpui::Image>>,
}
pub(super) fn detect() -> Vec<Editor> {
    #[cfg(windows)]
    let (roots, apps) = {
        let mut roots = Vec::new();
        if let Some(local) = dirs::data_local_dir() {
            roots.push(local.join("Programs"));
        }
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join("AppData/Local/Programs"));
        }
        for key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(dir) = std::env::var_os(key) {
                roots.push(PathBuf::from(dir));
            }
        }
        (
            roots,
            vec![
                ("VS Code", "Microsoft VS Code/Code.exe"),
                ("Cursor", "cursor/Cursor.exe"),
                ("Zed", "Zed/Zed.exe"),
                ("Windsurf", "Windsurf/Windsurf.exe"),
                (
                    "VS Code Insiders",
                    "Microsoft VS Code Insiders/Code - Insiders.exe",
                ),
                ("VSCodium", "VSCodium/VSCodium.exe"),
                ("Sublime Text", "Sublime Text/sublime_text.exe"),
                ("Antigravity", "Antigravity/Antigravity.exe"),
            ],
        )
    };
    #[cfg(target_os = "macos")]
    let (roots, apps) = {
        let mut roots = vec![PathBuf::from("/Applications")];
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join("Applications"));
        }
        (
            roots,
            vec![
                ("VS Code", "Visual Studio Code.app"),
                ("Cursor", "Cursor.app"),
                ("Zed", "Zed.app"),
                ("Windsurf", "Windsurf.app"),
                ("Sublime Text", "Sublime Text.app"),
                ("WebStorm", "WebStorm.app"),
                ("IntelliJ IDEA", "IntelliJ IDEA.app"),
            ],
        )
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let (roots, apps) = (
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .collect::<Vec<_>>(),
        vec![
            ("VS Code", "code"),
            ("Cursor", "cursor"),
            ("Zed", "zed"),
            ("Windsurf", "windsurf"),
            ("Sublime Text", "subl"),
        ],
    );
    let mut found = Vec::new();
    for (name, relative) in apps {
        if let Some(path) = roots
            .iter()
            .map(|root| root.join(relative))
            .find(|p| p.exists())
        {
            found.push(Editor {
                name,
                image: app_icon(&path),
                path,
            });
        }
    }
    found
}
#[cfg(windows)]
fn app_icon(path: &Path) -> Option<Arc<gpui::Image>> {
    use std::{mem::size_of, os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::{
        Graphics::Gdi::*,
        UI::{Shell::ExtractIconExW, WindowsAndMessaging::*},
    };
    let name = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut handle = null_mut();
    let mut info = ICONINFO::default();
    // SAFETY: name is NUL terminated, storage is provided for one icon, and all
    // owned handles returned by the shell and GDI are released below.
    unsafe {
        ExtractIconExW(name.as_ptr(), 0, &mut handle, null_mut(), 1);
        if handle.is_null() {
            return None;
        }
        let ok = GetIconInfo(handle, &mut info);
        DestroyIcon(handle);
        if ok == 0 {
            return None;
        }
    }
    let pixels = (|| {
        if info.hbmColor.is_null() {
            return None;
        }
        let mut bmp = BITMAP::default();
        // SAFETY: hbmColor is live and bmp has the exact size requested.
        if unsafe {
            GetObjectW(
                info.hbmColor,
                size_of::<BITMAP>() as i32,
                (&mut bmp as *mut BITMAP).cast(),
            )
        } == 0
        {
            return None;
        }
        let (w, h) = (bmp.bmWidth, bmp.bmHeight);
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            return None;
        }
        let mut layout = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // SAFETY: 32-bit rows have no padding. The buffer covers every requested row.
        let rows = unsafe {
            let dc = GetDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let n = GetDIBits(
                dc,
                info.hbmColor,
                0,
                h as u32,
                rgba.as_mut_ptr().cast(),
                &mut layout,
                DIB_RGB_COLORS,
            );
            ReleaseDC(null_mut(), dc);
            n
        };
        if rows != h {
            return None;
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            return None;
        }
        image::RgbaImage::from_raw(w as u32, h as u32, rgba)
    })();
    // SAFETY: both bitmap handles belong to this GetIconInfo call.
    unsafe {
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    pixels?.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes.into_inner(),
    )))
}
#[cfg(not(windows))]
fn app_icon(_: &Path) -> Option<Arc<gpui::Image>> {
    None
}
impl Editor {
    pub(super) fn icon(&self) -> Div {
        let view = row().size(px(18.)).justify_center().flex_none();
        if let Some(pic) = &self.image {
            view.child(img(pic.clone()).size_full())
        } else {
            view.child(icon("open", MUTED).size(px(15.)))
        }
    }

    fn open(&self, tree: &Tree) -> Result<()> {
        tree.check()?;
        #[cfg(target_os = "macos")]
        let mut cmd = {
            let mut cmd = Command::new("/usr/bin/open");
            cmd.arg("-a").arg(&self.path);
            cmd
        };
        #[cfg(not(target_os = "macos"))]
        let mut cmd = Command::new(&self.path);
        let mut child = cmd
            .arg(&tree.path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Could not open the editor. Check the installation.")?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}
impl Board {
    pub(super) fn open_tree_editor(&mut self, editor: Editor, cx: &mut Context<Self>) {
        let Some(tree) = self.conversation().tree.clone() else {
            return;
        };
        let id = self.conversation().id;
        self.chat_mut().menu = "";
        if !self.chat.store.projects.contains(&tree.project) {
            self.chat_mut().notice = "Reconnect this project in Settings first.".into();
            cx.notify();
            return;
        }
        let name = editor.name;
        let owner = self.chat.file.clone();
        let work = cx.background_spawn(async move { editor.open(&tree) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |b, cx| {
                if b.chat.file != owner {
                    return;
                }
                match result {
                    Ok(()) => {
                        b.chat.store.editor = name.into();
                        b.save_chat();
                        if portable::update(|file| file.editor = name.into()).is_err() {
                            b.error = Some("Could not save your editor preference.");
                        }
                    }
                    Err(e) => {
                        if let Some(t) = b.chat.get_mut(id) {
                            t.notice = e.into();
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(all(test, windows))]
#[test]
fn installed_editor_icons() {
    for editor in detect() {
        if matches!(editor.name, "VS Code" | "Zed") {
            let img = editor.image.expect(editor.name);
            assert!(img.bytes.starts_with(b"\x89PNG"));
            println!("{} icon decoded", editor.name);
        }
    }
}
