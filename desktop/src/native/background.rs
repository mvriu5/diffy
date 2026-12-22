//! Keep the window's Board alive so the existing CLI streams, worktrees and
//! history writer remain owned by one process until the last reply is saved.
use super::*;
use std::time::Duration;

#[cfg(windows)]
pub(super) fn reopen() -> bool {
    win::Wake::signal(win::NAME)
}

mod tray;
impl Board {
    pub(super) fn run_in_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backgrounded {
            return;
        }
        #[cfg(windows)]
        let Some(wake) = win::Wake::new(win::NAME) else {
            self.error = Some("Cannot run in the background. Keep Diffy open until work finishes.");
            cx.notify();
            return;
        };
        #[cfg(windows)]
        {
            self.chat.stop_dictation();
            if !win::show(window, false) {
                self.error = Some("Could not hide Diffy. Your sessions are still running.");
                cx.notify();
                return;
            }
        }
        #[cfg(target_os = "macos")]
        cx.hide();
        self.backgrounded = true;
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                executor.timer(Duration::from_millis(250)).await;
                let keep_waiting = this.update_in(cx, |b, window, cx| {
                    // A chat may already have restored the window for a decision.
                    if !b.backgrounded {
                        return false;
                    }
                    #[cfg(windows)]
                    let reopen = wake.requested();
                    #[cfg(target_os = "macos")]
                    let reopen = window.is_window_active();
                    if !reopen {
                        if b.chat.has_running_session() || b.keep_in_tray() {
                            return true;
                        }
                        if b.chat.save().is_ok() && b.notes.flush() && b.tabs.save(b.tab).is_ok() {
                            #[cfg(windows)]
                            pip::taskbar::clear(window);
                            cx.quit();
                            return false;
                        }
                        b.error = Some("Could not save chat history or notes. Diffy stayed open.");
                    }
                    b.bring_forward(window, cx);
                    false
                });
                if !matches!(keep_waiting, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(windows)]
pub(super) mod win {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{IsIconic, SW_HIDE, SW_SHOW, ShowWindowAsync},
    };

    // Local to the interactive Windows session, present only while hidden. The
    // instance lock covers later starts; versions without it still use this event.
    #[cfg(not(test))]
    pub(super) const NAME: *const u16 = windows_sys::w!(r"Local\Diffy.Reopen");
    #[cfg(test)]
    pub(super) const NAME: *const u16 = windows_sys::w!(r"Local\Diffy.Test.Window");
    pub(super) struct Wake(HANDLE);

    impl Wake {
        pub(super) fn new(name: *const u16) -> Option<Self> {
            unsafe {
                let handle = CreateEventW(std::ptr::null(), 0, 0, name);
                if handle.is_null() {
                    return None;
                }
                let wake = Self(handle);
                (GetLastError() != ERROR_ALREADY_EXISTS).then_some(wake)
            }
        }

        pub(super) fn signal(name: *const u16) -> bool {
            unsafe {
                let handle = OpenEventW(EVENT_MODIFY_STATE, 0, name);
                if handle.is_null() {
                    return false;
                }
                let wake = Self(handle);
                SetEvent(wake.0) != 0
            }
        }

        pub(super) fn requested(&self) -> bool {
            unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
        }
    }

    impl Drop for Wake {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    pub(crate) fn flash(window: &gpui::Window) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{FLASHW_TRAY, FLASHWINFO, FlashWindowEx};
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return;
        };
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: raw.hwnd.get() as _,
            dwFlags: FLASHW_TRAY,
            uCount: 5,
            dwTimeout: 0,
        };
        unsafe {
            FlashWindowEx(&info);
        }
    }

    pub(crate) fn minimized(window: &gpui::Window) -> bool {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return false;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return false;
        };
        unsafe { IsIconic(raw.hwnd.get() as _) != 0 }
    }

    pub(crate) fn show(window: &gpui::Window, visible: bool) -> bool {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return false;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return false;
        };
        // Post the operation so activation callbacks cannot reenter GPUI's App borrow.
        unsafe {
            ShowWindowAsync(raw.hwnd.get() as _, if visible { SW_SHOW } else { SW_HIDE }) != 0
        }
    }

    #[test]
    fn relaunch_only_wakes_a_background_window() {
        let name = windows_sys::w!(r"Local\Diffy.Test.Reopen");
        assert!(!Wake::signal(name));
        let wake = Wake::new(name).unwrap();
        assert!(Wake::new(name).is_none());
        assert!(Wake::signal(name));
        assert!(wake.requested());
        assert!(!wake.requested());
        drop(wake);
        assert!(!Wake::signal(name));
    }
}
