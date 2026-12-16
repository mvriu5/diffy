//! Local Whisper dictation with Windows speech as a fallback for installations without a model.
use super::*;
use std::time::Duration;
use windows::{
    Win32::{
        Media::{
            Audio::{
                Endpoints::IAudioMeterInformation, IMMDeviceEnumerator, MMDeviceEnumerator,
                eCapture, eConsole,
            },
            Speech::*,
        },
        System::Com::*,
    },
    core::{Interface, PCWSTR, PWSTR},
};

pub(super) struct Recording {
    owner: u64,
    partial: String,
    levels: [f32; 28],
    running: bool,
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
                    Err(std::io::Error::other("Whisper failed"))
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
                return Err(std::io::Error::other("Whisper stopped"));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    })
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: created only after successful CoInitializeEx on this worker.
        unsafe { CoUninitialize() }
    }
}
fn run(stop: &AtomicBool, tx: &async_channel::Sender<Update>) -> windows::core::Result<()> {
    // SAFETY: all SAPI objects stay on this worker and drop before COM uninitialization.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _apartment = Apartment;
        let engine: ISpRecognizer =
            CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER)?;
        let mic: ISpMMSysAudio = CoCreateInstance(&SpMMAudioIn, None, CLSCTX_INPROC_SERVER)?;
        mic.SetDeviceId(u32::MAX)?;
        engine.SetInput(&mic, true)?;
        let context = engine.CreateRecoContext()?;
        context.SetNotifyWin32Event()?;
        // SPFEI requires both reserved bits in addition to the requested events.
        let mask = [
            SPEI_RESERVED1,
            SPEI_RESERVED2,
            SPEI_SR_AUDIO_LEVEL,
            SPEI_RECOGNITION,
            SPEI_HYPOTHESIS,
            SPEI_FALSE_RECOGNITION,
        ]
        .iter()
        .fold(0u64, |m, e| m | (1u64 << e.0));
        context.SetInterest(mask, mask)?;
        let grammar = context.CreateGrammar(1)?;
        grammar.LoadDictation(PCWSTR::null(), SPLO_STATIC)?;
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        grammar.SetDictationState(SPRS_ACTIVE)?;
        engine.SetRecoState(SPRST_ACTIVE)?;
        // Some SAPI drivers report zero even during speech. Sample the default
        // capture endpoint directly, without opening a second recording stream.
        let meter = CoCreateInstance::<_, IMMDeviceEnumerator>(
            &MMDeviceEnumerator,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .and_then(|devices| devices.GetDefaultAudioEndpoint(eCapture, eConsole))
        .and_then(|mic| mic.Activate::<IAudioMeterInformation>(CLSCTX_INPROC_SERVER, None))
        .ok();
        while !stop.load(Ordering::Acquire) && !tx.is_closed() {
            let mut status = SPRECOGNIZERSTATUS::default();
            engine.GetStatus(&mut status)?;
            let mut level = status.AudioStatus.dwAudioLevel;
            loop {
                let mut event = SPEVENT::default();
                let mut fetched = 0;
                context.GetEvents(1, &mut event, &mut fetched)?;
                if fetched == 0 {
                    break;
                }
                let kind = SPEVENTENUM(event._bitfield & 0xffff);
                if kind == SPEI_SR_AUDIO_LEVEL {
                    level = level.max(event.wParam.0 as u32);
                    continue;
                }
                // The three recognition events transfer an ISpRecoResult reference.
                if event.lParam.0 == 0 {
                    continue;
                }
                let result = ISpRecoResult::from_raw(event.lParam.0 as *mut _);
                if kind == SPEI_FALSE_RECOGNITION {
                    let _ = tx.send_blocking(Update::Phrase(String::new(), true));
                    continue;
                }
                let mut raw = PWSTR::null();
                result.GetText(0, SPPR_ALL_ELEMENTS.0 as u32, true, &mut raw, None)?;
                if !raw.is_null() {
                    let text = raw.to_string();
                    CoTaskMemFree(Some(raw.0.cast()));
                    if let Ok(text) = text {
                        let _ = tx.send_blocking(Update::Phrase(text, kind == SPEI_RECOGNITION));
                    }
                }
            }
            if let Some(peak) = meter.as_ref().and_then(|m| m.GetPeakValue().ok()) {
                level = level.max((peak.clamp(0., 1.) * 100.).round() as u32);
            }
            let _ = tx.try_send(Update::Level(level));
            std::thread::sleep(Duration::from_millis(45));
        }
        grammar.SetDictationState(SPRS_INACTIVE)?;
        engine.SetRecoState(SPRST_INACTIVE)?;
    }
    Ok(())
}

impl Board {
    pub(crate) fn sync_dictation(&mut self) {
        if let Some(recording) = &self.chat.dictation
            && (self.tabs.chat_id().is_none() && (self.tabs.current().is_some() || self.tab != 4)
                || self.conversation().id != recording.owner
                || self.conversation().busy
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
            running: false,
            stop: stop.clone(),
        });
        let (tx, rx) = async_channel::bounded(12);
        let flag = stop.clone();
        std::thread::spawn(move || {
            let root = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join("whisper")));
            let result = if let Some(dir) = root.filter(|dir| dir.join("ggml-small.bin").is_file())
            {
                whisper(&dir, &flag, &tx).map_err(|_| "Whisper failed. Check your microphone, Python installation and local Whisper files.")
            } else {
                run(&flag, &tx).map_err(|_| "Check your default microphone, microphone access and installed Windows speech language.")
            };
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
                            recording.running = true;
                            recording.levels.rotate_left(1);
                            recording.levels[27] = (level.min(100) as f32 / 100.).sqrt();
                        }
                        Update::Phrase(text, done) => {
                            let mut partial = std::mem::take(&mut recording.partial);
                            apply_phrase(&mut b.chat_mut().prompt, &mut partial, &text, done);
                            b.chat.dictation.as_mut().unwrap().partial = partial;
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
    pub(super) fn microphone(&self, cx: &mut Context<Self>) -> Div {
        let active = self.chat.dictation.is_some();
        let mut line = row().gap(px(5.));
        if let Some(r) = &self.chat.dictation {
            let mut bars = row().gap(px(2.)).h(px(26.));
            for level in r.levels {
                bars = bars.child(
                    div()
                        .w(px(2.))
                        .h(px(3. + 21. * level))
                        .rounded_full()
                        .bg(rgb(self.accent.light)),
                );
            }
            line = line
                .child(label(
                    if r.stop.load(Ordering::Acquire) {
                        "Transcribing…"
                    } else if r.running {
                        "Listening"
                    } else {
                        "Starting…"
                    },
                    MUTED,
                    12.,
                ))
                .child(bars);
            if r.stop.load(Ordering::Acquire) {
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
                            "Start dictation"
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
