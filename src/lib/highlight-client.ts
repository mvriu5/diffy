import type { Token } from "./highlight";

type Job = { id: number; source: string; path: string; receive?: (tokens: Token[][]) => void };
let nextId = 0;
let worker: Worker | undefined;
let current: Job | undefined;
let shutdown: ReturnType<typeof setTimeout> | undefined;
const queue = new Set<Job>();

function stop() {
  worker?.terminate();
  worker = undefined;
  current = undefined;
  queue.clear();
}

// Send one block at a time so fast scrolling can discard outdated jobs before tokenization.
function pump() {
  if (current) return;
  clearTimeout(shutdown);
  const job = queue.values().next().value;
  if (!job) {
    shutdown = setTimeout(stop, 60_000);
    return;
  }
  queue.delete(job);
  current = job;
  try {
    if (!worker) {
      worker = new Worker(new URL("./highlight.worker.ts", import.meta.url), { type: "module" });
      worker.onmessage = ({ data }: MessageEvent<{ id: number; tokens: Token[][] | null }>) => {
        if (current?.id !== data.id) return;
        if (data.tokens) current.receive?.(data.tokens);
        current = undefined;
        pump();
      };
      worker.onerror = stop;
      worker.onmessageerror = stop;
    }
    worker.postMessage({ id: job.id, source: job.source, path: job.path });
  } catch {
    // Unsupported workers leave the original plain diff intact.
    stop();
  }
}

export function requestHighlight(source: string, path: string, receive: (tokens: Token[][]) => void) {
  const job: Job = { id: ++nextId, source, path, receive };
  queue.add(job);
  pump();
  return () => {
    queue.delete(job);
    job.receive = undefined;
  };
}
