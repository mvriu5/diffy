import { highlightPatch } from "./highlight";

self.onmessage = async ({ data }: MessageEvent<{ id: number; source: string; path: string }>) => {
  const { id, source, path } = data;
  const tokens = await highlightPatch(source, path).catch(() => null);
  self.postMessage({ id, tokens });
};
