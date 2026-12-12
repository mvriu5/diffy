import { useCallback, useState } from "react";

export const VIRTUALIZE_AT = 100;

type Region = { visible: boolean; height: number };
const listeners = new WeakMap<Element, (region: Region) => void>();
let observer: IntersectionObserver | undefined;

// Keep one lightweight anchor per row for scroll position and keyboard navigation.
// Measure on exit so wrapped titles and review threads keep their actual height.
export function useViewport<T extends HTMLElement>(estimate: number, enabled = true) {
  const [region, setRegion] = useState({ visible: false, height: estimate });
  const ref = useCallback((element: T) => {
    if (!enabled) return;
    observer ??= new IntersectionObserver((entries) => {
      for (const { target, isIntersecting, boundingClientRect } of entries) {
        const pinned = target.contains(document.activeElement) ||
          target.querySelector("textarea, [contenteditable=true]") !== null;
        if (boundingClientRect.height > 0) {
          listeners.get(target)?.({ visible: isIntersecting || pinned, height: boundingClientRect.height });
        }
      }
    }, { rootMargin: "800px 0px" });
    listeners.set(element, setRegion);
    observer.observe(element);
    return () => {
      observer?.unobserve(element);
      listeners.delete(element);
    };
  }, [enabled]);
  return { ref, height: region.height, visible: !enabled || region.visible };
}
