use gpui::Window;
use std::{
    net::{Ipv4Addr, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    time::Duration,
};
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, dpi::LogicalSize};

pub struct Runtime {
    child: Child,
    origin: String,
    key: String,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Runtime {
    pub fn start(token: String) -> Result<Self, &'static str> {
        let exe = std::env::current_exe().map_err(|_| "Das App-Verzeichnis fehlt.")?;
        let base = exe.parent().ok_or("Das App-Verzeichnis fehlt.")?;
        #[cfg(target_os = "macos")]
        let base = if base.ends_with("Contents/MacOS") {
            base.with_file_name("Resources")
        } else {
            base.to_owned()
        };
        let dir = base.join("runtime");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|_| "Kein lokaler Port verfügbar.")?;
        let addr = listener.local_addr().map_err(|_| "Lokale Adresse fehlt.")?;
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|_| "Fensterschlüssel konnte nicht erstellt werden.")?;
        let key = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut command = Command::new(dir.join(if cfg!(windows) { "node.exe" } else { "node" }));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        drop(listener);
        let child = command
            .current_dir(dir)
            .arg("start.cjs")
            .env("PORT", addr.port().to_string())
            .env("GITBOARD_WINDOW_KEY", &key)
            .env("GITBOARD_WINDOW_TOKEN", token)
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|_| "Die gebündelte Oberfläche fehlt oder konnte nicht gestartet werden.")?;
        let mut server = Self {
            child,
            origin: format!("http://{addr}"),
            key,
        };
        for _ in 0..150 {
            if server.child.try_wait().ok().flatten().is_some() {
                break;
            }
            if TcpStream::connect_timeout(&addr, Duration::from_millis(75)).is_ok() {
                return Ok(server);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("Der lokale Gitboard-Dienst ist nicht erreichbar.")
    }

    pub fn attach(&self, window: &Window) -> wry::Result<WebView> {
        let mut headers = wry::http::HeaderMap::new();
        headers.insert("x-gitboard-window", self.key.parse().expect("hex key"));
        let prefix = format!("{}/", self.origin);
        let data = std::env::var_os("LOCALAPPDATA")
            .map(|dir| std::path::PathBuf::from(dir).join("Gitboard/WebView"));
        let mut context = WebContext::new(data);
        let builder = WebViewBuilder::new_with_web_context(&mut context);
        #[cfg(windows)]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            builder.with_additional_browser_args("")
        };
        builder
            .with_bounds(bounds(window))
            .with_incognito(true)
            .with_url_and_headers(format!("{}/auth/desktop", self.origin), headers)
            .with_navigation_handler(move |url| {
                if url.starts_with(&prefix) {
                    return true;
                }
                external(&url);
                false
            })
            .with_new_window_req_handler(|url, _| {
                external(&url);
                NewWindowResponse::Deny
            })
            .build_as_child(window)
    }
}

fn external(url: &str) {
    if url.starts_with("https://") {
        let _ = open::that_detached(url);
    }
}

pub fn bounds(window: &Window) -> Rect {
    let size = window.viewport_size();
    Rect {
        size: LogicalSize::new(f32::from(size.width), f32::from(size.height)).into(),
        ..Rect::default()
    }
}
