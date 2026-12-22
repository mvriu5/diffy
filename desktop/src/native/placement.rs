//! Window size and position, kept on this device apart from the portable settings.
use super::*;
use gpui::{DisplayId, Pixels, WindowBounds};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

pub(super) const MIN_SIZE: (f32, f32) = (540., 360.);
/// Part of the title bar that must stay reachable to move the window.
const GRIP: (f32, f32) = (120., 24.);
/// Snapped windows can reach a few pixels over the edge of the screen.
const SLACK: f32 = 8.;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Saved {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    #[serde(default)]
    maximized: bool,
    #[serde(default)]
    display: String,
}

struct Screen {
    id: DisplayId,
    name: String,
    area: Bounds<Pixels>,
}

impl Saved {
    fn of(window: &Window, cx: &App) -> Self {
        let state = window.window_bounds();
        #[cfg_attr(windows, allow(unused_mut))]
        let mut bounds = state.get_bounds();
        // macOS reports the title bar but adds it again when opening a window.
        #[cfg(not(windows))]
        if matches!(state, WindowBounds::Windowed(_)) {
            bounds.size = window.viewport_size();
        }
        Self {
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            maximized: matches!(state, WindowBounds::Maximized(_)),
            display: window
                .display(cx)
                .and_then(|d| d.uuid().ok())
                .map(|id| id.to_string())
                .unwrap_or_default(),
        }
    }
    fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
    fn write(&self, path: &Path) -> std::io::Result<()> {
        let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(tmp.as_file(), self)?;
        tmp.persist(path)?;
        Ok(())
    }
    /// The bounds to open with, if the title bar is reachable on a connected screen.
    fn fit(&self, screens: &[Screen]) -> Option<(DisplayId, WindowBounds)> {
        if ![self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite())
        {
            return None;
        }
        // Screens can overlap in logical pixels when their scaling differs.
        let (last, others): (Vec<_>, Vec<_>) = screens.iter().partition(|s| s.name == self.display);
        last.into_iter().chain(others).find_map(|screen| {
            let area = screen.area;
            let (left, top) = (f32::from(area.left()), f32::from(area.top()));
            let (right, bottom) = (f32::from(area.right()), f32::from(area.bottom()));
            let width = self.width.min(right - left).max(MIN_SIZE.0);
            let height = self.height.min(bottom - top).max(MIN_SIZE.1);
            let bounds = Bounds::new(
                gpui::point(px(self.x), px(self.y)),
                size(px(width), px(height)),
            );
            let grip = (self.x + width).min(right) - self.x.max(left);
            (area.contains(&bounds.center())
                && grip >= GRIP.0
                && self.y >= top - SLACK
                && self.y + GRIP.1 <= bottom)
                .then_some((
                    screen.id,
                    if self.maximized {
                        WindowBounds::Maximized(bounds)
                    } else {
                        WindowBounds::Windowed(bounds)
                    },
                ))
        })
    }
}

fn file() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("Diffy").join("window.json"))
}

/// Where to open the window, or None for the centered default.
pub(super) fn restore(cx: &App) -> Option<(DisplayId, WindowBounds)> {
    if cfg!(test) {
        return None;
    }
    let screens: Vec<_> = cx
        .displays()
        .iter()
        .map(|d| Screen {
            id: d.id(),
            name: d.uuid().map(|id| id.to_string()).unwrap_or_default(),
            area: d.visible_bounds(),
        })
        .collect();
    Saved::read(&file()?)?.fit(&screens)
}

#[derive(Default)]
pub(super) struct State {
    /// The latest placement that is not on disk yet.
    pending: Rc<RefCell<Option<Saved>>>,
    timer: Option<gpui::Task<()>>,
}

impl Board {
    pub(super) fn watch_placement(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        let Some(path) = file() else { return };
        let pending = self.placement.pending.clone();
        let target = path.clone();
        cx.on_app_quit(move |_, _| {
            if let Some(saved) = pending.borrow_mut().take() {
                let _ = saved.write(&target);
            }
            async {}
        })
        .detach();
        cx.observe_window_bounds(window, move |b, window, cx| {
            // A minimized window reports neither its size nor whether it was maximized.
            #[cfg(windows)]
            if background::win::minimized(window) {
                return;
            }
            *b.placement.pending.borrow_mut() = Some(Saved::of(window, cx));
            let executor = cx.background_executor().clone();
            let pending = b.placement.pending.clone();
            let path = path.clone();
            b.placement.timer = Some(cx.spawn(async move |_, _| {
                executor.timer(Duration::from_millis(500)).await;
                let Some(saved) = pending.borrow().clone() else {
                    return;
                };
                let copy = saved.clone();
                executor
                    .spawn(async move {
                        let _ = copy.write(&path);
                    })
                    .await;
                let mut pending = pending.borrow_mut();
                if pending.as_ref() == Some(&saved) {
                    *pending = None;
                }
            }));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: u64, name: &str, x: f32, y: f32, width: f32, height: f32) -> Screen {
        Screen {
            id: DisplayId::new(id),
            name: name.into(),
            area: Bounds::new(gpui::point(px(x), px(y)), size(px(width), px(height))),
        }
    }
    fn saved(x: f32, y: f32, width: f32, height: f32) -> Saved {
        Saved {
            x,
            y,
            width,
            height,
            maximized: false,
            display: "right".into(),
        }
    }

    #[test]
    fn restores_only_reachable_windows() {
        let screens = [
            screen(1, "main", 0., 0., 1920., 1040.),
            screen(2, "right", 1920., 0., 1280., 1000.),
        ];
        let place = |s: &Saved| s.fit(&screens).map(|(id, b)| (id, b.get_bounds()));
        let window = saved(2000., 50., 900., 700.);
        let (id, bounds) = place(&window).unwrap();
        assert_eq!(id, DisplayId::new(2));
        assert_eq!(bounds.size.width, px(900.));
        // The second screen was unplugged.
        assert!(window.fit(&screens[..1]).is_none());
        // On the main screen, whichever screen the file names.
        assert_eq!(
            place(&saved(100., 100., 900., 700.)).unwrap().0,
            DisplayId::new(1)
        );
        assert!(place(&saved(100., -60., 900., 700.)).is_none());
        assert!(place(&saved(100., 1030., 900., 700.)).is_none());
        assert!(place(&saved(f32::NAN, 0., 900., 700.)).is_none());
        // Snapped windows overlap the edge slightly.
        assert!(place(&saved(-7., -1., 960., 1047.)).is_some());
    }

    #[test]
    fn clamps_the_size_and_keeps_the_maximized_state() {
        let screens = [screen(1, "main", 0., 0., 1280., 700.)];
        let mut window = saved(0., 0., 3000., 20.);
        window.maximized = true;
        let (_, state) = window.fit(&screens).unwrap();
        assert!(matches!(state, WindowBounds::Maximized(_)));
        assert_eq!(state.get_bounds().size, size(px(1280.), px(MIN_SIZE.1)));
    }

    #[test]
    fn survives_a_restart_and_ignores_damaged_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Diffy").join("window.json");
        let window = saved(1., 2., 600., 400.);
        window.write(&path).unwrap();
        assert_eq!(Saved::read(&path), Some(window));
        std::fs::write(&path, "{").unwrap();
        assert!(Saved::read(&path).is_none());
    }
}
