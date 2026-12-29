use super::*;
pub(super) mod life;
use gpui::{Animation, AnimationExt, RenderImage};
use image::{Frame, RgbaImage};
use settings::Accent;
use std::{cell::RefCell, time::Duration};

#[cfg(windows)]
pub(super) mod taskbar;

struct Portrait {
    fur: Arc<RenderImage>,
    face: Arc<RenderImage>,
    #[cfg(windows)]
    handles: [windows_sys::Win32::UI::WindowsAndMessaging::HICON; 2],
    png: Vec<u8>,
    flip: std::cell::OnceCell<Vec<Arc<RenderImage>>>,
}

fn render(mut pixels: RgbaImage) -> Arc<RenderImage> {
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2); // GPUI uses BGRA.
    }
    Arc::new(RenderImage::new([Frame::new(pixels)]))
}

pub(super) fn fur_mask() -> RgbaImage {
    image::load_from_memory(include_bytes!("../../assets/pip-fur.png"))
        .unwrap()
        .into_rgba8()
}

pub(super) fn face_mask() -> RgbaImage {
    image::load_from_memory(include_bytes!("../../assets/pip-face.png"))
        .unwrap()
        .into_rgba8()
}

pub(super) fn tint(mut fur: RgbaImage, base: u32, light: u32) -> RgbaImage {
    // The mask encodes four lighting stops: shadow, base, highlight, white.
    let stops = [0, base, light, 0xffffff].map(u32::to_be_bytes);
    for p in fur.pixels_mut() {
        let v = p[0] as usize;
        let i = (v / 85).min(2);
        let t = v - 85 * i;
        for k in 0..3 {
            p[k] = ((stops[i][k + 1] as usize * (85 - t) + stops[i + 1][k + 1] as usize * t + 42)
                / 85) as u8;
        }
    }
    fur
}

impl Portrait {
    fn new(accent: Accent) -> Self {
        let fur = tint(fur_mask(), accent.base, accent.light);
        let face = face_mask();
        let png = {
            let mut merged = fur.clone();
            image::imageops::overlay(&mut merged, &face, 0, 0);
            let mut out = std::io::Cursor::new(Vec::new());
            merged.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        Self {
            fur: render(fur),
            face: render(face),
            #[cfg(windows)]
            handles: [32, 64].map(|size| {
                use windows_sys::Win32::UI::WindowsAndMessaging::CreateIconFromResourceEx;
                // SAFETY: the aligned PNG buffer remains valid for the duration of decoding.
                unsafe {
                    CreateIconFromResourceEx(
                        png.as_ptr(),
                        png.len() as u32,
                        1,
                        0x30000,
                        size,
                        size,
                        0,
                    )
                }
            }),
            flip: Default::default(),
            png,
        }
    }
}

#[cfg(windows)]
impl Drop for Portrait {
    fn drop(&mut self) {
        for handle in self.handles {
            if !handle.is_null() {
                // SAFETY: only this cache owns these non-shared handles.
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(handle);
                }
            }
        }
    }
}

fn portrait(accent: Accent) -> std::rc::Rc<Portrait> {
    // At most one entry per palette color, shared by every message on the UI thread.
    thread_local! {
        static CACHE: RefCell<HashMap<u32, std::rc::Rc<Portrait>>> = RefCell::default();
    }
    CACHE.with_borrow_mut(|cache| {
        cache
            .entry(accent.base)
            .or_insert_with(|| std::rc::Rc::new(Portrait::new(accent)))
            .clone()
    })
}

pub(super) fn set_window_icon(_window: &Window, _accent: Accent) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, PostMessageW, WM_SETICON,
        };
        let Ok(handle) = HasWindowHandle::window_handle(_window) else {
            return;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return;
        };
        let p = portrait(_accent);
        if let Err(e) = taskbar::update(raw.hwnd.get(), &p.png) {
            eprintln!("Taskbar icon: {e}");
        }
        for (kind, icon) in [ICON_SMALL, ICON_BIG].into_iter().zip(p.handles) {
            if !icon.is_null() {
                // SAFETY: the UI-thread cache outlives the window and its queued messages.
                unsafe {
                    PostMessageW(raw.hwnd.get() as _, WM_SETICON, kind as _, icon as _);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        use objc2::{AnyThread, MainThreadMarker};
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::NSData;
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let data = NSData::with_bytes(&portrait(_accent).png);
        if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
            // SAFETY: called on the main thread with our own immutable, decoded icon.
            unsafe {
                NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Action {
    Still,
    Sleep,
    Wink,
    Surprise,
    Celebrate,
    Wait,
    Test,
    Compress,
    Coffee,
    Wake,
    Glance,
    Think,
    Fetch,
    Read,
    Edit,
    Run,
    Write,
}

impl Action {
    pub(super) fn current(p: &ai::chat_cli::Progress) -> Self {
        if let Some((_, ok)) = p.reaction.filter(|(at, _)| at.elapsed().as_millis() < 950) {
            return if !ok {
                Self::Surprise
            } else if p.tests[0] > 0 && p.tests[1] == 0 {
                Self::Celebrate
            } else {
                Self::Wink
            };
        }
        if !p.active {
            return Self::Write;
        }
        let Some((i, (_, name))) = p.steps.iter().enumerate().next_back() else {
            return Self::Think;
        };
        match name.as_str() {
            "Komprimiere Kontext" => Self::Compress,
            "Git Fetch" | "Suche im Web" => Self::Fetch,
            "Durchsuche Dateien" | "Lese Datei" => Self::Read,
            "Bearbeite Dateien" => Self::Edit,
            "Denke nach" | "Bereite Anfrage vor" | "Erstelle Plan" => Self::Think,
            ai::chat_cli::COMMAND | "Verwende Werkzeug" => {
                let detail = p
                    .details
                    .get(&i)
                    .map(|d| d.to_ascii_lowercase())
                    .unwrap_or_default();
                if ai::chat_cli::tests_command(&detail) {
                    return Self::Test;
                }
                if [
                    "git fetch",
                    "diffy_fetch",
                    "webfetch",
                    "websearch",
                    "curl ",
                    "invoke-webrequest",
                ]
                .iter()
                .any(|key| detail.contains(key))
                {
                    Self::Fetch
                } else {
                    Self::Run
                }
            }
            _ => Self::Run,
        }
    }

    // Body lift and gaze offsets in logical pixels at chat size.
    fn pose(self, t: f32) -> (f32, f32, f32) {
        let a = std::f32::consts::TAU * t;
        let wave = a.sin();
        match self {
            Self::Still => (0., 0., 0.),
            Self::Glance => (0., 2., -1.),
            Self::Test => (0., wave, 1.),
            Self::Wait => (-0.4 * wave, 0., -1.4),
            Self::Sleep => (0.6 * wave, 0., 0.),
            Self::Wink | Self::Surprise | Self::Celebrate => (-2. * wave.abs(), 0., 0.),
            Self::Wake | Self::Coffee | Self::Compress => (0.5 * wave, 0., 0.),
            Self::Think => (-0.5 * wave, 1.6 * wave, -1.6),
            Self::Fetch => (-2. * wave.max(0.), 0., -2. * a.cos()),
            Self::Read => (0., 2. * wave, 0.8 - a.cos() * 0.6),
            Self::Edit => (wave.abs(), 1.4 * wave, 1.2),
            Self::Run => (-1.8 * wave.abs(), 0., 0.6),
            Self::Write => (0.5 * wave, 1.8 * wave, 0.9 + 0.6 * (2. * a).sin()),
        }
    }
}

fn layers(el: Div, p: &Portrait, (lift, x, y): (f32, f32, f32)) -> Div {
    el.top(px(lift))
        .child(img(p.fur.clone()).size_full())
        .child(
            img(p.face.clone())
                .absolute()
                .size_full()
                .left(px(x))
                .top(px(y)),
        )
}

pub(super) fn icon(accent: Accent, size: f32) -> Div {
    layers(
        div().relative().flex_none().size(px(size)),
        &portrait(accent),
        Action::Still.pose(0.),
    )
}

pub(super) fn chat(accent: Accent, action: Action) -> Div {
    let ms = match action {
        Action::Still => return icon(accent, 22.),
        Action::Sleep => 3500,
        Action::Test => 850,
        Action::Wait => 2400,
        Action::Coffee => 1800,
        Action::Compress => 1350,
        Action::Wink | Action::Surprise | Action::Celebrate | Action::Wake | Action::Glance => 950,
        Action::Think => 3200,
        Action::Fetch => 1150,
        Action::Read => 1650,
        Action::Run => 1450,
        Action::Edit => 900,
        Action::Write => 1850,
    };
    let p = portrait(accent);
    div().size(px(22.)).flex_none().child(
        div().relative().size_full().with_animation(
            "pip-live",
            Animation::new(Duration::from_millis(ms))
                .repeat_synced()
                .with_max_fps(24.),
            move |el, t| el.child(life::special(&p, action, t)),
        ),
    )
}

#[test]
fn palette_drives_native_and_chat_icons() {
    let mut colors = HashSet::new();
    for name in ["Green", "Blue", "Violet", "Orange", "Yellow", "Pink"] {
        let accent = Accent::named(name);
        let p = portrait(accent);
        assert!(std::rc::Rc::ptr_eq(&p, &portrait(accent)));
        let pixels = p.fur.as_bytes(0).unwrap();
        assert_eq!(pixels[3], 0);
        let center = 4 * (128 * 256 + 128);
        assert!(colors.insert(pixels[center..center + 4].to_vec()));
        #[cfg(windows)]
        assert!(p.handles.iter().all(|h| !h.is_null()));
    }
}

#[test]
fn live_actions_follow_the_latest_step_and_stop_on_text() {
    use Action::*;
    let mut p = ai::chat_cli::Progress::default();
    for (name, action) in [
        ("Denke nach", Think),
        ("Git Fetch", Fetch),
        ("Suche im Web", Fetch),
        ("Lese Datei", Read),
        ("Bearbeite Dateien", Edit),
        (ai::chat_cli::COMMAND, Run),
    ] {
        p.status(name);
        assert_eq!(Action::current(&p), action);
    }
    p.details
        .insert(p.steps.len() - 1, "git fetch origin".into());
    assert_eq!(Action::current(&p), Fetch);
    p.active = false;
    assert_eq!(Action::current(&p), Write);
    let mut poses = HashSet::new();
    for action in [Think, Fetch, Read, Edit, Run, Write] {
        let (y, x, dy) = action.pose(0.2);
        assert!(poses.insert([y, x, dy].map(f32::to_bits)));
        assert!(y.abs() <= 2. && x.abs() <= 2. && dy.abs() <= 2.);
    }
}

pub(super) fn welcome(accent: Accent, typing: bool, attached: bool, reduced: bool) -> Div {
    let p = portrait(accent);
    let view = div().size(px(72.)).relative().flex_none();
    if reduced {
        return view.child(icon(accent, 72.));
    }
    view.child(
        div().relative().size_full().with_animation(
            ("pip-welcome", typing as usize + 2 * attached as usize),
            Animation::new(Duration::from_millis(3800))
                .repeat()
                .with_max_fps(24.),
            move |el, t| {
                let wave = (t * std::f32::consts::TAU).sin();
                let (x, y) = if attached && t < 0.24 {
                    (-4., 4.)
                } else if typing {
                    (2. * wave, 4.)
                } else {
                    (1.6 * wave, 0.6 * wave)
                };
                layers(el, &p, (-2.2 * wave, x, y))
            },
        ),
    )
}
