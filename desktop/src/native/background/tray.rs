use super::*;
use tray_icon::{
    Icon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

impl Board {
    pub(crate) fn keep_in_tray(&self) -> bool {
        self.tray.is_some() && self.preferences.close_to_tray
    }
    pub(crate) fn install_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        let Ok(image) = image::load_from_memory(include_bytes!("../../../icon.png")) else {
            return;
        };
        let pixels = image.thumbnail(32, 32).into_rgba8();
        let (w, h) = pixels.dimensions();
        let Ok(icon) = Icon::from_rgba(pixels.into_raw(), w, h) else {
            return;
        };
        let menu = Menu::new();
        for (id, title) in [
            ("show", "Open Diffy"),
            ("refresh", "Refresh"),
            ("quit", "Quit Diffy"),
        ] {
            if menu
                .append(&MenuItem::with_id(id, title, true, None))
                .is_err()
            {
                return;
            }
        }
        let Ok(tray) = TrayIconBuilder::new()
            .with_tooltip("Diffy")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .build()
        else {
            return;
        };
        self.tray = Some(tray);
        let (send, recv) = async_channel::unbounded();
        // Muda accepts one process-wide handler. Sign-out replaces the root Board.
        static ACTIVE: std::sync::Mutex<Option<async_channel::Sender<String>>> =
            std::sync::Mutex::new(None);
        *ACTIVE.lock().unwrap() = Some(send);
        MenuEvent::set_event_handler(Some(|event: MenuEvent| {
            if let Some(tx) = ACTIVE.lock().unwrap().as_ref() {
                let _ = tx.try_send(event.id.0);
            }
        }));
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(action) = recv.recv().await {
                let result = this.update_in(cx, |b, window, cx| {
                    match action.as_str() {
                        "refresh" => {
                            b.manual_refresh(cx);
                            return;
                        }
                        "quit" if b.ready_to_exit() => {
                            #[cfg(windows)]
                            pip::taskbar::clear(window);
                            cx.quit();
                            return;
                        }
                        "show" | "quit" => {}
                        _ => return,
                    }
                    b.backgrounded = false;
                    #[cfg(windows)]
                    win::show(window, true);
                    cx.activate(true);
                    window.activate_window();
                    cx.notify();
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}
