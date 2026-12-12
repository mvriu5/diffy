import { waitForScrollEnd } from "./scroll-idle";
import { getAuth, NotSignedInError, runAs, type Auth } from "./auth/context";
import { onDrop } from "./auth/user-state";
import { checkFeeds } from "./change-feed";
import { getLiveStatus, getRateBudget, invalidateOverview, type LiveStatus } from "./github";
import { getMainStatuses, getRecentPushes, userReposPushed, type RecentPush } from "./pushes";

/** Identifies this module instance; after a dev hot reload the new instance takes over the timers. */
const GENERATION = Symbol("live-poller");

/** How long the poller stays fast after a change. */
const HOT_MS = 2 * 60_000;
/** Issues only carry comment counts; they are polled this often at most. */
const ISSUE_INTERVAL_MS = 2 * 60_000;
/** Cheap: the push check is a 304 when nothing moved. */
const PUSH_INTERVAL_MS = 10_000;
/** Repositories outside /user/repos (contributed to only) are looked at this often. */
const FALLBACK_SCAN_MS = 2 * 60_000;
/** Default-branch CI is re-read this often without a feed change; faster while it runs. */
const MAIN_INTERVAL_MS = 5 * 60_000;
const MAIN_PENDING_MS = 60_000;

type Listener = (status: Record<string, LiveStatus>) => void;
type PushListener = (pushes: RecentPush[]) => void;
type SignalListener = () => void;

interface Subscriber {
  ids: string[];
  listener: Listener;
}

/**
 * Share a poller across live subscriptions in the desktop runtime.
 */
interface UserPoller {
  generation: symbol;
  /** GitHub CLI credentials for this desktop runtime. */
  auth: Auth;
  status: {
    subscribers: Set<Subscriber>;
    timer: ReturnType<typeof setTimeout> | null;
    latest: Record<string, LiveStatus>;
    running: boolean;
    hotUntil: number;
    lastIssuePoll: number;
  };
  pushes: {
    listeners: Set<PushListener>;
    timer: ReturnType<typeof setTimeout> | null;
    latest: RecentPush[] | null;
    running: boolean;
    forceScan: boolean;
    lastScan: number;
  };
  /** The list itself changed on GitHub (new assignment or review request). */
  refresh: Set<SignalListener>;
  /** Signal the window when GitHub stops accepting the token. */
  reauth: Set<SignalListener>;
}

const root = globalThis as unknown as { __githubPollers?: Map<string, UserPoller> };
const pollers = (root.__githubPollers ??= new Map());

function pollerFor(auth: Auth): UserPoller {
  let p = pollers.get(auth.userId);
  if (!p) {
    const created: UserPoller = {
      generation: GENERATION,
      auth,
      status: { subscribers: new Set(), timer: null, latest: {}, running: false, hotUntil: 0, lastIssuePoll: 0 },
      pushes: { listeners: new Set(), timer: null, latest: null, running: false, forceScan: false, lastScan: 0 },
      refresh: new Set(),
      reauth: new Set(),
    };
    pollers.set(auth.userId, created);
    onDrop(auth, () => {
      stopAll(created);
      pollers.delete(auth.userId);
    });
    p = created;
  }
  p.auth = auth;
  return p;
}

function stopAll(p: UserPoller) {
  if (p.status.timer) clearTimeout(p.status.timer);
  if (p.pushes.timer) clearTimeout(p.pushes.timer);
  p.status.timer = null;
  p.pushes.timer = null;
}

/** Token no longer accepted: stop polling and let the tabs reconnect. */
function signedOut(p: UserPoller) {
  stopAll(p);
  for (const listener of p.reauth) listener();
}

/**
 * How long to wait before the next poll (~1 rate-limit point each). Fast while the
 * hourly budget is healthy, slower as it runs low, paused until the reset when empty,
 * so the full overview reloads always have points left.
 */
function nextDelay(p: UserPoller, failed: boolean): number {
  const budget = getRateBudget(p.auth);
  const untilReset = budget ? Math.max(budget.resetAt - Date.now(), 0) + 2_000 : 60_000;
  if (budget && budget.remaining <= 50) return untilReset;
  if (failed) return 60_000;
  // Fast only while something is moving: CI running, or a change seen in the last minutes.
  // Otherwise the free change feeds (see change-feed.ts) wake the poller up.
  const s = p.status;
  const hot = Date.now() < s.hotUntil || Object.values(s.latest).some((st) => st.checks === "pending");
  if (!budget || budget.remaining > 1500) return hot ? 5_000 : 30_000;
  if (budget.remaining > 500) return hot ? 15_000 : 60_000;
  return 60_000;
}

/** Something changed on GitHub (feed): poll right away and stay fast for a while. */
function nudgeStatus(p: UserPoller) {
  p.status.hotUntil = Date.now() + HOT_MS;
  if (!p.status.running && p.status.subscribers.size > 0) void tick(p);
}

function schedule(p: UserPoller, delay: number) {
  if (p.generation !== GENERATION) return;
  if (p.status.timer) clearTimeout(p.status.timer);
  p.status.timer = p.status.subscribers.size > 0 ? setTimeout(() => void tick(p), delay) : null;
}

async function tick(p: UserPoller) {
  await waitForScrollEnd();
  const s = p.status;
  if (p.generation !== GENERATION) return;
  if (s.running || s.subscribers.size === 0) return;
  s.running = true;
  let failed = false;
  try {
    await runAs(p.auth, async () => {
      const all = [...new Set([...s.subscribers].flatMap((sub) => sub.ids))];
      const issuesDue = Date.now() - s.lastIssuePoll >= ISSUE_INTERVAL_MS || Date.now() < s.hotUntil;
      // Known issues ride along only every few minutes; unknown ids are always fetched.
      const ids = issuesDue ? all : all.filter((id) => s.latest[id]?.kind !== "issue");
      if (issuesDue) s.lastIssuePoll = Date.now();
      const chunks: string[][] = [];
      for (let i = 0; i < ids.length; i += 100) chunks.push(ids.slice(i, i + 100));
      const results = await Promise.all(chunks.map(getLiveStatus));
      await waitForScrollEnd();
      const fresh: Record<string, LiveStatus> = Object.assign({}, ...results);
      const next: Record<string, LiveStatus> = {};
      let changed = false;
      for (const id of all) {
        const status = fresh[id] ?? s.latest[id];
        if (!status) continue;
        const old = s.latest[id];
        // Preserve unchanged object identities across polls for memoized rows.
        if (old === status || (old && JSON.stringify(old) === JSON.stringify(status))) {
          next[id] = old;
        } else {
          next[id] = status;
          changed = true;
        }
      }
      if (Object.keys(s.latest).length > 0 && changed) {
        s.hotUntil = Date.now() + HOT_MS;
      }
      s.latest = next;

      for (const sub of s.subscribers) {
        const slice: Record<string, LiveStatus> = {};
        for (const id of sub.ids) if (s.latest[id]) slice[id] = s.latest[id];
        sub.listener(slice);
      }
    });
  } catch (error) {
    if (error instanceof NotSignedInError) {
      s.running = false;
      signedOut(p);
      return;
    }
    failed = true;
    console.error("[live] GitHub status poll failed:", error instanceof Error ? error.message : error);
  } finally {
    s.running = false;
  }
  schedule(p, nextDelay(p, failed));
}

/** Receive status updates for the given PRs until the returned function is called. */
export function subscribe(auth: Auth, ids: string[], listener: Listener): () => void {
  const p = pollerFor(auth);
  const s = p.status;
  const sub: Subscriber = { ids, listener };
  s.subscribers.add(sub);

  // Answer right away from the last poll, then poll fresh for the new ids.
  const known: Record<string, LiveStatus> = {};
  for (const id of ids) if (s.latest[id]) known[id] = s.latest[id];
  if (Object.keys(known).length > 0) listener(known);
  // Poll right away for new ids, unless a poll is running (it reschedules itself).
  if (!s.running) void tick(p);

  return () => {
    s.subscribers.delete(sub);
    if (s.subscribers.size === 0 && s.timer) {
      clearTimeout(s.timer);
      s.timer = null;
    }
  };
}

/** Called when the list itself changed on GitHub (new assignment or review request). */
export function subscribeRefresh(auth: Auth, listener: SignalListener): () => void {
  const p = pollerFor(auth);
  p.refresh.add(listener);
  return () => void p.refresh.delete(listener);
}

/** Called when GitHub no longer accepts the user's token. */
export function subscribeReauth(auth: Auth, listener: SignalListener): () => void {
  const p = pollerFor(auth);
  p.reauth.add(listener);
  return () => void p.reauth.delete(listener);
}

// Recent pushes (for the "create pull request" banner): REST events feed, ETag-cached.

async function pushTick(p: UserPoller) {
  await waitForScrollEnd();
  const ps = p.pushes;
  if (p.generation !== GENERATION) return;
  if (ps.running || ps.listeners.size === 0) return;
  ps.running = true;
  const auth = p.auth;
  try {
    await runAs(auth, async () => {
      // Free feeds first (ETag, 304 when unchanged); GraphQL only when they report something.
      const feeds = await checkFeeds().catch((error) => {
        if (error instanceof NotSignedInError) throw error;
        console.error("[live] change feed failed:", error instanceof Error ? error.message : error);
        return null;
      });
      await waitForScrollEnd();
      if (feeds?.activity || feeds?.ownActivity) nudgeStatus(p);
      if (feeds?.newWork) {
        await invalidateOverview();
        for (const listener of p.refresh) listener();
      }
      // A push moves its repository's pushed_at right away (the events feed lags minutes).
      const pushed = await userReposPushed().catch((error) => {
        if (error instanceof NotSignedInError) throw error;
        console.error("[live] push check failed:", error instanceof Error ? error.message : error);
        return false;
      });
      const mainPending = getMainStatuses(auth).some((m) => m.state === "pending");
      const sinceScan = Date.now() - ps.lastScan;
      const mainDue = sinceScan >= Math.min(FALLBACK_SCAN_MS, mainPending ? MAIN_PENDING_MS : MAIN_INTERVAL_MS);
      const scan = !feeds || feeds.first || feeds.ownActivity || pushed || mainDue || ps.forceScan;
      ps.forceScan = false;
      if (scan) ps.lastScan = Date.now();
      const pushes = await getRecentPushes({ scan });
      await waitForScrollEnd();
      ps.latest = pushes;
      for (const listener of ps.listeners) listener(pushes);
    });
  } catch (error) {
    if (error instanceof NotSignedInError) {
      ps.running = false;
      signedOut(p);
      return;
    }
    console.error("[live] GitHub push poll failed:", error instanceof Error ? error.message : error);
  } finally {
    ps.running = false;
  }
  if (p.generation !== GENERATION) return;
  if (ps.timer) clearTimeout(ps.timer);
  ps.timer = ps.listeners.size > 0 ? setTimeout(() => void pushTick(p), PUSH_INTERVAL_MS) : null;
}

/** Receive the list of recent pushes without a PR until the returned function is called. */
export function subscribePushes(auth: Auth, listener: PushListener): () => void {
  const p = pollerFor(auth);
  const ps = p.pushes;
  ps.listeners.add(listener);
  if (ps.latest) listener(ps.latest);
  if (!ps.timer && !ps.running) void pushTick(p);
  return () => {
    ps.listeners.delete(listener);
    if (ps.listeners.size === 0 && ps.timer) {
      clearTimeout(ps.timer);
      ps.timer = null;
    }
  };
}

/** Re-check the current user's pushes right away, e.g. after a PR was created from the banner. */
export async function refreshPushes() {
  const p = pollers.get((await getAuth()).userId);
  if (!p) return;
  p.pushes.forceScan = true;
  if (p.pushes.timer) clearTimeout(p.pushes.timer);
  p.pushes.timer = null;
  void pushTick(p);
}

// Take over from a previous module instance (dev hot reload): its timers stop, ours start.
for (const p of pollers.values()) {
  if (p.generation === GENERATION) continue;
  p.generation = GENERATION;
  stopAll(p);
  p.status.running = false;
  p.pushes.running = false;
  if (p.status.subscribers.size > 0) void tick(p);
  if (p.pushes.listeners.size > 0) void pushTick(p);
}
