"use client";

import type { Comment, Item } from "@/lib/github";
import type { PrFile } from "@/lib/pr-files";
import { withTimeout } from "@/lib/timeout";
import { loadComments, loadPrFiles } from "./actions";

/**
 * Client caches for the expanded view of an item. Loads are shared, so a prefetch
 * (row hovered or selected with W/S) and the later expand use the same request.
 */

type Files = { files: PrFile[]; truncated: boolean };

const commentLoads = new Map<string, Promise<Comment[]>>();
const commentValues = new Map<string, Comment[]>();
const fileLoads = new Map<string, Promise<Files>>();
const fileValues = new Map<string, Files>();

function cached<T>(loads: Map<string, Promise<T>>, values: Map<string, T>, key: string, load: () => Promise<T>) {
  let pending = loads.get(key);
  if (!pending) {
    pending = withTimeout(load()).then((value) => {
      values.set(key, value);
      return value;
    });
    // Failed loads are retried next time instead of caching the error.
    pending.catch(() => loads.delete(key));
    loads.set(key, pending);
  }
  return pending;
}

export function commentsFor(id: string): Promise<Comment[]> {
  return cached(commentLoads, commentValues, id, () =>
    loadComments(id).then((r) => {
      if ("error" in r) throw new Error(r.error);
      return r.comments;
    }),
  );
}

export const cachedComments = (id: string) => commentValues.get(id);

/** Bumped when an item's comments change elsewhere (a review sent from the diff). */
const commentVersions = new Map<string, number>();
const versionListeners = new Set<() => void>();

export function subscribeCommentVersions(listener: () => void) {
  versionListeners.add(listener);
  return () => void versionListeners.delete(listener);
}

export const commentVersion = (id: string) => commentVersions.get(id) ?? 0;

/** After posting a review: drop the cache and let open views load fresh. */
export function forgetComments(id: string) {
  commentValues.delete(id);
  commentLoads.delete(id);
  commentVersions.set(id, commentVersion(id) + 1);
  versionListeners.forEach((l) => l());
}

export function setCachedComments(id: string, comments: Comment[]) {
  commentValues.set(id, comments);
  commentLoads.set(id, Promise.resolve(comments));
}

export function filesFor(item: Pick<Item, "id" | "repo" | "number">): Promise<Files> {
  return cached(fileLoads, fileValues, item.id, () =>
    loadPrFiles(item.repo, item.number).then((r) => {
      if ("error" in r) throw new Error(r.error);
      return r;
    }),
  );
}

export const cachedFiles = (id: string) => fileValues.get(id);

/** Warm the caches of the tabs the item will show; errors surface when the tab opens. */
export function prefetchItem(item: Item) {
  void commentsFor(item.id).catch(() => {});
  if (item.kind === "pr") void filesFor(item).catch(() => {});
}
