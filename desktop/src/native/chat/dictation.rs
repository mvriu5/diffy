//! Offline German dictation with local Whisper.
use super::*;
use std::time::{Duration, Instant};

pub(super) struct Recording {
    owner: u64,
    partial: String,
    levels: [f32; 28],
    started: Instant,
    sampled: Option<Instant>,
    stop: Arc<AtomicBool>,
}
impl Recording {
    pub(super) fn finish(&self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}

enum Update {
    Level(u32),
    Phrase(String, bool),
    Done,
    Failed(&'static str),
}

fn apply_phrase(draft: &mut String, partial: &mut String, phrase: &str, finalized: bool) {
    // If the user edited the live hypothesis, preserve their edit instead of replacing it.
    if !partial.is_empty() && !draft.ends_with(partial.as_str()) {
        if finalized {
            partial.clear()
        }
        return;
    }
    draft.truncate(draft.len() - partial.len());
    partial.clear();
    let phrase = phrase.trim();
    if phrase.is_empty() {
        return;
    }
    if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
        partial.push(' ');
    }
    partial.push_str(phrase);
    draft.push_str(partial);
    if finalized {
        partial.clear()
    }
}

fn whisper(
    root: &std::path::Path,
    stop: &AtomicBool,
    tx: &async_channel::Sender<Update>,
) -> std::io::Result<()> {
    use std::{
        io::{BufRead, BufReader},
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let mut child = Command::new("python.exe")
        .args(["-I", "-X", "utf8", "-u", "-c", include_str!("whisper.py")])
        .arg(root)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = child.stdout.take().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::io::Result::ok)
            {
                if let Some(level) = line.strip_prefix('L').and_then(|v| v.parse().ok()) {
                    let _ = tx.try_send(Update::Level(level));
                } else if let Some(text) = line.strip_prefix(['P', 'F']) {
                    let _ =
                        tx.send_blocking(Update::Phrase(text.to_owned(), line.starts_with('F')));
                }
            }
        });
        let mut finishing = None;
        loop {
            if let Some(status) = child.try_wait()? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(std::io::Error::other("Dictation failed"))
                };
            }
            if stop.load(Ordering::Acquire) {
                // EOF stops the microphone while the last phrase is still being decoded.
                child.stdin.take();
                finishing.get_or_insert_with(std::time::Instant::now);
            }
            if tx.is_closed()
                || finishing.is_some_and(|start| start.elapsed() > Duration::from_secs(90))
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::other("Dictation stopped"));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    })
}

impl Board {
    pub(crate) fn sync_dictation(&mut self) {
        if let Some(recording) = &self.chat.dictation
            && (self.tabs.chat_id().is_none() && (self.tabs.current().is_some() || self.tab != 4)
                || self.conversation().id != recording.owner
                || (self.conversation().busy && self.conversation().followups.is_none())
                || !self.panel.is_empty())
        {
            self.chat.dictation = None;
        }
    }

    fn toggle_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(r) = &self.chat.dictation {
            r.finish();
            cx.notify();
            return;
        }
        let owner = self.conversation().id;
        self.chat_mut().menu = "";
        self.chat_mut().notice.clear();
        self.input(Field::Prompt)
            .read(cx)
            .focus_handle()
            .clone()
            .focus(window, cx);
        let stop = Arc::new(AtomicBool::new(false));
        self.chat.dictation = Some(Recording {
            owner,
            partial: String::new(),
            levels: [0.; 28],
            started: Instant::now(),
            sampled: None,
            stop: stop.clone(),
        });
        let (tx, rx) = async_channel::bounded(12);
        let flag = stop.clone();
        std::thread::spawn(move || {
            let root = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join("whisper")));
            let result = root
                .filter(|dir| dir.join("ggml-small.bin").is_file())
                .ok_or("Install local Whisper first with setup-whisper.ps1.")
                .and_then(|dir| {
                    whisper(&dir, &flag, &tx).map_err(
                        |_| "Check your microphone, Python installation and local Whisper files.",
                    )
                });
            let _ = tx.send_blocking(result.map_or_else(Update::Failed, |_| Update::Done));
        });
        cx.spawn(async move |this, cx| {
            while let Ok(update) = rx.recv().await {
                let keep = this.update(cx, |b, cx| {
                    b.sync_dictation();
                    let Some(recording) = b
                        .chat
                        .dictation
                        .as_mut()
                        .filter(|r| Arc::ptr_eq(&r.stop, &stop))
                    else {
                        return false;
                    };
                    match update {
                        Update::Level(level) => {
                            recording.sampled = Some(Instant::now());
                            recording.levels.rotate_left(1);
                            let peak = (level as f32 / 40.).min(1.).sqrt();
                            recording.levels[27] = peak.max(recording.levels[26] * 0.68);
                        }
                        Update::Phrase(text, done) => {
                            let mut partial = std::mem::take(&mut recording.partial);
                            apply_phrase(&mut b.chat_mut().prompt, &mut partial, &text, done);
                            b.chat.dictation.as_mut().unwrap().partial = partial;
                            let animate = !cx.reduce_motion();
                            b.input(Field::Prompt).update(cx, |field, cx| {
                                field.set_dictated(&b.conversation().prompt, animate, cx)
                            });
                        }
                        Update::Done => b.chat.dictation = None,
                        Update::Failed(msg) => {
                            b.chat.dictation = None;
                            b.chat_mut().notice = msg.into();
                        }
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    pub(super) fn microphone(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let active = self.chat.dictation.is_some();
        let mut line = row().gap(px(5.));
        if let Some(r) = &self.chat.dictation {
            let finishing = r.stop.load(Ordering::Acquire);
            let motion = !cx.reduce_motion();
            if motion {
                window.request_animation_frame();
            }
            let time = r.started.elapsed().as_secs_f32();
            let blend = r
                .sampled
                .map_or(1., |t| (t.elapsed().as_secs_f32() / 0.05).min(1.));
            let mut bars = row().gap(px(2.)).h(px(26.));
            // Interpolate the 50 ms audio samples as they travel to the left.
            for (i, pair) in r.levels.windows(2).enumerate() {
                let wave = if motion {
                    0.5 + 0.5 * (i as f32 * 0.52 - time * 6.).sin()
                } else {
                    0.4
                };
                let level = if finishing || r.sampled.is_none() {
                    0.08 + 0.42 * wave.powi(3)
                } else if motion {
                    (pair[0] + (pair[1] - pair[0]) * blend).max(0.10 * wave)
                } else {
                    pair[1]
                };
                bars = bars.child(
                    div()
                        .w(px(2.))
                        .h(px(3. + 21. * level))
                        .rounded_full()
                        .opacity(0.5 + 0.5 * level.sqrt())
                        .bg(rgb(self.accent.light)),
                );
            }
            line = line.child(bars);
            if finishing {
                return line;
            }
        }
        line.child(
            ghost()
                .size(px(30.))
                .px_0()
                .id("dictate")
                .when(active, |el| {
                    el.child(div().size(px(12.)).rounded(px(3.)).bg(rgb(RED)))
                })
                .when(!active, |el| el.child(icon("microphone", MUTED)))
                .side_tip("dictate", self, cx, move || {
                    tooltip_label(
                        if active {
                            "Stop dictation"
                        } else {
                            "Start local Whisper dictation"
                        },
                        FG,
                    )
                })
                .on_click(cx.listener(|b, _, window, cx| b.toggle_dictation(window, cx))),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hypotheses_replace_only_the_live_suffix() {
        let mut draft = "Review".to_owned();
        let mut part = String::new();
        for (text, done) in [
            ("the", false),
            ("the code", false),
            ("the code.", true),
            ("Danke!", true),
        ] {
            apply_phrase(&mut draft, &mut part, text, done)
        }
        assert_eq!(draft, "Review the code. Danke!");
        apply_phrase(&mut draft, &mut part, "test", false);
        draft.push('!');
        apply_phrase(&mut draft, &mut part, "other", true);
        assert!(draft.ends_with("test!"));
    }
}
