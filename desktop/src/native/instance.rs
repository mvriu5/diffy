//! One Diffy process per user session. Two processes would overwrite each
//! other's tabs, notes and chat history.
use super::*;
#[cfg(windows)]
use std::sync::OnceLock;
use std::time::Duration;

enum Claim<T> {
    First(T),
    /// The running instance was asked to show its window.
    Running,
    /// It cannot be reached, for example because it runs as administrator.
    #[cfg(windows)]
    Unreachable,
}

#[cfg(windows)]
static HELD: OnceLock<win::Instance> = OnceLock::new();
#[cfg(not(windows))]
static HELD: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// Reserves this session for the life of the process. False: another Diffy took over.
#[cfg(windows)]
pub(super) fn claim() -> bool {
    match win::claim("Diffy", Duration::from_secs(10)) {
        Claim::First(instance) => {
            let _ = HELD.set(instance);
            // A version without this lock may still be hidden in the tray.
            !background::reopen()
        }
        Claim::Running => false,
        Claim::Unreachable => {
            win::explain();
            false
        }
    }
}

#[cfg(not(windows))]
pub(super) fn claim() -> bool {
    let Some(path) = dirs::data_local_dir().map(|d| d.join("Diffy").join("instance.lock")) else {
        return true;
    };
    match lock(&path, Duration::from_secs(3), raise) {
        Ok(Claim::First(file)) => {
            *HELD.lock().unwrap() = Some(file);
            true
        }
        Ok(_) => false,
        // Some network homes have no file locks. Starting matters more there.
        Err(_) => true,
    }
}

/// Launch Services brings the running copy of an application bundle forward.
#[cfg(not(windows))]
fn raise() {
    #[cfg(target_os = "macos")]
    if let Ok(exe) = std::env::current_exe()
        && let Some(bundle) = exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
    {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg(bundle)
            .status();
    }
}

#[cfg(any(not(windows), test))]
fn lock(
    path: &std::path::Path,
    patience: Duration,
    raise: impl FnOnce(),
) -> std::io::Result<Claim<std::fs::File>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    let start = std::time::Instant::now();
    let mut raise = Some(raise);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Claim::First(file)),
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
            Err(std::fs::TryLockError::WouldBlock) => {}
        }
        if let Some(raise) = raise.take() {
            raise();
        }
        // The other process may be about to exit, for example after an update.
        if start.elapsed() >= patience {
            return Ok(Claim::Running);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl Board {
    /// Shows the window whether it is covered, minimized or hidden in the tray.
    pub(super) fn bring_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.backgrounded = false;
        }
        #[cfg(windows)]
        background::win::show(window, true);
        cx.activate(true);
        window.activate_window();
        cx.notify();
    }

    #[cfg(not(windows))]
    pub(super) fn watch_instance(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// Answers later starts of Diffy for as long as this process runs.
    #[cfg(windows)]
    pub(super) fn watch_instance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Sign-out replaces the root Board, the waiting thread stays.
        static ACTIVE: std::sync::Mutex<Option<async_channel::Sender<()>>> =
            std::sync::Mutex::new(None);
        static LISTEN: std::sync::Once = std::sync::Once::new();
        let Some(instance) = HELD.get() else { return };
        let (send, recv) = async_channel::unbounded();
        *ACTIVE.lock().unwrap() = Some(send);
        LISTEN.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("diffy-instance".into())
                .spawn(move || {
                    while instance.wait_for_request() {
                        if let Some(tx) = ACTIVE.lock().unwrap().as_ref() {
                            let _ = tx.try_send(());
                        }
                    }
                });
        });
        cx.spawn_in(window, async move |this, cx| {
            while recv.recv().await.is_ok() {
                if this
                    .update_in(cx, |b, window, cx| b.bring_forward(window, cx))
                    .is_err()
                {
                    break;
                }
                instance.answer();
            }
        })
        .detach();
    }
}

#[cfg(windows)]
mod win {
    use super::{Claim, Duration};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_ABANDONED_0, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, CreateMutexW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects,
            WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, MB_ICONINFORMATION, MB_OK, MessageBoxW,
        },
    };

    struct Handle(HANDLE);
    // SAFETY: kernel handles may be used from any thread.
    unsafe impl Send for Handle {}
    unsafe impl Sync for Handle {}
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    /// The thread that claimed the mutex owns it until the process ends. Windows
    /// then hands it to a waiting process, also after a crash.
    pub(super) struct Instance {
        _owner: Handle,
        show: Handle,
        shown: Handle,
    }
    impl Instance {
        pub(super) fn wait_for_request(&self) -> bool {
            unsafe { WaitForSingleObject(self.show.0, INFINITE) == WAIT_OBJECT_0 }
        }
        pub(super) fn answer(&self) {
            unsafe { SetEvent(self.shown.0) };
        }
    }

    pub(super) fn claim(name: &str, patience: Duration) -> Claim<Instance> {
        // Local to the interactive Windows session.
        let wide =
            |kind: &str| -> Vec<u16> { format!("Local\\{name}.{kind}\0").encode_utf16().collect() };
        // SAFETY: names are null-terminated and outlive the calls, handles are owned.
        unsafe {
            // Everyone opens the events before trying the mutex, so its owner already
            // listens and a request made during its startup stays signaled.
            let show = Handle(CreateEventW(std::ptr::null(), 0, 0, wide("Show").as_ptr()));
            let shown = Handle(CreateEventW(std::ptr::null(), 0, 0, wide("Shown").as_ptr()));
            let owner = Handle(CreateMutexW(std::ptr::null(), 0, wide("Instance").as_ptr()));
            if show.0.is_null() || shown.0.is_null() || owner.0.is_null() {
                return Claim::Unreachable;
            }
            let first = |owner, show, shown| {
                Claim::First(Instance {
                    _owner: owner,
                    show,
                    shown,
                })
            };
            if matches!(
                WaitForSingleObject(owner.0, 0),
                WAIT_OBJECT_0 | WAIT_ABANDONED
            ) {
                return first(owner, show, shown);
            }
            ResetEvent(shown.0);
            // The user just started this process, so it may pass on the foreground.
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(show.0);
            // An exiting instance never answers but releases the mutex instead.
            let handles = [owner.0, shown.0];
            match WaitForMultipleObjects(2, handles.as_ptr(), 0, patience.as_millis() as u32) {
                WAIT_OBJECT_0 | WAIT_ABANDONED_0 => {
                    ResetEvent(show.0);
                    first(owner, show, shown)
                }
                _ => Claim::Running,
            }
        }
    }

    pub(super) fn explain() {
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                windows_sys::w!(
                    "Diffy is already running with other permissions. Close it before starting it again."
                ),
                windows_sys::w!("Diffy"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    #[test]
    fn a_second_start_wakes_the_first_or_takes_over_when_it_exits() {
        // The owning thread stands in for the first process.
        let name = format!("Diffy.Test.{}", std::process::id());
        let (ready, started) = std::sync::mpsc::channel();
        let (quit, leave) = std::sync::mpsc::channel::<()>();
        let owner = name.clone();
        let first = std::thread::spawn(move || {
            let Claim::First(instance) = claim(&owner, Duration::ZERO) else {
                panic!("nobody else uses this name");
            };
            ready.send(()).unwrap();
            assert!(instance.wait_for_request());
            instance.answer();
            // The next request goes unanswered, as while quitting.
            leave.recv().unwrap();
        });
        started.recv().unwrap();
        assert!(matches!(
            claim(&name, Duration::from_secs(20)),
            Claim::Running
        ));
        assert!(matches!(
            claim(&name, Duration::from_millis(30)),
            Claim::Running
        ));
        let waiting = std::thread::spawn(move || {
            matches!(claim(&name, Duration::from_secs(20)), Claim::First(_))
        });
        quit.send(()).unwrap();
        first.join().unwrap();
        assert!(waiting.join().unwrap());
    }

    #[test]
    fn simultaneous_starts_leave_one_instance() {
        let name = format!("Diffy.Test.Race.{}", std::process::id());
        let start = std::sync::Barrier::new(8);
        let done = std::sync::Barrier::new(8);
        let first = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        let claimed = claim(&name, Duration::from_millis(50));
                        // Nobody exits before everyone has tried.
                        done.wait();
                        matches!(claimed, Claim::First(_))
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .filter(|first| *first)
                .count()
        });
        assert_eq!(first, 1);
    }
}

#[test]
fn lock_file_admits_one_owner_until_it_closes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Diffy").join("instance.lock");
    let mut raised = 0;
    let Ok(Claim::First(owner)) = lock(&path, Duration::ZERO, || raised += 1) else {
        panic!("the lock is free");
    };
    assert!(matches!(
        lock(&path, Duration::ZERO, || raised += 1),
        Ok(Claim::Running)
    ));
    assert_eq!(raised, 1);
    // A start during shutdown waits for the lock instead of giving up.
    assert!(matches!(
        lock(&path, Duration::from_secs(20), || drop(owner)),
        Ok(Claim::First(_))
    ));
}
