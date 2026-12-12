import "server-only";
import type { Auth } from "./context";

/**
 * Server-side state per user (caches, pollers, feeds). Nothing is shared between users:
 * every store is looked up by the user's GitHub id. Users idle for a while are dropped.
 */
interface UserEntry {
  lastSeen: number;
  /** Latest token seen for the user: background polling picks up renewed tokens. */
  auth: Auth;
  stores: Map<string, unknown>;
  /** Cleanups registered by stores (timers), run when the user is dropped. */
  disposers: Set<() => void>;
  /** Active streams (open tabs); users with one are never dropped. */
  active: number;
}

const IDLE_MS = 2 * 60 * 60_000;

const root = globalThis as unknown as { __userState?: Map<string, UserEntry>; __userSweep?: ReturnType<typeof setInterval> };
const users = (root.__userState ??= new Map());

root.__userSweep ??= setInterval(() => {
  const now = Date.now();
  for (const [id, entry] of users) {
    if (entry.active === 0 && now - entry.lastSeen > IDLE_MS) {
      for (const dispose of entry.disposers) dispose();
      users.delete(id);
    }
  }
}, 10 * 60_000);
root.__userSweep.unref?.();

function entry(auth: Auth): UserEntry {
  let e = users.get(auth.userId);
  if (!e) {
    e = { lastSeen: Date.now(), auth, stores: new Map(), disposers: new Set(), active: 0 };
    users.set(auth.userId, e);
  }
  return e;
}

/** Records a request by the user (keeps their state and their freshest token). */
export function touchUser(auth: Auth) {
  const e = entry(auth);
  e.lastSeen = Date.now();
  if (e.auth.token !== auth.token) e.auth = auth;
}

/** The latest token known for a user (background pollers use it after a renewal). */
export function latestAuth(userId: string): Auth | null {
  return users.get(userId)?.auth ?? null;
}

/** The named store of this user, created on first use. */
export function stateFor<T>(auth: Auth, name: string, init: () => T): T {
  const e = entry(auth);
  if (!e.stores.has(name)) e.stores.set(name, init());
  return e.stores.get(name) as T;
}

/** Run `dispose` when the user's state is dropped. */
export function onDrop(auth: Auth, dispose: () => void) {
  entry(auth).disposers.add(dispose);
}

/** Open live streams of the user right now. */
export function activeStreams(auth: Auth) {
  return users.get(auth.userId)?.active ?? 0;
}

/** An open stream keeps the user's state alive; call the returned function when it closes. */
export function holdUser(auth: Auth): () => void {
  const e = entry(auth);
  e.active++;
  let released = false;
  return () => {
    if (released) return;
    released = true;
    e.active = Math.max(0, e.active - 1);
    e.lastSeen = Date.now();
  };
}
