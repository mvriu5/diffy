//! Windows toasts and macOS notifications while another window is in front.
use super::*;
use std::time::Duration;

/// Events that arrive together are posted together.
const BURST: Duration = Duration::from_millis(1500);
/// More events than this at once are summarized by kind.
const SEPARATE: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Destination {
    /// A GitHub page and the notification thread to mark as read.
    Item {
        url: String,
        thread: String,
    },
    Run {
        repo: String,
        title: String,
    },
    Chat(u64),
    Inbox,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Decision,
    Reply,
    GitHub,
}
pub(super) struct Alert {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    pub to: Destination,
}
#[derive(Debug, PartialEq)]
struct Post {
    tag: String,
    title: String,
    body: String,
}

/// Titles come from GitHub and agents. The platform escapes them as text nodes;
/// control characters are not valid there and long text is cut off anyway.
fn clean(raw: &str, limit: usize) -> String {
    let words = raw
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if words.chars().count() <= limit {
        return words;
    }
    let mut short: String = words.chars().take(limit - 1).collect();
    short.truncate(short.trim_end().len());
    short + "…"
}

#[derive(Default)]
pub(super) struct State {
    sender: Option<async_channel::Sender<Alert>>,
    /// What a click on each posted notification opens.
    posted: Vec<(String, Destination)>,
}
impl State {
    pub(super) fn forget(&mut self) {
        self.posted.clear();
    }
    fn target(&self, tag: &str) -> Option<Destination> {
        let (_, to) = self.posted.iter().find(|(t, _)| t == tag)?;
        Some(to.clone())
    }
    fn post(&mut self, title: &str, body: &str, to: Destination) -> Post {
        // The same tag replaces the older notification about the same thing.
        let tag = match &to {
            Destination::Item { url, .. } => format!("item:{url}"),
            Destination::Run { repo, title } => format!("run:{repo}:{title}"),
            Destination::Chat(id) => format!("chat:{id}"),
            Destination::Inbox => "inbox".into(),
        };
        self.posted.retain(|(t, _)| *t != tag);
        self.posted.push((tag.clone(), to));
        if self.posted.len() > 200 {
            self.posted.remove(0);
        }
        Post {
            tag,
            title: clean(title, 100),
            body: body.to_owned(),
        }
    }
    fn collapse(&mut self, alerts: Vec<Alert>) -> Vec<Post> {
        let many = alerts.len() > SEPARATE;
        let mut posts = Vec::new();
        for kind in [Kind::GitHub, Kind::Reply, Kind::Decision] {
            let group: Vec<_> = alerts.iter().filter(|a| a.kind == kind).collect();
            if !many || group.len() < 2 {
                for a in group {
                    posts.push(self.post(&a.title, &clean(&a.body, 200), a.to.clone()));
                }
                continue;
            }
            let n = group.len();
            let title = match kind {
                Kind::GitHub => format!("{n} GitHub updates"),
                Kind::Reply => format!("{n} chat responses complete"),
                Kind::Decision => format!("{n} agents need a decision"),
            };
            let mut lines: Vec<_> = group.iter().take(2).map(|a| clean(&a.body, 70)).collect();
            if n > lines.len() {
                lines.push(format!("and {} more", n - lines.len()));
            }
            let to = match kind {
                Kind::GitHub => Destination::Inbox,
                _ => group[0].to.clone(),
            };
            posts.push(self.post(&title, &lines.join("\n"), to));
        }
        posts
    }
}

/// GitHub names a failed run only by its title, such as "CI workflow run failed for main branch".
fn failed_run(runs: &[V], repo: &str, title: &str) -> Option<u64> {
    let (name, rest) = title.split_once(" workflow run")?;
    runs.iter()
        .filter(|r| {
            text(&r["repository"], "full_name").eq_ignore_ascii_case(repo)
                && text(r, "name") == name
                && matches!(
                    text(r, "conclusion"),
                    "failure" | "timed_out" | "startup_failure"
                )
        })
        .max_by_key(|&r| {
            let branch = text(r, "head_branch");
            (
                !branch.is_empty() && rest.contains(&format!("for {branch} branch")),
                text(r, "updated_at"),
            )
        })?["id"]
        .as_u64()
}

impl Board {
    pub(super) fn notify_desktop(&self, alert: Alert) {
        if self.preferences.desktop_notifications
            && let Some(sender) = &self.toasts.sender
        {
            let _ = sender.try_send(alert);
        }
    }

    pub(super) fn notify_chat(&self, id: u64, kind: Kind) {
        self.notify_desktop(Alert {
            kind,
            title: match kind {
                Kind::Decision => "Agent needs a decision",
                _ => "Chat response complete",
            }
            .into(),
            body: self.chat.digest_title(id).unwrap_or_default(),
            to: Destination::Chat(id),
        });
    }

    pub(super) fn watch_toasts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        let (send, recv) = async_channel::unbounded();
        self.toasts.sender = Some(send);
        let owner = cx.weak_entity();
        let handle = window.window_handle();
        // Sign-out replaces the root Board and with it this handler.
        cx.on_system_notification_response(move |response, cx| {
            let owner = owner.clone();
            let _ = handle.update(cx, move |_, window, cx| {
                let _ = owner.update(cx, |b, cx| b.open_toast(&response.tag, window, cx));
            });
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(first) = recv.recv().await {
                cx.background_executor().timer(BURST).await;
                let mut alerts = vec![first];
                while let Ok(next) = recv.try_recv() {
                    alerts.push(next);
                }
                let result = this.update_in(cx, |b, window, cx| {
                    // Checked now, so returning to Diffy in the meantime is enough.
                    if window.is_window_active() || !b.preferences.desktop_notifications {
                        return;
                    }
                    for post in b.toasts.collapse(alerts) {
                        cx.show_system_notification(gpui::SystemNotification {
                            tag: post.tag.into(),
                            title: post.title.into(),
                            body: post.body.into(),
                            actions: vec![],
                        });
                    }
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn open_toast(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.bring_forward(window, cx);
        let Some(to) = self.toasts.target(tag) else {
            return;
        };
        if self.api.is_none() {
            return;
        }
        // Do not throw away an issue draft or another open dialog.
        let mode = if matches!(self.panel.as_str(), "" | "settings" | "palette" | "help") {
            self.panel.clear();
            TabMode::Foreground
        } else {
            TabMode::Background
        };
        match to {
            Destination::Item { url, thread } => {
                self.open_target(&url, mode, cx);
                self.read_notification(thread, cx);
            }
            Destination::Chat(id) => self.open_chat(id, mode, cx),
            Destination::Run { repo, title } if mode == TabMode::Foreground => {
                self.visit_section(2, cx);
                self.reveal_run(repo, title, cx);
            }
            Destination::Inbox if mode == TabMode::Foreground => self.open_notifications(cx),
            _ => {}
        }
    }

    /// Expands the run as soon as the list that was just requested contains it.
    fn reveal_run(&mut self, repo: String, title: String, cx: &mut Context<Self>) {
        let api = self.api.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            for _ in 0..60 {
                let waiting = this.update(cx, |b, cx| {
                    let same = match (&b.api, &api) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    };
                    if !same || b.tab != 2 || b.tabs.current().is_some() {
                        return false;
                    }
                    let Some(id) = failed_run(&b.runs, &repo, &title) else {
                        return true;
                    };
                    if b.jobs.run != Some(id) {
                        b.toggle_run(id, cx);
                    }
                    false
                });
                if !matches!(waiting, Ok(true)) {
                    break;
                }
                executor.timer(Duration::from_millis(250)).await;
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(kind: Kind, n: u64) -> Alert {
        Alert {
            kind,
            title: format!("Title {n}"),
            body: format!("Body {n}"),
            to: if kind == Kind::GitHub {
                Destination::Item {
                    url: format!("https://github.com/a/b/pull/{n}"),
                    thread: n.to_string(),
                }
            } else {
                Destination::Chat(n)
            },
        }
    }

    #[test]
    fn bursts_become_one_summary_per_kind() {
        let mut state = State::default();
        let few = state.collapse((0..3).map(|n| alert(Kind::GitHub, n)).collect());
        assert_eq!(few.len(), 3);
        assert_eq!(state.target(&few[1].tag), Some(alert(Kind::GitHub, 1).to));

        let mut burst: Vec<_> = (0..5).map(|n| alert(Kind::GitHub, n)).collect();
        burst.push(alert(Kind::Decision, 7));
        let posts = state.collapse(burst);
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].title, "5 GitHub updates");
        assert_eq!(posts[0].body, "Body 0\nBody 1\nand 3 more");
        assert_eq!(state.target(&posts[0].tag), Some(Destination::Inbox));
        assert_eq!(posts[1].title, "Title 7");
        assert_eq!(state.target(&posts[1].tag), Some(Destination::Chat(7)));
        state.forget();
        assert_eq!(state.target(&posts[1].tag), None);
    }

    #[test]
    fn text_is_one_short_printable_line() {
        assert_eq!(clean(" a\u{0}\u{1b}b\r\n\tc ", 20), "a b c");
        // Markup stays text. The platform escapes it.
        assert_eq!(clean("<b>&amp;", 20), "<b>&amp;");
        assert_eq!(clean(&"ü".repeat(30), 10), "ü".repeat(9) + "…");
    }

    #[test]
    fn only_wanted_events_are_sent() {
        let (send, recv) = async_channel::unbounded();
        let mut b = Board::default();
        b.toasts.sender = Some(send);
        let mut feed = json!([
            {"id":"1","updated_at":"a","reason":"mention","repository":{"full_name":"o/r"},"subject":{"type":"Issue","title":"One","url":"https://api.github.com/repos/o/r/issues/1"}},
            {"id":"2","updated_at":"a","reason":"ci_activity","repository":{"full_name":"o/r","html_url":"https://github.com/o/r"},"subject":{"type":"CheckSuite","title":"CI workflow run failed for main branch"}},
        ]);
        b.update_unread(&feed);
        // What was unread before Diffy started is not news.
        assert!(recv.try_recv().is_err());
        for n in feed.as_array_mut().unwrap() {
            n["updated_at"] = json!("b");
        }
        b.preferences.muted.insert("mention".into());
        b.update_unread(&feed);
        let sent = recv.try_recv().unwrap();
        assert_eq!(sent.title, "Pipeline failed · o/r");
        assert_eq!(
            sent.to,
            Destination::Run {
                repo: "o/r".into(),
                title: "CI workflow run failed for main branch".into()
            }
        );
        assert!(recv.try_recv().is_err());
        b.preferences.muted.clear();
        b.preferences.desktop_notifications = false;
        feed[0]["updated_at"] = json!("c");
        b.update_unread(&feed);
        assert!(recv.try_recv().is_err());
        b.preferences.desktop_notifications = true;
        feed[0]["updated_at"] = json!("d");
        b.update_unread(&feed);
        let sent = recv.try_recv().unwrap();
        assert_eq!(sent.title, "Mentioned · o/r");
        assert_eq!(sent.body, "One");
        assert!(
            matches!(sent.to, Destination::Item { url, thread } if url == "https://github.com/o/r/issues/1" && thread == "1")
        );
    }

    #[test]
    fn failed_runs_match_repository_name_and_branch() {
        let run = |id: u64, repo: &str, branch: &str, end: &str, at: &str| json!({"id":id,"name":"CI","head_branch":branch,"conclusion":end,"updated_at":at,"repository":{"full_name":repo}});
        let runs = [
            run(1, "o/r", "main", "failure", "1"),
            run(2, "o/r", "main", "failure", "2"),
            run(3, "o/r", "main", "success", "3"),
            run(4, "o/r", "dev", "failure", "4"),
            run(5, "o/x", "main", "failure", "5"),
        ];
        let title = "CI workflow run failed for main branch";
        assert_eq!(failed_run(&runs, "O/r", title), Some(2));
        assert_eq!(failed_run(&runs, "o/none", title), None);
        assert_eq!(failed_run(&runs, "o/r", "Lint workflow run failed"), None);
    }
}
