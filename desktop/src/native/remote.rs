use super::*;
use axum::{
    Router,
    extract::ws::{Message, WebSocketUpgrade},
    routing::get,
};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305 as Cipher, XNonce,
    aead::{Aead, OsRng, rand_core::RngCore},
};
use std::{
    net::{TcpListener, UdpSocket},
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, watch};
type Key = [u8; 32];
const TTL: Duration = Duration::from_secs(120);
fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    OsRng.fill_bytes(&mut b);
    b
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for b in bytes {
        write!(s, "{b:02x}").unwrap()
    }
    s
}
fn decode(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
fn seal(key: &Key, v: &V) -> String {
    let nonce = random::<24>();
    let encrypted = Cipher::new(key.into())
        .encrypt(XNonce::from_slice(&nonce), v.to_string().as_bytes())
        .unwrap();
    hex(&nonce) + &hex(&encrypted)
}
fn unseal(key: &Key, s: &str, challenge: &str) -> Option<V> {
    let bytes = decode(s)?;
    let (nonce, data) = bytes.split_at_checked(24)?;
    let plain = Cipher::new(key.into())
        .decrypt(XNonce::from_slice(nonce), data)
        .ok()?;
    let msg: V = serde_json::from_slice(&plain).ok()?;
    (msg["challenge"] == challenge && msg["id"].is_string()).then_some(msg)
}
struct Call {
    key: Key,
    body: V,
    reply: oneshot::Sender<V>,
}
// Each request proves possession of the key against a new server challenge.
// The response binds the client's independent random request ID.
fn router(tx: async_channel::Sender<Call>, keys: watch::Receiver<Key>) -> Router {
    let slots = Arc::new(tokio::sync::Semaphore::new(8));
    Router::new().route(
        "/v1",
        get(move |ws: WebSocketUpgrade| async move {
            let slot = slots.try_acquire_owned();
            ws.max_message_size(160000)
                .max_frame_size(160000)
                .on_upgrade(move |mut socket| async move {
                    let Ok(_slot) = slot else { return };
                    let challenge = hex(&random::<24>());
                    if socket
                        .send(Message::Text(challenge.clone().into()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                    let Ok(Some(Ok(Message::Text(frame)))) =
                        tokio::time::timeout(Duration::from_secs(15), socket.recv()).await
                    else {
                        return;
                    };
                    let key = *keys.borrow();
                    let Some(body) = unseal(&key, &frame, &challenge) else {
                        return;
                    };
                    let id = text(&body, "id").to_owned();
                    // Only a read-only chat subscription may yield multiple frames.
                    // End each burst so the phone can refresh permissions and the board.
                    let stream = body["cmd"] == "chat" && body["stream"] == true;
                    for seq in 0..=10 {
                        let (reply, rx) = oneshot::channel();
                        if tx
                            .try_send(Call {
                                key,
                                body: body.clone(),
                                reply,
                            })
                            .is_err()
                        {
                            return;
                        }
                        let Ok(mut result) = rx.await else { return };
                        let more = stream && seq < 10 && result["busy"] == true;
                        if more {
                            if seq > 0 {
                                result = json!({"partial":result["partial"],"busy":true})
                            }
                            result["more"] = json!(true);
                        }
                        let frame_id = if seq == 0 {
                            id.clone()
                        } else {
                            format!("{id}.{seq}")
                        };
                        let data = seal(&key, &json!({"id":frame_id,"data":result}));
                        if socket.send(Message::Text(data.into())).await.is_err() {
                            return;
                        }
                        if !more {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(350)).await;
                    }
                    let _ = socket.send(Message::Close(None)).await;
                })
        }),
    )
}
#[derive(Default)]
pub(super) struct State {
    stop: Option<oneshot::Sender<()>>,
    keys: Option<watch::Sender<Key>>,
    invite: Option<(String, Instant)>,
    pending: Option<Key>,
    write: bool,
    error: Option<&'static str>,
    login: String,
}
fn credential(login: &str) -> Result<keyring::Entry> {
    keyring::Entry::new("Gitboard.Mobile", login).map_err(|_| "Credential store unavailable.")
}
impl Board {
    fn start_mobile(&mut self, new: bool, cx: &mut Context<Self>) -> Result<()> {
        let login = text(&self.data.viewer, "login").to_owned();
        if login.is_empty() || self.api.is_none() {
            return Err("Sign in to GitHub first.");
        }
        let key = if new {
            random()
        } else {
            credential(&login)?
                .get_secret()
                .ok()
                .and_then(|b| b.try_into().ok())
                .ok_or("No saved phone for this account. Pair a device first.")?
        };
        let udp = UdpSocket::bind("0.0.0.0:0").map_err(|_| "No network.")?;
        udp.connect("192.0.2.1:80")
            .map_err(|_| "Connect to Wi-Fi first.")?;
        let ip = udp.local_addr().map_err(|_| "No LAN address.")?.ip();
        if !matches!(ip,std::net::IpAddr::V4(v) if v.is_private()) {
            return Err("Use a private IPv4 network.");
        }
        let listener = TcpListener::bind((ip, 47831))
            .map_err(|_| "Cannot start mobile listener on port 47831.")?;
        listener
            .set_nonblocking(true)
            .map_err(|_| "Socket unavailable.")?;
        let (stop, shutdown) = oneshot::channel();
        let (keys, watch) = watch::channel(key);
        let (tx, rx) = async_channel::bounded::<Call>(8);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "Cannot start mobile runtime.")?;
        std::thread::spawn(move || {
            runtime.block_on(async move {
                let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                    return;
                };
                tokio::select! {_=shutdown=>{},_=axum::serve(listener,router(tx,watch))=>{}}
            })
        });
        self.remote = State {
            stop: Some(stop),
            keys: Some(keys.clone()),
            invite: new.then(|| (format!("gb1|{ip}|{}", hex(&key)), Instant::now())),
            login,
            ..Default::default()
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            loop {
                let call = tokio::select! {
                    v = rx.recv() => match v {
                        Ok(c) => Some(c),
                        Err(_) => break,
                    },
                    _ = executor.timer(Duration::from_secs(2)) => None,
                };
                let running = this.update(cx, |b, cx| {
                    if !b
                        .remote
                        .keys
                        .as_ref()
                        .is_some_and(|k| k.same_channel(&keys))
                    {
                        return false;
                    }
                    if b.remote
                        .invite
                        .as_ref()
                        .is_some_and(|(_, t)| t.elapsed() >= TTL)
                        || b.remote.login != text(&b.data.viewer, "login")
                        || b.api.is_none()
                    {
                        b.remote = State::default();
                        cx.notify();
                        return false;
                    }
                    if let Some(call) = call {
                        b.mobile_call(call, cx)
                    }
                    true
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }
    fn mobile_board(&self) -> V {
        let mut items = Vec::new();
        for (rows, review) in [(&self.data.reviews, true), (&self.data.assigned, false)] {
            for i in rows {
                let status = self.status_of(i);
                items.push(json!({
                "repo":repo(i),"number":number(i),"title":text(i,"title"),"url":text(i,"url"),
                "review":review,"pr":pr(i),"status":text(status,"name"),
                "color":format!("#{:06x}",editors::status_color(text(status,"color"))),
                "ci":text(&i["commits"]["nodes"][0]["commit"]["statusCheckRollup"],"state")
                }));
            }
        }
        let a = self.accent;
        json!({"items":items,"chats":self.mobile_chats(),"accent":format!("#{:06x}",a.base),"light":format!("#{:06x}",a.light),"dark":format!("#{:06x}",a.dark),"write":self.remote.write})
    }
    fn mobile_call(&mut self, Call { key, body, reply }: Call, cx: &mut Context<Self>) {
        if key != *self.remote.keys.as_ref().unwrap().borrow() {
            return;
        }
        let cmd = text(&body, "cmd");
        if self.remote.invite.is_some() {
            if cmd == "pair"
                && let Some(key) = decode(text(&body, "key")).and_then(|b| b.try_into().ok())
            {
                if self.remote.pending.is_none() {
                    self.remote.pending = Some(key);
                    cx.notify()
                }
                if self.remote.pending == Some(key) {
                    let _ = reply.send(json!({"waiting":true}));
                }
            }
            return;
        }
        let write = self.remote.write;
        let answer = match cmd {
            "board" | "refresh" => {
                if cmd == "refresh" {
                    self.manual_refresh(cx)
                }
                self.mobile_board()
            }
            "docker" if body.get("verb").is_none() || write => {
                let task = self.docker.mobile_containers(body);
                cx.background_executor()
                    .spawn(async move {
                        let _ = reply.send(task());
                    })
                    .detach();
                return;
            }
            "chat" | "send" | "commit" if cmd == "chat" || write => self
                .mobile_chat(&body, cx)
                .unwrap_or_else(|e| json!({"error":e})),
            "details" | "build" | "comment" | "create" if cmd == "details" || write => {
                let Some(item) = self
                    .data
                    .assigned
                    .iter()
                    .chain(&self.data.reviews)
                    .find(|i| text(i, "url") == text(&body, "url"))
                    .cloned()
                else {
                    let _ = reply.send(json!({"error":"Item no longer on board."}));
                    return;
                };
                if cmd == "build" && !pr(&item) {
                    self.mobile_build(&item, cx)
                        .unwrap_or_else(|e| json!({"error":e}))
                } else {
                    let api = self.api.clone().unwrap();
                    cx.background_executor()
                        .spawn(async move {
                            let result = github_request(&api, &item, &body)
                                .unwrap_or_else(|e| json!({"error":e}));
                            let _ = reply.send(result);
                        })
                        .detach();
                    return;
                }
            }
            _ => json!({"error":"Enable write access in desktop Settings → Mobile."}),
        };
        let _ = reply.send(answer);
    }
    pub(super) fn mobile_settings(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.remote;
        let mut page = col()
            .id("mobile-body")
            .overflow_y_scroll()
            .min_h_0()
            .p(px(18.))
            .gap(px(12.));
        let mut card = settings::group().child(heading("Gitboard Mobile"));
        if state.stop.is_none() {
            card = card
                .child(label(
                    "Use the same private Wi-Fi network on both devices.",
                    MUTED,
                    13.,
                ))
                .child(
                    row()
                        .gap(px(8.))
                        .child(
                            submit("Pair device", self.accent, false)
                                .id("pair")
                                .on_click(cx.listener(|b, _, _, cx| {
                                    b.remote.error = b.start_mobile(true, cx).err();
                                    cx.notify()
                                })),
                        )
                        .child(button("Resume saved phone").id("resume-phone").on_click(
                            cx.listener(|b, _, _, cx| {
                                b.remote.error = b.start_mobile(false, cx).err();
                                cx.notify()
                            }),
                        )),
                );
        } else if let Some((invite, _)) = &state.invite {
            if let Some(key) = state.pending {
                card = card
                    .child(label(
                        format!("Check this code on your phone   {}", hex(&key[..4])),
                        FG,
                        16.,
                    ))
                    .child(label(
                        "Approval replaces the previously saved device.",
                        MUTED,
                        13.,
                    ))
                    .child(
                        submit("Approve phone", self.accent, false)
                            .id("approve")
                            .on_click(cx.listener(move |b, _, _, cx| {
                                if b.remote.pending != Some(key)
                                    || !b
                                        .remote
                                        .invite
                                        .as_ref()
                                        .is_some_and(|(_, t)| t.elapsed() < TTL)
                                {
                                    return;
                                }
                                if !credential(&b.remote.login)
                                    .is_ok_and(|e| e.set_secret(&key).is_ok())
                                {
                                    b.remote.error = Some("Could not save phone credentials.");
                                } else {
                                    b.remote.keys.as_ref().unwrap().send_replace(key);
                                    b.remote.invite = None;
                                    b.remote.pending = None;
                                    b.remote.error = None;
                                }
                                cx.notify()
                            })),
                    );
            } else if let Ok(qr) = qrcode::QrCode::new(invite) {
                let data = qr
                    .render::<qrcode::render::svg::Color>()
                    .light_color(qrcode::render::svg::Color("none"))
                    .min_dimensions(224, 224)
                    .build();
                card = card
                    .child(label(
                        "Scan in Gitboard on iPhone within two minutes.",
                        MUTED,
                        13.,
                    ))
                    .child(
                        div().size(px(224.)).bg(gpui::rgb(0xffffff)).child(
                            svg()
                                .size(px(224.))
                                .text_color(gpui::rgb(0))
                                .data(data.as_bytes()),
                        ),
                    );
            }
        } else {
            let warning = "Write access allows agent runs with your desktop permissions, comments, issue creation, Git pushes and Docker controls.";
            let toggle = if state.write {
                "Disable write access"
            } else {
                "Enable write access"
            };
            card =
                card.child(label("Paired phone enabled", GREEN, 13.))
                    .child(label(warning, MUTED, 13.).whitespace_normal())
                    .child(button(toggle).id("write-access").on_click(cx.listener(
                        |b, _, _, cx| {
                            b.remote.write = !b.remote.write;
                            cx.notify()
                        },
                    )));
        }
        if state.stop.is_some() {
            card = card.child(
                button("Stop mobile access")
                    .id("stop-phone")
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.remote = State::default();
                        cx.notify()
                    })),
            )
        }
        page = page
            .child(card)
            .child(
                button("Forget saved phone")
                    .id("forget-phone")
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.remote = State::default();
                        if !credential(text(&b.data.viewer, "login")).is_ok_and(|e| {
                            matches!(e.delete_credential(), Ok(()) | Err(keyring::Error::NoEntry))
                        }) {
                            b.remote.error = Some("Could not delete saved credentials.")
                        }
                        cx.notify()
                    })),
            );
        if let Some(e) = state.error {
            page = page.child(error_notice(e))
        }
        col().min_h_0().flex_1().child(page)
    }
}
fn github_request(api: &api::Backend, item: &V, body: &V) -> Result<V> {
    let base = format!("/repos/{}", repo(item));
    let issue = format!("{base}/issues/{}", number(item));
    let message = text(body, "message").trim();
    match text(body, "cmd") {
        "details" => {
            let info = api.json(&issue, None)?;
            let files = if pr(item) {
                api.json(
                    &format!("{base}/pulls/{}/files?per_page=100", number(item)),
                    None,
                )?
            } else {
                json!([])
            };
            let comments = api.json(&format!("{issue}/comments"), None)?;
            Ok(json!({"body":info["body"],"files":files,"comments":comments}))
        }
        "comment" if !message.is_empty() => api
            .json(&format!("{issue}/comments"), Some(json!({"body":message})))
            .map(|_| json!({"ok":true})),
        "create" if !message.is_empty() => api
            .json(
                &format!("{base}/issues"),
                Some(json!({"title":message,"body":text(body,"description")})),
            )
            .map(|i| json!({"created":i["html_url"]})),
        _ => Err("Invalid action."),
    }
}
#[test]
fn encrypted_frames_bind_challenge_and_key() {
    let key = random();
    let packet = seal(&key, &json!({"challenge":"fresh","id":"a","cmd":"board"}));
    assert_eq!(unseal(&key, &packet, "fresh").unwrap()["cmd"], "board");
    assert!(unseal(&key, &packet, "old").is_none());
    assert!(unseal(&random(), &packet, "fresh").is_none());
    assert!(unseal(&key, "00", "fresh").is_none());
}
#[tokio::test]
#[ignore = "requires Node 24 and npm ci in mobile"]
async fn mobile_interop() {
    let (tx, rx) = async_channel::bounded::<Call>(1);
    let (_keys, watch) = watch::channel([1; 32]);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, router(tx, watch)).await.unwrap() });
    let client = tokio::task::spawn_blocking(move || {
        std::process::Command::new("node")
            .current_dir("../mobile")
            .args(["interop.mjs", &port.to_string()])
            .status()
            .unwrap()
    });
    let call = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(call.body["cmd"], "board");
    call.reply.send(json!({"title":"Grüße 🐈"})).unwrap();
    assert!(client.await.unwrap().success());
}
