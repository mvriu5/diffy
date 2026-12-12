import { useCallback, useState } from "react";

type Region = { visible: boolean; height: number };
const listeners = new WeakMap<Element, (region: Region) => void>();
let observer: IntersectionObserver | undefined;

// Keep one lightweight anchor per row for scroll position and keyboard navigation.
// Measure on exit so wrapped titles and review threads keep their actual height.
export function useViewport<T extends HTMLElement>(estimate: number) {
  const [region, setRegion] = useState({ visible: false, height: estimate });
  const ref = useCallback((element: T) => {
    observer ??= new IntersectionObserver((entries) => {
      for (const { target, isIntersecting, boundingClientRect } of entries) {
        const pinned = target.contains(document.activeElement) ||
          target.querySelector("textarea, [contenteditable=true]") !== null;
        if (boundingClientRect.height > 0) {
          listeners.get(target)?.({ visible: isIntersecting || pinned, height: boundingClientRect.height });
        }
      }
    }, { rootMargin: "300px 0px" });
    listeners.set(element, setRegion);
    observer.observe(element);
    return () => {
      observer?.unobserve(element);
      listeners.delete(element);
    };
  }, []);
  return { ref, ...region };
}
