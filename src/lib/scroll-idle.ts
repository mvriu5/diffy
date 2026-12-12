// One shared wait for the window and nested scrollers. Manual actions never queue here.
export const SCROLL_IDLE_MS = 160;
let timer: ReturnType<typeof setTimeout> | undefined;
let idle: Promise<void> | undefined;
let finish: (() => void) | undefined;

function resume() {
  idle = undefined;
  finish?.();
  finish = undefined;
}

window.addEventListener("scroll", () => {
  idle ??= new Promise<void>((resolve) => { finish = resolve; });
  clearTimeout(timer);
  timer = setTimeout(resume, SCROLL_IDLE_MS);
}, { capture: true, passive: true });

export function isScrolling() {
  return idle !== undefined;
}

export function waitForScrollEnd() {
  return idle;
}
