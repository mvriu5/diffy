use super::*;
use std::io::{BufRead, BufReader};
const UNAVAILABLE: &str = "Usage limits unavailable. Check your CLI sign-in and connection.";

#[derive(Clone, Copy)]
pub struct WindowUsage {
    pub used: f64,
    pub reset: Option<jiff::Timestamp>,
}
pub type Usage = [Option<WindowUsage>; 2];

fn parse(provider: Provider, reply: &Value) -> Usage {
    let mut result = [None, None];
    match provider {
        Provider::Grok => {
            if reply["status"] == "ok"
                && reply["period"] == "weekly"
                && let Some(used) = reply["usedPercent"].as_f64().filter(|v| *v >= 0.)
            {
                result[1] = Some(WindowUsage {
                    used,
                    reset: reply["resetsAt"].as_str().and_then(|v| v.parse().ok()),
                });
            }
        }
        Provider::Codex => {
            let limits = &reply["result"]["rateLimits"];
            for w in [&limits["primary"], &limits["secondary"]] {
                let index = match w["windowDurationMins"].as_i64() {
                    Some(300) => 0,
                    Some(10080) => 1,
                    _ => continue,
                };
                if let Some(used) = w["usedPercent"].as_f64() {
                    result[index] = Some(WindowUsage {
                        used,
                        reset: w["resetsAt"]
                            .as_i64()
                            .and_then(|v| jiff::Timestamp::from_second(v).ok()),
                    });
                }
            }
        }
        Provider::Claude => {
            let limits = &reply["response"]["response"]["rate_limits"];
            for (index, key) in ["five_hour", "seven_day"].into_iter().enumerate() {
                let w = &limits[key];
                if let Some(used) = w["utilization"].as_f64() {
                    result[index] = Some(WindowUsage {
                        used,
                        reset: w["resets_at"].as_str().and_then(|v| v.parse().ok()),
                    });
                }
            }
        }
    }
    result
}

pub fn read(name: &str) -> Result<Usage, &'static str> {
    let provider = match name {
        "codex" => Provider::Codex,
        "claude" => Provider::Claude,
        "grok" => Provider::Grok,
        _ => return Err(UNAVAILABLE),
    };
    let mut cmd = provider.command()?;
    let (init, query) = match provider {
        Provider::Grok => {
            cmd.args(["usage", "--json"]);
            let (out, _) = run(cmd, None, 45, UNAVAILABLE)?;
            let reply = serde_json::from_str(&out).map_err(|_| UNAVAILABLE)?;
            let windows = parse(provider, &reply);
            return windows[1].is_some().then_some(windows).ok_or(UNAVAILABLE);
        }
        Provider::Codex => {
            cmd.arg("app-server");
            (
                json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"diffy","version":env!("CARGO_PKG_VERSION")}}}),
                json!({"id":2,"method":"account/rateLimits/read"}),
            )
        }
        Provider::Claude => {
            cmd.args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--strict-mcp-config",
                "--no-session-persistence",
                "--disable-slash-commands",
                "--tools",
                "",
            ]);
            (
                json!({"type":"control_request","request_id":"1","request":{"subtype":"initialize"}}),
                json!({"type":"control_request","request_id":"2","request":{"subtype":"get_usage"}}),
            )
        }
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| UNAVAILABLE)?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        if writeln!(input, "{init}").is_err() {
            return;
        }
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if v["id"] == 1 || v["response"]["request_id"] == "1" {
                if provider == Provider::Codex
                    && writeln!(input, "{}", json!({"method":"initialized"})).is_err()
                {
                    break;
                }
                if writeln!(input, "{query}").is_err() {
                    break;
                }
            } else if v["id"] == 2 || v["response"]["request_id"] == "2" {
                let _ = tx.send(parse(provider, &v));
                break;
            }
        }
    });
    let result = rx.recv_timeout(Duration::from_secs(30));
    let _ = child.kill();
    let _ = child.wait();
    result
        .ok()
        .filter(|windows| windows.iter().any(Option::is_some))
        .ok_or(UNAVAILABLE)
}
#[test]
fn grok_weekly_usage_preserves_fractional_percent() {
    let v = json!({"status":"ok","period":"weekly","usedPercent":0.65,"resetsAt":"2027-01-09T12:38:32Z"});
    let [short, weekly] = parse(Provider::Grok, &v);
    assert!(short.is_none());
    assert_eq!(weekly.unwrap().used, 0.65);
    assert!(weekly.unwrap().reset.is_some());
    for bad in [
        json!({"status":"error","period":"weekly","usedPercent":0}),
        json!({"status":"ok","period":"monthly","usedPercent":42}),
    ] {
        assert!(parse(Provider::Grok, &bad).iter().all(Option::is_none));
    }
}

#[test]
#[ignore = "reads the signed-in Grok CLI usage limit"]
fn live_grok_usage() {
    let [short, weekly] = read("grok").unwrap();
    assert!(short.is_none() && weekly.is_some_and(|v| v.reset.is_some()));
}

#[test]
fn maps_by_window_length_and_keeps_missing_limits_unknown() {
    let c = parse(
        Provider::Codex,
        &json!({"result":{"rateLimits":{"secondary":{"usedPercent":7,"windowDurationMins":300,"resetsAt":1800000000},"primary":{"usedPercent":42,"windowDurationMins":10080}}}}),
    );
    assert_eq!(c[0].unwrap().used, 7.);
    assert_eq!(c[1].unwrap().used, 42.);
    assert!(c[0].unwrap().reset.is_some());
    let a = parse(
        Provider::Claude,
        &json!({"response":{"response":{"rate_limits":{"seven_day":{"utilization":0,"resets_at":"2026-12-15T00:00:00Z"}}}}}),
    );
    assert!(a[0].is_none());
    assert_eq!(a[1].unwrap().used, 0.);
    assert!(a[1].unwrap().reset.is_some());
}
#[test]
#[ignore = "reads subscription limits from signed-in local CLIs"]
fn live_usage() {
    for name in ["codex", "claude"] {
        let windows = read(name).unwrap();
        assert!(
            windows
                .iter()
                .all(|w| w.is_some_and(|v| v.reset.is_some() && v.used >= 0.)),
            "{name}"
        );
    }
}
