//! Windows keeps the pinned shortcut's icon separately from WM_SETICON.
use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{APPMODEL_ERROR_NO_PACKAGE, HWND, PROPERTYKEY},
        Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        },
        Storage::{
            EnhancedStorage::{
                PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
                PKEY_AppUserModel_RelaunchDisplayNameResource,
                PKEY_AppUserModel_RelaunchIconResource,
            },
            Packaging::Appx::GetCurrentPackageFullName,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, STGM_READWRITE,
        },
        System::{
            Com::StructuredStorage::{PROPVARIANT, PVCHF_DEFAULT, PropVariantChangeType},
            Variant::VT_LPWSTR,
        },
        UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
        UI::Shell::{
            IShellLinkW, SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_PATHW, SHChangeNotify,
            SLGP_RAWPATH, ShellLink,
        },
    },
    core::{BSTR, HSTRING, Interface},
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Keep debug and portable installs separate, but keep the ID stable across colors.
fn app_id(exe: &HSTRING) -> String {
    let hash = format!("{:x}", Sha256::digest(exe.to_string_lossy().to_lowercase()));
    format!("Diffy.Desktop.{}", &hash[..16])
}

/// The identity that toasts share with the taskbar button. Packages have their own.
pub(crate) fn identity() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    app_id(&HSTRING::from(exe.as_path()))
}

/// Windows shows this icon on toasts of an app without a Start menu shortcut.
fn register_toast_icon(id: &str, icon: &Path) {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{id}"));
    let value: Vec<u16> = icon
        .display()
        .to_string()
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: all strings are null-terminated and outlive the call.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            windows_sys::w!("IconUri"),
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        );
    }
}

fn set_string(store: &IPropertyStore, key: &PROPERTYKEY, value: &str) -> windows::core::Result<()> {
    let mut wide = PROPVARIANT::default();
    // SAFETY: the shell copies the UTF-16 string before the variant is dropped.
    unsafe {
        PropVariantChangeType(
            &mut wide,
            &PROPVARIANT::from(value),
            PVCHF_DEFAULT,
            VT_LPWSTR,
        )?;
        store.SetValue(key, &wide)
    }
}

fn window_properties(
    store: &IPropertyStore,
    exe: &HSTRING,
    icon: &Path,
) -> windows::core::Result<()> {
    // Windows reads the relaunch properties when grouping the window by its ID.
    set_string(
        store,
        &PKEY_AppUserModel_RelaunchCommand,
        &format!("\"{}\"", exe.to_string_lossy()),
    )?;
    set_string(
        store,
        &PKEY_AppUserModel_RelaunchDisplayNameResource,
        "Diffy",
    )?;
    set_string(
        store,
        &PKEY_AppUserModel_RelaunchIconResource,
        &format!("{},0", icon.display()),
    )?;
    set_string(store, &PKEY_AppUserModel_ID, &app_id(exe))
}

// A different path per rendering avoids reusing Explorer's cached icon index.
fn save_icon(dir: &Path, png: &[u8]) -> Result<PathBuf> {
    let digest = format!("{:x}", Sha256::digest(png));
    let path = dir.join(format!("pip-{}.ico", &digest[..20]));
    if !path.is_file() {
        fs::create_dir_all(dir)?;
        let image = image::load_from_memory(png)?.into_rgba8();
        let mut frames = Vec::new();
        for n in [16, 20, 24, 32, 40, 48, 64] {
            let pixels = imageops::resize(&image, n, n, imageops::FilterType::Lanczos3);
            frames.push(IcoFrame::as_png(&pixels, n, n, ExtendedColorType::Rgba8)?);
        }
        frames.push(IcoFrame::with_encoded(
            png,
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )?);
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        IcoEncoder::new(&mut tmp).encode_images(&frames)?;
        tmp.flush()?;
        tmp.persist(&path)?;
    }
    Ok(path)
}

fn matches_path(buf: &[u16], path: &HSTRING) -> bool {
    let end = buf.iter().position(|v| *v == 0).unwrap_or(buf.len());
    buf[..end] == path[..]
        || String::from_utf16_lossy(&buf[..end]).eq_ignore_ascii_case(&path.to_string_lossy())
}

fn refresh(link: &Path, exe: &HSTRING, icon: &HSTRING) -> windows::core::Result<bool> {
    let path = HSTRING::from(link);
    // SAFETY: the calling thread owns a COM apartment. All strings and output
    // buffers live through their calls. Never resolve or launch a shortcut.
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = shortcut.cast()?;
        file.Load(&path, STGM_READWRITE)?;
        let mut buf = vec![0u16; 32768];
        shortcut.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        if !matches_path(&buf, exe) {
            return Ok(false);
        }
        let mut index = 0;
        buf.fill(0);
        shortcut.GetIconLocation(&mut buf, &mut index)?;
        // Saving triggers our directory watcher too. Do not write a second time.
        let store: IPropertyStore = shortcut.cast()?;
        let id = app_id(exe);
        let existing = store.GetValue(&PKEY_AppUserModel_ID)?;
        let same_id = BSTR::try_from(&existing).is_ok_and(|s| s == id.as_str());
        if same_id && index == 0 && matches_path(&buf, icon) {
            return Ok(false);
        }
        shortcut.SetIconLocation(icon, 0)?;
        if !same_id {
            set_string(&store, &PKEY_AppUserModel_ID, &id)?;
        }
        file.Save(&path, true)?;
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            Some(path.as_ptr().cast()),
            None,
        );
        Ok(true)
    }
}

static LATEST: Mutex<Option<PathBuf>> = Mutex::new(None);
static WAKE: OnceLock<Option<OwnedHandle>> = OnceLock::new();

pub(crate) fn unpackaged() -> bool {
    // SAFETY: query only the required name length, without an output buffer.
    unsafe { GetCurrentPackageFullName(&mut 0, None) == APPMODEL_ERROR_NO_PACKAGE }
}

pub(crate) fn clear(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if cfg!(test) || !unpackaged() {
        return;
    }
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(raw) = handle.as_raw()
    {
        // SAFETY: invoked before the window is destroyed on the owning thread.
        if let Ok(store) =
            unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(HWND(raw.hwnd.get() as _)) }
        {
            clear_properties(&store);
        }
    }
}

fn clear_properties(store: &IPropertyStore) {
    for key in [
        PKEY_AppUserModel_ID,
        PKEY_AppUserModel_RelaunchCommand,
        PKEY_AppUserModel_RelaunchDisplayNameResource,
        PKEY_AppUserModel_RelaunchIconResource,
    ] {
        // SAFETY: VT_EMPTY releases the shell's copy of this property.
        unsafe {
            let _ = store.SetValue(&key, &PROPVARIANT::default());
        }
    }
}

#[test]
fn taskbar_group_keeps_identity_when_icon_changes() -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow};
    let exe = HSTRING::from(std::env::current_exe()?.as_path());
    // SAFETY: hidden test window and its property store belong to this COM thread.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let hwnd = CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            std::ptr::null(),
            0,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(hwnd))?;
        for color in ["yellow.ico", "pink.ico"] {
            let path = std::env::temp_dir().join(color);
            window_properties(&store, &exe, &path)?;
            let id = store.GetValue(&PKEY_AppUserModel_ID)?;
            let icon = store.GetValue(&PKEY_AppUserModel_RelaunchIconResource)?;
            assert_eq!(BSTR::try_from(&id)?.to_string(), app_id(&exe));
            assert_eq!(
                BSTR::try_from(&icon)?.to_string(),
                format!("{},0", path.display())
            );
        }
        clear_properties(&store);
        drop(store);
        DestroyWindow(hwnd);
        CoUninitialize();
    }
    Ok(())
}

#[test]
fn shortcut_tracks_color_only_for_this_install() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let link = temp.path().join("Diffy.lnk");
    let target = std::env::current_exe()?;
    let exe = HSTRING::from(target.as_path());
    let other = HSTRING::from(temp.path().join("diffy.exe").as_path());
    let make = |name| {
        save_icon(
            temp.path(),
            &super::portrait(super::Accent::named(name)).png,
        )
    };
    let yellow = make("Yellow")?;
    let pink = make("Pink")?;
    assert_ne!(yellow, pink);
    assert_eq!(yellow, make("Yellow")?);
    assert_eq!(image::open(&yellow)?.width(), 256);
    let yellow = HSTRING::from(yellow.as_path());
    let pink = HSTRING::from(pink.as_path());
    // SAFETY: this test thread creates and releases its own temporary shell link.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        {
            let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shortcut.SetPath(&exe)?;
            shortcut
                .cast::<IPersistFile>()?
                .Save(&HSTRING::from(link.as_path()), true)?;
        }
        let before = fs::read(&link)?;
        assert!(!refresh(&link, &other, &pink)?);
        assert_eq!(fs::read(&link)?, before);
        assert!(refresh(&link, &exe, &yellow)?);
        assert!(!refresh(&link, &exe, &yellow)?);
        assert!(refresh(&link, &exe, &pink)?);
        assert!(!refresh(&link, &exe, &pink)?);
        CoUninitialize();
    }
    Ok(())
}

pub(super) fn update(hwnd: isize, png: &[u8]) -> Result<()> {
    // Packaged apps already have an identity assigned by Windows.
    if cfg!(test) || !unpackaged() {
        return Ok(());
    }
    let cache = dirs::data_local_dir()
        .ok_or("Missing LocalAppData")?
        .join(r"Diffy\Icons");
    let icon = save_icon(&cache, png)?;
    let exe = HSTRING::from(std::env::current_exe()?.as_path());
    // SAFETY: this is Diffy's live window on its owning GPUI thread.
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(HWND(hwnd as _))? };
    window_properties(&store, &exe, &icon)?;
    register_toast_icon(&app_id(&exe), &icon);
    let Some(wake) = WAKE.get_or_init(|| {
        // SAFETY: unnamed auto-reset event, exclusively owned until process exit.
        let raw = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if raw.is_null() {
            return None;
        }
        let event = unsafe { OwnedHandle::from_raw_handle(raw) };
        let worker = event.try_clone().ok()?;
        std::thread::Builder::new()
            .name("diffy-icon".into())
            .spawn(move || {
                if let Err(e) = watch(worker) {
                    eprintln!("Taskbar icon: {e}");
                }
            })
            .ok()?;
        Some(event)
    }) else {
        return Err("Cannot start icon watcher".into());
    };
    *LATEST.lock().unwrap() = Some(icon);
    // SAFETY: WAKE owns the handle for the life of the process.
    unsafe {
        SetEvent(wake.as_raw_handle());
    }
    Ok(())
}

fn watch(wake: OwnedHandle) -> Result<()> {
    let exe = HSTRING::from(std::env::current_exe()?.as_path());
    let pins = dirs::config_dir()
        .ok_or("Missing AppData")?
        .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    // SAFETY: dedicated COM thread. Wait only on handles owned by this thread.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let mut icon = None;
        let mut change = None;
        loop {
            if change.is_none() {
                change = FindFirstChangeNotificationW(
                    &HSTRING::from(pins.as_path()),
                    false,
                    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                )
                .ok();
            }
            let mut handles = vec![wake.as_raw_handle()];
            if let Some(h) = change {
                handles.push(h.0);
            }
            match WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE) {
                0 => {
                    if let Some(path) = LATEST.lock().unwrap().take() {
                        icon = Some(HSTRING::from(path.as_path()));
                    }
                }
                1 => {
                    let h = change.unwrap();
                    if FindNextChangeNotification(h).is_err() {
                        let _ = FindCloseChangeNotification(h);
                        change = None;
                    }
                    // Explorer may still be writing a newly pinned shortcut.
                    std::thread::sleep(Duration::from_millis(180));
                }
                _ => break,
            }
            if let Some(icon) = &icon
                && let Ok(entries) = fs::read_dir(&pins)
            {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
                        && entry.file_type().is_ok_and(|t| t.is_file())
                    {
                        let _ = refresh(&path, &exe, icon);
                    }
                }
            }
        }
        if let Some(h) = change {
            let _ = FindCloseChangeNotification(h);
        }
        CoUninitialize();
    }
    Ok(())
}
