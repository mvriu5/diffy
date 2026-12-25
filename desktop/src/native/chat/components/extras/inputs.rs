use super::*;
pub(in crate::chat::components) fn hex(s: &str) -> Option<u32> {
    (s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|v| v.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(&s[1..], 16).ok())
        .flatten()
}
fn channels(v: u32) -> [u32; 3] {
    [v >> 16, (v >> 8) & 255, v & 255]
}
fn luminance(v: u32) -> f64 {
    let [r, g, b] = channels(v).map(|n| {
        let x = n as f64 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
pub(in crate::chat::components) fn palette(
    colors: &[String],
    b: &Board,
    key: &str,
    cx: &mut Context<Board>,
) -> Div {
    let mut out = stack();
    for (i, c) in colors.iter().enumerate() {
        let v = hex(c).unwrap();
        let [r, g, blue] = channels(v);
        let l = luminance(v) + 0.05;
        let k = format!("{key}-{i}");
        out = out.child(
            line()
                .flex_wrap()
                .child(div().size(px(32.)).rounded(px(7.)).bg(rgb(v)))
                .child(title(c.clone()))
                .child(caption(format!("rgb({r}, {g}, {blue})")))
                .child(caption(format!(
                    "{:.2}:1 on white · {:.2}:1 on black",
                    1.05 / l,
                    l / 0.05
                )))
                .child(b.copy_button(k.clone(), c.clone(), element_id(&k), cx)),
        )
    }
    out
}
#[derive(Deserialize)]
pub(in crate::chat::components) struct Package {
    name: String,
    version: String,
    manager: String,
    license: String,
    description: String,
}
impl Package {
    pub(in crate::chat::components) fn valid(&self) -> bool {
        matches!(self.manager.as_str(), "cargo" | "npm" | "pip")
            && [&self.name, &self.version, &self.license, &self.description]
                .iter()
                .all(|v| named(v))
            && !self.name.starts_with('-')
            && self
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.@/".contains(&c))
            && self
                .version
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
    }
    pub(in crate::chat::components) fn render(&self, key: &str, cx: &mut Context<Board>) -> Div {
        let desc = format!("{} {} · {}", self.name, self.version, self.manager);
        tile()
            .child(
                line()
                    .child(title(desc.clone()))
                    .child(badge(self.license.clone(), GREEN)),
            )
            .child(caption(self.description.clone()))
            .child(line().child(draft(
                key,
                "Draft install request",
                format!("Check the package source and install {desc} in this project."),
                cx,
            )))
    }
}
#[derive(Deserialize)]
pub(in crate::chat::components) struct Form {
    fields: Vec<FormField>,
}
#[derive(Deserialize)]
struct FormField {
    label: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    options: Vec<String>,
}
impl Form {
    pub(in crate::chat::components) fn valid(&self) -> bool {
        (1..=12).contains(&self.fields.len())
            && self.fields.iter().all(|f| {
                named(&f.label) && f.options.len() <= 12 && f.options.iter().all(|s| named(s))
            })
    }
    pub(in crate::chat::components) fn render(
        &self,
        b: &Board,
        key: &str,
        cx: &mut Context<Board>,
    ) -> Div {
        let mut out = tile();
        let mut answers = Vec::new();
        let mut valid = true;
        for (i, f) in self.fields.iter().enumerate() {
            let k = format!("{key}-field-{i}");
            let v = get(b, &k, "");
            let name = format!("{}{}", f.label, if f.required { " *" } else { "" });
            if f.options.is_empty() {
                out = out.child(input(b, &k, "", &name, cx))
            } else {
                let menu = format!("{key}-dropdown");
                let opened = get(b, &menu, "") == k;
                let summary = format!("{}  ▾", if v.is_empty() { "Choose" } else { &v });
                out = out.child(line().flex_wrap().child(caption(name)).child(option(
                    &menu,
                    &i.to_string(),
                    &summary,
                    if opened { String::new() } else { k.clone() },
                    opened,
                    cx,
                )));
                if opened {
                    let mut list = stack()
                        .id(element_id(&format!("{k}-list")))
                        .max_h(px(150.))
                        .overflow_y_scroll();
                    for (j, opt) in f.options.iter().enumerate() {
                        let choice = if v == *opt {
                            String::new()
                        } else {
                            opt.clone()
                        };
                        let (field, dropdown) = (k.clone(), menu.clone());
                        list = list.child(
                            ghost()
                                .id(element_id(&format!("{k}-{j}")))
                                .child(
                                    label(opt.clone(), if v == *opt { GREEN } else { FG }, 12.)
                                        .truncate(),
                                )
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    set(b, &field, choice.clone());
                                    set(b, &dropdown, String::new());
                                    cx.notify()
                                })),
                        )
                    }
                    out = out.child(list)
                }
            }
            valid &= (!f.required || !v.trim().is_empty())
                && (v.is_empty() || f.options.is_empty() || f.options.contains(&v));
            if !v.trim().is_empty() {
                answers.push(format!("{}: {}", f.label, v))
            }
        }
        if valid && !answers.is_empty() {
            out.child(line().child(draft(key, "Draft answers", answers.join("\n"), cx)))
        } else {
            out.child(caption("Fill in the required fields (*) to draft a reply."))
        }
    }
}
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];
#[derive(Deserialize)]
pub(in crate::chat::components) struct Api {
    url: String,
    method: String,
    #[serde(default)]
    body: String,
}
fn request(method: String, url: String, body: String) -> Result<String> {
    use std::io::Read;
    let client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|_| "HTTP client unavailable.")?;
    let mut req = client.request(method.parse().map_err(|_| "Invalid method.")?, url);
    if !body.is_empty() {
        req = req.header("content-type", "application/json").body(body)
    }
    let res = req
        .send()
        .map_err(|_| "Request failed. Check the endpoint and timeout.")?;
    let status = res.status();
    let mut bytes = Vec::new();
    res.take(32769)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read response.")?;
    let suffix = if bytes.len() > 32768 {
        "\n… truncated"
    } else {
        ""
    };
    bytes.truncate(32768);
    let text = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| String::from_utf8_lossy(&bytes).into_owned());
    Ok(format!("{status}\n{text}{suffix}"))
}
#[test]
fn api_displays_local_responses_without_following_redirects() {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/test", server.local_addr().unwrap());
    let listener = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut data = [0u8; 4096];
        let count = stream.read(&mut data).unwrap();
        assert!(data[..count].starts_with(b"GET /test "));
        stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
    });
    let result = request("GET".into(), url, String::new()).unwrap();
    assert!(result.starts_with("302") && result.ends_with("ok"));
    listener.join().unwrap();
}
impl Api {
    pub(in crate::chat::components) fn valid(&self) -> bool {
        METHODS.contains(&self.method.as_str())
            && browser::http_url(&self.url).is_some()
            && self.body.len() <= 16384
    }
    pub(in crate::chat::components) fn render(
        &self,
        b: &Board,
        key: &str,
        cx: &mut Context<Board>,
    ) -> Div {
        let method = get(b, key, &self.method);
        let urlkey = format!("{key}-url");
        let bodykey = format!("{key}-body");
        let response = format!("{key}-response");
        let mut r = line().flex_wrap();
        for m in METHODS {
            r = r.child(option(key, m, m, m.into(), method == m, cx))
        }
        let mut out = tile()
            .child(r)
            .child(input(b, &urlkey, &self.url, "URL", cx));
        let url = get(b, &urlkey, &self.url);
        let body = if method == "GET" {
            String::new()
        } else {
            out = out.child(input(b, &bodykey, &self.body, "JSON", cx));
            get(b, &bodykey, &self.body)
        };
        let result = get(b, &response, "");
        if !result.is_empty() {
            out = out.child(
                div()
                    .id(element_id(&format!("{key}-output")))
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .child(caption(result.clone()).font_family("Geist Mono")),
            )
        }
        let Some(url) = browser::http_url(&url) else {
            return out.child(caption(
                "Enter an HTTP(S) URL without embedded credentials.",
            ));
        };
        if result == "Sending…" {
            return out;
        }
        let id = b.conversation().id;
        out.child(caption(format!("{method} {url}\n{body}"))).child(
            line().child(
                button(format!("Send {method}"))
                    .id(element_id(key))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        set(b, &response, "Sending…".into());
                        cx.notify();
                        let (m, u, data, k) =
                            (method.clone(), url.clone(), body.clone(), response.clone());
                        let task = cx.background_spawn(async move {
                            request(m, u, data).unwrap_or_else(String::from)
                        });
                        cx.spawn(async move |this, cx| {
                            let result = task.await;
                            let _ = this.update(cx, |b, cx| {
                                if let Some(t) = b.chat.get_mut(id) {
                                    t.tools.values.insert(k, result);
                                    cx.notify()
                                }
                            });
                        })
                        .detach()
                    })),
            ),
        )
    }
}

#[derive(Deserialize)]
pub(in crate::chat::components) struct Controls {
    color: String,
    radius: u8,
    spacing: u8,
    dark: bool,
}
struct Slide(String);
impl Render for Slide {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
fn slider(key: String, name: &str, v: u8, cx: &mut Context<Board>) -> Div {
    let k = key.clone();
    let mut track = row()
        .id(element_id(&key))
        .flex_1()
        .cursor_pointer()
        .on_drag(Slide(key.clone()), |d, _, _, cx| {
            cx.new(|_| Slide(d.0.clone()))
        })
        .on_drag_move(
            cx.listener(move |b, e: &gpui::DragMoveEvent<Slide>, _, cx| {
                if e.drag(cx).0 != k {
                    return;
                }
                let x = f32::from(e.event.position.x - e.bounds.origin.x)
                    / f32::from(e.bounds.size.width).max(1.);
                set(b, &k, ((x.clamp(0., 1.) * 32.).round() as u8).to_string());
                cx.notify()
            }),
        );
    for i in 0..=32u8 {
        let k = key.clone();
        track = track.child(
            div()
                .id(element_id(&format!("{k}-{i}")))
                .flex_1()
                .py(px(7.))
                .child(
                    div()
                        .h(px(if i == v { 12. } else { 4. }))
                        .bg(rgb(if i <= v { GREEN } else { CONTROL_LINE })),
                )
                .on_click(cx.listener(move |b, _, _, cx| {
                    set(b, &k, i.to_string());
                    cx.notify()
                })),
        )
    }
    line()
        .child(caption(name.to_owned()).w(px(68.)))
        .child(track)
        .child(caption(format!("{v} px")).w(px(40.)))
}
#[cfg(windows)]
impl Board {
    pub(crate) fn refresh_card_style(&self, changed: &str) {
        let t = self.conversation();
        let Some(key) = &t.tools.preview_key else {
            return;
        };
        if !changed.starts_with(key) {
            return;
        }
        let color = get(self, &format!("{key}-color"), "");
        if hex(&color).is_none() {
            return;
        }
        let radius = get(self, &format!("{key}-radius"), "")
            .parse::<u8>()
            .unwrap_or(0)
            .min(32);
        let space = get(self, &format!("{key}-spacing"), "")
            .parse::<u8>()
            .unwrap_or(0)
            .min(32);
        let dark = get(self, &format!("{key}-dark"), "") == "true";
        self.browsers
            .style_preview(t.id, &style(&color, radius, space, dark));
    }
}
fn style(color: &str, radius: u8, space: u8, dark: bool) -> String {
    let scheme = if dark { "dark" } else { "light" };
    format!(
        ":root{{--accent:{color}!important;--radius:{radius}px!important;--spacing:{space}px!important;color-scheme:{scheme}!important;accent-color:{color}!important}} button,input,select{{border-radius:{radius}px!important;padding:{space}px!important}}button{{background-color:{color}!important}}"
    )
}
impl Controls {
    pub(in crate::chat::components) fn valid(&self) -> bool {
        hex(&self.color).is_some() && self.radius <= 32 && self.spacing <= 32
    }
    pub(in crate::chat::components) fn render(
        &self,
        b: &Board,
        key: &str,
        cx: &mut Context<Board>,
    ) -> Div {
        let c = format!("{key}-color");
        let r = format!("{key}-radius");
        let s = format!("{key}-spacing");
        let d = format!("{key}-dark");
        let color = get(b, &c, &self.color);
        let dark = get(b, &d, &self.dark.to_string()) == "true";
        let radius = get(b, &r, "").parse::<u8>().unwrap_or(self.radius).min(32);
        let space = get(b, &s, "").parse::<u8>().unwrap_or(self.spacing).min(32);
        let mut colors = line().flex_wrap();
        for (i, v) in [
            self.color.as_str(),
            "#8468FF",
            "#39BD90",
            "#338AFF",
            "#F98C48",
        ]
        .into_iter()
        .enumerate()
        {
            let k = c.clone();
            let value = v.to_string();
            colors = colors.child(
                div()
                    .id(element_id(&format!("{key}-swatch-{i}")))
                    .size(px(24.))
                    .rounded_full()
                    .bg(rgb(hex(v).unwrap()))
                    .border_2()
                    .border_color(rgb(if v == color { FG } else { SURFACE }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |b, _, _, cx| {
                        set(b, &k, value.clone());
                        cx.notify()
                    })),
            )
        }
        let mut out = tile()
            .child(colors.child(option(
                &d,
                "toggle",
                if dark { "Dark · On" } else { "Dark · Off" },
                (!dark).to_string(),
                dark,
                cx,
            )))
            .child(input(b, &c, &self.color, "Accent", cx))
            .child(slider(r.clone(), "Radius", radius, cx))
            .child(slider(s.clone(), "Spacing", space, cx));
        let Some(v) = hex(&color) else {
            return out.child(caption("Use #RRGGBB."));
        };
        let css = style(&color, radius, space, dark);
        out = out.child(
            line()
                .p(px(12.))
                .rounded(px(8.))
                .bg(rgb(if dark { 0x191b21 } else { 0xf4f5fa }))
                .child(label("Preview", if dark { 0xffffff } else { 0x191b21 }, 13.).flex_1())
                .child(
                    label(
                        "Continue",
                        if luminance(v) > 0.179 { 0 } else { 0xffffff },
                        13.,
                    )
                    .bg(rgb(v))
                    .rounded(px(radius as f32))
                    .p(px(space as f32)),
                ),
        );
        let mut actions = line().flex_wrap();
        #[cfg(windows)]
        if b.conversation()
            .inspector
            .url
            .as_ref()
            .and_then(|u| reqwest::Url::parse(u).ok())
            .is_some_and(|u| matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        {
            actions = actions.child(
                button(
                    if b.conversation().tools.preview_key.as_deref() == Some(key) {
                        "Live preview on"
                    } else {
                        "Preview on page"
                    },
                )
                .id(element_id(&format!("{key}-preview")))
                .on_click(cx.listener({
                    let style = css.clone();
                    let prefix = key.to_owned();
                    let initial = [
                        (c.clone(), color.clone()),
                        (r.clone(), radius.to_string()),
                        (s.clone(), space.to_string()),
                        (d.clone(), dark.to_string()),
                    ];
                    move |b, _, _, cx| {
                        if !b.browsers.style_preview(b.conversation().id, &style) {
                            b.chat_mut().notice = "Open the local preview first.".into()
                        } else {
                            let state = &mut b.chat_mut().tools;
                            state.preview_key = Some(prefix.clone());
                            state.values.extend(initial.clone());
                        }
                        cx.notify()
                    }
                })),
            )
        }
        actions = actions.child(
            button("Reset")
                .id(element_id(&format!("{key}-reset")))
                .on_click(cx.listener(move |b, _, _, cx| {
                    #[cfg(windows)]
                    if b.conversation()
                        .tools
                        .preview_key
                        .as_ref()
                        .is_some_and(|v| c == format!("{v}-color"))
                    {
                        b.browsers.style_preview(b.conversation().id, "");
                        b.chat_mut().tools.preview_key = None;
                    }
                    let state = &mut b.chat_mut().tools;
                    for k in [&c, &r, &s, &d] {
                        state.values.remove(k);
                        if state.editing == *k {
                            state.editing.clear();
                            state.input.clear()
                        }
                    }
                    cx.notify()
                })),
        );
        out.child(actions.child(draft(
            key,
            "Draft changes",
            format!("Apply these appearance settings to the project:\n{css}"),
            cx,
        )))
    }
}
