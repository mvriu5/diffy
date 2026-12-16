"""Gitboard's offline German dictation worker. Closing stdin ends capture."""
import os
import queue
import sys
import threading
from pathlib import Path

root = Path(sys.argv[1])
sys.path.insert(0, str(root / "runtime"))
import numpy as np
import sounddevice as sd
from pywhispercpp.model import Model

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
        with sd.InputStream(samplerate=RATE, channels=1, dtype="float32") as mic:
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


def decode():
    path = root / "ggml-small.bin"
    if not path.is_file():
        raise FileNotFoundError(path)
    model = Model(str(path), language="de", n_threads=min(6, os.cpu_count() or 2),
                  print_progress=False, print_realtime=False, no_context=True,
                  no_timestamps=True, translate=False)
    audio = []
    voiced = quiet = preview = 0
    while True:
        frame = frames.get()
        if isinstance(frame, Exception):
            raise frame
        if frame is not None:
            audio.append(frame)
            if np.mean(frame * frame) > 0.003 ** 2:
                quiet = 0
                voiced += 1
            else:
                quiet += 1
            if not voiced:
                audio = audio[-6:]
                continue
        # Prefer natural breaks. Bound the audio window for continuous speech.
        final = frame is None or quiet >= 16 or len(audio) >= 500 or (
            len(audio) >= 320 and quiet >= 5)
        if voiced >= 3 and (final or (len(audio) - preview >= 65 and frames.empty())):
            if final and preview == len(audio):
                emit("F", text)
            else:
                segments = model.transcribe(np.concatenate(audio))
                text = "".join(s.text for s in segments).strip()
                emit("F" if final else "P", text)
                preview = len(audio)
        if frame is None:
            return
        if final:
            audio = []
            voiced = quiet = preview = 0


if __name__ == "__main__":
    threading.Thread(target=watch_parent, daemon=True).start()
    threading.Thread(target=capture, daemon=True).start()
    decode()
