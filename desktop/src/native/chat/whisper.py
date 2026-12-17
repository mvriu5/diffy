"""Gitboard offline Whisper worker. Closing stdin ends capture."""
import os
import queue
import sys
import threading
from collections import deque
from pathlib import Path

root = Path(sys.argv[1])
sys.path.insert(0, str(root / "runtime"))
import numpy as np
import sounddevice as sd


RATE = 16000
FRAME = RATE // 20
stop = threading.Event()
frames = queue.Queue(maxsize=1200)
output = threading.Lock()


def emit(kind, value):
    with output:
        print(kind + str(value).replace("\n", " ").replace("\r", " "), flush=True)


def watch_parent():
    os.read(0, 1)
    stop.set()


def capture():
    try:
        with sd.InputStream(samplerate=RATE, channels=1, dtype="float32", latency=0.1) as mic:
            while not stop.is_set():
                block, overflow = mic.read(FRAME)
                if overflow:
                    raise RuntimeError("Audio input overflow")
                emit("L", round(float(np.abs(block).max()) * 100))
                frames.put_nowait(block[:, 0].copy())
    except Exception as error:
        frames.put(error)
    finally:
        frames.put(None)


# All timing is in 50 ms microphone frames.
FIRST_PREVIEW = 16
PREVIEW_STEP = 8
END_PAUSE = 12
MAX_FRAMES = 220
VOCABULARY = "GitHub, Commit, Pull Request, Branch, Repository."


def recognize(model, audio, final):
    samples = np.concatenate(audio)
    # Limit gain on quiet microphones to avoid amplifying noise too much.
    gain = min(8.0, 0.5 / max(float(np.abs(samples).max()), 0.001))
    if gain > 1:
        samples *= gain
    # Whisper has 50 encoder positions per second. Leave some silence after
    # the current word instead of encoding a full 30 seconds for every preview.
    seconds = len(samples) / RATE
    context = (int(seconds) + 3) * 50 if final else int(seconds * 50) + 75
    segments = model.transcribe(
        samples, audio_ctx=context, single_segment=True, temperature_inc=0.0,
        max_tokens=int(seconds * (9 if final else 6)) + 2,
        initial_prompt=VOCABULARY if seconds >= 1.5 else "",
    )
    text = "".join(s.text for s in segments).strip()
    if not final:
        # The model treats the current end of input as a sentence boundary.
        # Hold back the word still being spoken until more audio arrives.
        text = " ".join(text.split()[:-1]).rstrip(".,!?")
    return text


def stream(model, source):
    audio = []
    levels = []
    voiced = quiet = preview = 0
    previous = shown = []
    # Estimate the background from the quietest 10% of the last two seconds.
    recent = deque([0.0005] * 40, maxlen=40)
    while True:
        frame = source.get()
        if isinstance(frame, Exception):
            raise frame
        if frame is not None:
            rms = float(np.sqrt(np.mean(frame * frame)))
            audio.append(frame)
            levels.append(rms)
            recent.append(rms)
            threshold = max(0.0015, min(0.015, sorted(recent)[3] * 2.5))
            if rms > threshold:
                quiet = 0
                voiced += 1
            else:
                quiet += 1
            if not voiced:
                # Keep the onset of a quiet first consonant.
                audio = audio[-4:]
                levels = levels[-4:]
                continue

        final = frame is None or quiet >= END_PAUSE or (len(audio) >= 100 and quiet >= 5)
        if not final and len(audio) >= MAX_FRAMES:
            # Split continuous speech at the softest recent gap, replaying
            # the uncommitted tail as the start of the next phrase.
            cut = min(range(len(audio) - 30, len(audio)), key=levels.__getitem__) + 1
            emit("F", recognize(model, audio[:cut], True))
            audio, levels = audio[cut:], levels[cut:]
            voiced = sum(level > threshold for level in levels)
            quiet = preview = 0
            previous = shown = []
            continue

        if final:
            if voiced >= 3:
                emit("F", recognize(model, audio, True))
            if frame is None:
                return
            audio, levels = [], []
            voiced = quiet = preview = 0
            previous = shown = []
        elif (voiced >= 3 and quiet < 4 and source.empty()
              and len(audio) >= (preview + PREVIEW_STEP if preview else FIRST_PREVIEW)):
            # Skip stale previews when inference took longer than one step.
            preview = len(audio)
            words = recognize(model, audio, False).split()
            # Only advance the preview when two passes agree on whole words.
            stable = []
            for old, new in zip(previous, words):
                if old != new:
                    break
                stable.append(new)
            previous = words
            if len(stable) >= len(shown) and stable != shown:
                emit("P", " ".join(stable))
                shown = stable


def decode():
    # Open the microphone while the inference runtime and weights load.
    from pywhispercpp.model import Model

    path = root / "ggml-small.bin"
    if not path.is_file():
        raise FileNotFoundError(path)
    model = Model(str(path), language="de", n_threads=min(6, os.cpu_count() or 2),
                  print_progress=False, print_realtime=False, no_context=True,
                  no_timestamps=False, n_max_text_ctx=20, translate=False)
    stream(model, frames)


if __name__ == "__main__":
    threading.Thread(target=watch_parent, daemon=True).start()
    threading.Thread(target=capture, daemon=True).start()
    try:
        decode()
    finally:
        stop.set()
