//! Offline German dictation with TinyASR.
use super::*;
use std::time::Duration;

pub(super) struct Recording {
    owner: u64,
    preview: String,
    levels: [f32; 5],
    stop: Arc<AtomicBool>,
}
impl Recording {
    pub(super) fn new(owner: u64) -> Self {
        Self {
            owner,
            preview: String::new(),
            levels: [0.; 5],
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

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
    Preview(String),
    Done(String),
    Failed(&'static str),
}

fn append_phrase(text: &mut String, phrase: &str) {
    let phrase = phrase.trim();
    if phrase.is_empty() {
        return;
    }
    if !text.is_empty() && !text.ends_with(char::is_whitespace) {
        text.push(' ');
    }
    text.push_str(phrase);
}

const SETUP: &str = "Check the German model with setup-tinyasr.ps1.";
const MIC: &str = "Check your default microphone and Windows microphone permissions.";

fn models(root: &Path) -> Result<tinyasr::Models> {
    use std::io::Read;
    let read = |name| {
        let file = std::fs::File::open(root.join(name)).map_err(|_| SETUP)?;
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(file)
            .take(64 << 20)
            .read_to_end(&mut bytes)
            .map_err(|_| SETUP)?;
        Ok::<_, &'static str>(bytes)
    };
    let mut models = tinyasr::Models::load(tinyasr::Files {
        asr: &read("fr-de.tzf.gz")?,
        vad: &read("silero_vad.onnx.gz")?,
    })
    .map_err(|_| SETUP)?;
    if !models.langs().contains(&"de") {
        return Err(SETUP);
    }
    models.set_threads(4);
    Ok(models)
}

#[derive(Default)]
struct Transcript {
    text: String,
    committed: usize,
}

impl Transcript {
    fn push(&mut self, events: Vec<tinyasr::Event>) -> bool {
        let mut changed = false;
        for event in events {
            use tinyasr::Event;
            let (words, commit) = match event {
                Event::Commit(words) => (words, true),
                Event::Replace(words) => {
                    self.committed = 0;
                    (words, true)
                }
                Event::Partial { mut open, tail } => {
                    open.extend(tail);
                    (open, false)
                }
                _ => continue,
            };
            self.text.truncate(self.committed);
            for word in words {
                if word.join {
                    self.text.push_str(&word.text);
                } else {
                    append_phrase(&mut self.text, &word.text);
                }
            }
            if commit {
                self.committed = self.text.len();
            }
            changed = true;
        }
        changed
    }
}

// Replace only the text we inserted, including the optional separating space.
fn replace_preview(draft: &mut String, previous: &mut String, next: &str) -> bool {
    if !draft.ends_with(previous.as_str()) {
        return false;
    }
    let start = draft.len() - previous.len();
    draft.truncate(start);
    append_phrase(draft, next);
    previous.clear();
    previous.push_str(&draft[start..]);
    true
}

fn recognition_options() -> tinyasr::Options {
    tinyasr::Options {
        beam: 2,
        ..Default::default()
    }
}

// Average each output interval, carrying fractional samples across device callbacks.
#[derive(Default)]
struct Mono16k {
    filled: u32,
    sum: f32,
}

impl Mono16k {
    fn push(&mut self, input: &[f32], channels: usize, rate: u32, mut emit: impl FnMut(f32)) {
        for frame in input.chunks_exact(channels) {
            let mono = frame.iter().sum::<f32>() / channels as f32;
            let mut remaining = tinyasr::SAMPLE_RATE;
            while remaining > 0 {
                let weight = remaining.min(rate - self.filled);
                self.sum += mono * weight as f32;
                self.filled += weight;
                remaining -= weight;
                if self.filled == rate {
                    emit(self.sum / rate as f32);
                    *self = Self::default();
                }
            }
        }
    }
}

fn dictate(stop: &AtomicBool, tx: &async_channel::Sender<Update>) -> Result<String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::mpsc::{RecvTimeoutError, sync_channel};
    let root = std::env::current_exe()
        .map_err(|_| SETUP)?
        .with_file_name("tinyasr");
    if !root.join("fr-de.tzf.gz").is_file() {
        return Err(SETUP);
    }
    let device = cpal::default_host().default_input_device().ok_or(MIC)?;
    let config = device.default_input_config().map_err(|_| MIC)?.config();
    let rate = config.sample_rate.0;
    let channels = config.channels as usize;
    if rate == 0 || channels == 0 {
        return Err(MIC);
    }
    let (send, receive) = sync_channel(640);
    let failed = Arc::new(AtomicBool::new(false));
    let overflow = failed.clone();
    let error = failed.clone();
    let mut converter = Mono16k::default();
    let mut block = [0.0; 320];
    let mut used = 0;
    let levels = tx.clone();
    let stream = device
        .build_input_stream(
            &config,
            move |data: &[f32], _| {
                converter.push(data, channels, rate, |sample| {
                    block[used] = sample;
                    used += 1;
                    if used == block.len() {
                        let peak = block.iter().fold(0.0_f32, |p, x| p.max(x.abs()));
                        let _ = levels.try_send(Update::Level((peak * 100.).round() as u32));
                        if send.try_send(block).is_err() {
                            overflow.store(true, Ordering::Release);
                        }
                        used = 0;
                    }
                });
            },
            move |_| error.store(true, Ordering::Release),
            None,
        )
        .map_err(|_| MIC)?;
    stream.play().map_err(|_| MIC)?;
    // Capture the first words while the model loads. The callback never waits for decoding.
    let models = models(&root)?;
    let mut session = tinyasr::Session::new(&models, &["de"], recognition_options());
    let mut transcript = Transcript::default();
    loop {
        if failed.load(Ordering::Acquire) {
            return Err(MIC);
        }
        if tx.is_closed() {
            return Ok(String::new());
        }
        let finishing = stop.load(Ordering::Acquire);
        match receive.recv_timeout(Duration::from_millis(100)) {
            Ok(audio) => {
                if transcript.push(session.push(&audio)) {
                    let _ = tx.try_send(Update::Preview(transcript.text.clone()));
                }
            }
            Err(RecvTimeoutError::Timeout) if finishing => break,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err(MIC),
        }
        if finishing {
            break;
        }
    }
    drop(stream);
    for audio in receive.try_iter() {
        transcript.push(session.push(&audio));
    }
    transcript.push(session.finish());
    Ok(transcript.text)
}

impl Board {
    pub(crate) fn sync_dictation(&mut self, cx: &mut Context<Self>) {
        self.check_dictation();
        let meter = self
            .chat
            .dictation
            .as_ref()
            .filter(|r| !r.stop.load(Ordering::Acquire))
            .map(|r| {
                let levels = if cx.reduce_motion() {
                    [0.2, 0.55, 0.85, 0.55, 0.2]
                } else {
                    r.levels
                };
                (levels, self.accent.light)
            });
        let input = self.input(Field::Prompt);
        if input.read(cx).meter != meter {
            input.update(cx, |field, cx| {
                field.set_meter(meter, cx);
            });
        }
    }

    fn check_dictation(&mut self) {
        if let Some(recording) = &self.chat.dictation
            && (self.tabs.chat_id().is_none() && (self.tabs.current().is_some() || self.tab != 4)
                || self.conversation().id != recording.owner
                || !self.conversation().prompt.ends_with(&recording.preview)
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
        let recording = Recording::new(owner);
        let stop = recording.stop.clone();
        self.chat.dictation = Some(recording);
        let (tx, rx) = async_channel::bounded(12);
        let flag = stop.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| dictate(&flag, &tx)).unwrap_or(Err(SETUP));
            let _ = tx.send_blocking(result.map_or_else(Update::Failed, Update::Done));
        });
        cx.spawn(async move |this, cx| {
            while let Ok(update) = rx.recv().await {
                let keep = this.update(cx, |b, cx| {
                    b.check_dictation();
                    let Some(recording) = b
                        .chat
                        .dictation
                        .as_mut()
                        .filter(|r| Arc::ptr_eq(&r.stop, &stop))
                    else {
                        return false;
                    };
                    let done = matches!(update, Update::Done(_));
                    match update {
                        Update::Level(level) => {
                            // Follow peaks immediately, then fade over several 20 ms samples.
                            let peak = (level as f32 / 40.).min(1.).sqrt();
                            recording.levels.rotate_left(1);
                            recording.levels[4] = peak.max(recording.levels[3] * 0.72);
                        }
                        Update::Preview(text) | Update::Done(text) => {
                            let mut previous = std::mem::take(&mut recording.preview);
                            if !replace_preview(&mut b.chat_mut().prompt, &mut previous, &text) {
                                b.chat.dictation = None;
                                cx.notify();
                                return false;
                            }
                            if done {
                                b.chat.dictation = None;
                            } else if let Some(recording) = &mut b.chat.dictation {
                                recording.preview = previous;
                            }
                            let animate = !done && !cx.reduce_motion();
                            b.input(Field::Prompt).update(cx, |field, cx| {
                                field.set_dictated(&b.conversation().prompt, animate, cx)
                            });
                        }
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
        let recording = self
            .chat
            .dictation
            .as_ref()
            .filter(|r| r.owner == self.conversation().id);
        let active = recording.is_some();
        let finishing = recording.is_some_and(|r| r.stop.load(Ordering::Acquire));
        row().flex_none().size(px(30.)).child(
            ghost()
                .size(px(30.))
                .px_0()
                .id("dictate")
                .when(finishing, |el| el.child(Refresh::loading(14.)))
                .when(active && !finishing, |el| {
                    el.child(div().size(px(12.)).rounded(px(3.)).bg(rgb(RED)))
                })
                .when(!active, |el| el.child(icon("microphone", MUTED)))
                .side_tip("dictate", self, cx, move || {
                    tooltip_label(
                        if finishing {
                            "Transcribing…"
                        } else if active {
                            "Stop dictation"
                        } else {
                            "Start TinyASR dictation"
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
    fn preview_replaces_only_its_own_suffix() {
        let mut draft = String::from("Ändere:");
        let mut previous = String::new();
        assert!(replace_preview(&mut draft, &mut previous, "die"));
        assert!(replace_preview(&mut draft, &mut previous, "den Text."));
        assert_eq!(draft, "Ändere: den Text.");
        assert!(replace_preview(&mut draft, &mut previous, ""));
        assert_eq!(draft, "Ändere:");
        assert!(replace_preview(&mut draft, &mut previous, "neu"));
        draft.push('!');
        assert!(!replace_preview(&mut draft, &mut previous, "anders"));
        assert_eq!(draft, "Ändere: neu!");
    }

    #[test]
    fn stereo_callbacks_preserve_duration_and_volume() {
        for rate in [16_000, 44_100, 48_000] {
            let mut converter = Mono16k::default();
            let mut audio = Vec::new();
            for block in [0.25, 0.75].repeat(rate as usize).chunks(514) {
                converter.push(block, 2, rate, |x| audio.push(x));
            }
            assert_eq!(audio, vec![0.5; 16_000]);
        }
    }

    #[test]
    #[ignore = "requires setup-tinyasr.ps1 and a 16 kHz mono signed PCM16 sample"]
    fn german_recording() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/tinyasr");
        let models = models(&root).unwrap();
        let mut session = tinyasr::Session::new(&models, &["de"], recognition_options());
        let pcm = std::fs::read(std::env::var("DIFFY_TEST_PCM").unwrap()).unwrap();
        let mut transcript = Transcript::default();
        let mut saw_preview = false;
        for block in pcm.chunks(640) {
            let audio: Vec<_> = block
                .chunks_exact(2)
                .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.)
                .collect();
            transcript.push(session.push(&audio));
            saw_preview |= transcript.text.len() > transcript.committed;
        }
        assert!(saw_preview);
        transcript.push(session.finish());
        assert_eq!(transcript.text, std::env::var("DIFFY_TEST_TEXT").unwrap());
    }

    #[test]
    fn phrases_are_combined_before_inserting_into_the_current_draft() {
        let mut transcript = String::new();
        for phrase in [" Die erste ", " ", "Zeile.", "Danke!"] {
            append_phrase(&mut transcript, phrase);
        }
        let mut draft = String::from("Notiz:");
        append_phrase(&mut draft, &transcript);
        assert_eq!(draft, "Notiz: Die erste Zeile. Danke!");
        append_phrase(&mut draft, " ");
        assert_eq!(draft, "Notiz: Die erste Zeile. Danke!");
    }
}
