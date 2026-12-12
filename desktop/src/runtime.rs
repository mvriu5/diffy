use crate::api::Backend;
use gpui::Window;
use std::{borrow::Cow, path::Path};
use wry::{
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, dpi::LogicalSize, http::Response,
};

#[cfg(windows)]
const ORIGIN: &str = "https://gitboard.localhost/";
#[cfg(not(windows))]
const ORIGIN: &str = "gitboard://localhost/";

fn asset(root: &Path, path: &str) -> Option<Response<Cow<'static, [u8]>>> {
    let relative = if path == "/" {
        "index.html"
    } else {
        path.strip_prefix('/')?
    };
    if relative
        .split('/')
        .any(|p| p.is_empty() || p.starts_with('.') || p.contains(['\\', ':']))
    {
        return None;
    }
    let mime = match relative.rsplit('.').next()? {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        "css" => "text/css",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        _ => return None,
    };
    let bytes = std::fs::read(root.join(relative)).ok()?;
    Response::builder().header("Content-Type",mime).header("X-Content-Type-Options","nosniff")
      .header("Content-Security-Policy","default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data: https://*.githubusercontent.com https://github.com; media-src https://*.githubusercontent.com https://github.com; base-uri 'none'; frame-src 'none'; form-action 'none'")
      .body(Cow::Owned(bytes)).ok()
}

pub fn attach(
    window: &Window,
    backend: Backend,
) -> wry::Result<(WebView, async_channel::Receiver<String>)> {
    let exe = std::env::current_exe().expect("application location");
    let base = exe.parent().expect("application directory");
    #[cfg(target_os = "macos")]
    let base = if base.ends_with("Contents/MacOS") {
        base.with_file_name("Resources")
    } else {
        base.to_owned()
    };
    let root = base.join("ui");
    let (results, replies) = async_channel::bounded(12);
    let tasks = backend.workers(results);
    let data = dirs::cache_dir().map(|dir| dir.join("Gitboard/WebView"));
    let mut context = WebContext::new(data);
    let builder = WebViewBuilder::new_with_web_context(&mut context);
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder
            .with_additional_browser_args("")
            .with_https_scheme(true)
    };
    let view = builder
        .with_bounds(bounds(window))
        .with_incognito(true)
        .with_custom_protocol("gitboard".into(), move |_, req| {
            asset(&root, req.uri().path()).unwrap_or_else(|| {
                Response::builder()
                    .status(404)
                    .body(Cow::Owned(Vec::new()))
                    .unwrap()
            })
        })
        .with_ipc_handler(move |req| {
            if req.uri().to_string().starts_with(ORIGIN)
                && let Ok(call) = serde_json::from_str(req.body())
            {
                let _ = tasks.try_send(call);
            }
        })
        .with_url(ORIGIN)
        .with_navigation_handler(|url| {
            if url.starts_with(ORIGIN) {
                return true;
            }
            external(&url);
            false
        })
        .with_new_window_req_handler(|url, _| {
            external(&url);
            NewWindowResponse::Deny
        })
        .build_as_child(window)?;
    Ok((view, replies))
}

fn external(url: &str) {
    if url.starts_with("https://") && !url.starts_with(ORIGIN) {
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
