"use client";

import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useRouter } from "next/navigation";
import { Toast } from "@base-ui/react/toast";
import type { ToastData } from "@/components/toaster";
import type { ItemKind, LiveStatus } from "@/lib/github";
import type { MainStatus, RecentPush } from "@/lib/pushes";
import type { Notification } from "@/lib/notifications";

/**
 * Everything else (new items, descriptions): ~170 rate-limit points per reload. The
 * server signals new assignments and review requests (event "refresh"), so the timed
 * reload is only a safety net, plus one after the tab was hidden for a while.
 */
const FULL_REFRESH_MS = 30 * 60_000;
const HIDDEN_REFRESH_MS = 10 * 60_000;

/** What the notifications need to name an item. */
export interface TrackedItem {
  id: string;
  kind: ItemKind;
  title: string;
  repo: string;
  url: string;
  /** Requested as reviewer (not assigned). */
  review: boolean;
}

/** GraphQL rate-limit budget as the server last saw it. */
export interface RateInfo {
  remaining: number;
  limit: number;
  resetAt: number;
}

interface LiveState {
  rate: RateInfo | null;
  /** Unread GitHub notifications; null until the server sent them. */
  notifications: Notification[] | null;
  status: Record<string, LiveStatus>;
  /** Recent pushes by the user to branches without a PR (for the create-PR banner). */
  pushes: RecentPush[];
  /** CI state of the default branch of the user's recently pushed repositories. */
  mains: MainStatus[];
}

interface LiveContextValue extends LiveState {
  /** Drops notifications locally right away (marked read); null drops all. */
  dismissNotifications: (ids: string[] | null) => void;
}

const LiveContext = createContext<LiveContextValue>({
  rate: null,
  notifications: null,
  status: {},
  pushes: [],
  mains: [],
  dismissNotifications: () => {},
});

export function useNotifications() {
  const { notifications, dismissNotifications } = useContext(LiveContext);
  return { notifications, dismiss: dismissNotifications };
}

export function useRate(): RateInfo | null {
  return useContext(LiveContext).rate;
}

/** Live status for one item, or undefined until the server pushed it. */
export function useLiveStatus(id: string): LiveStatus | undefined {
  return useContext(LiveContext).status[id];
}

export function useRecentPushes(): RecentPush[] {
  return useContext(LiveContext).pushes;
}

export function useMainStatuses(): MainStatus[] {
  return useContext(LiveContext).mains;
}

/**
 * Subscribes to /api/github/live (Server-Sent Events). The server polls GitHub every
 * 5 s, shared by all tabs, and pushes changes. The stream is closed while the tab is
 * hidden so background tabs cost nothing. Changes become toasts (see `notify`).
 */
export function LiveProvider({ items, login, children }: { items: TrackedItem[]; login: string; children: ReactNode }) {
  const router = useRouter();
  const toasts = Toast.useToastManager();
  const [state, setState] = useState<LiveState>({ rate: null, notifications: null, status: {}, pushes: [], mains: [] });
  const previousMains = useRef<Map<string, MainStatus> | null>(null);
  const idsKey = items.map((i) => i.id).join(",");

  // Refs so the stream callback always sees current data without reconnecting.
  const itemsRef = useRef(new Map<string, TrackedItem>());
  const previous = useRef(new Map<string, LiveStatus>());
  const openToasts = useRef(new Set<string>());
  const knownReviews = useRef<Set<string> | null>(null);

  useEffect(() => {
    itemsRef.current = new Map(items.map((i) => [i.id, i]));
  }, [items]);

  useEffect(() => {
    openToasts.current = new Set(toasts.toasts.map((t) => t.id));
  }, [toasts.toasts]);

  // New review requests only show up with a full reload; compare against the last one.
  useEffect(() => {
    const reviews = items.filter((i) => i.review);
    if (knownReviews.current) {
      for (const item of reviews) {
        if (knownReviews.current.has(item.id)) continue;
        toasts.add({
          id: `review-${item.id}`,
          title: "Review angefragt",
          description: `${item.repo} · ${item.title}`,
          data: { tone: "info", url: item.url } satisfies ToastData,
        });
      }
    }
    knownReviews.current = new Set(reviews.map((i) => i.id));
  }, [items, toasts]);

  useEffect(() => {
    let source: EventSource | null = null;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let lastFullRefresh = Date.now();

    function onStatus(status: Record<string, LiveStatus>) {
      for (const [id, next] of Object.entries(status)) {
        const item = itemsRef.current.get(id);
        const prev = previous.current.get(id);
        previous.current.set(id, next);
        // The first status of an item is the baseline: only changes after it notify.
        if (item && prev) notify(toasts, openToasts.current, item, prev, next, login);
      }
      setState((s) => ({ ...s, status: { ...s.status, ...status } }));
    }

    function connect() {
      if (source || document.hidden) return;
      source = new EventSource(`/api/github/live?ids=${encodeURIComponent(idsKey)}`);
      source.onmessage = (event) => onStatus(JSON.parse(event.data));
      source.addEventListener("rate", (event) => {
        const rate = JSON.parse((event as MessageEvent<string>).data) as RateInfo;
        setState((s) => ({ ...s, rate }));
      });
      source.addEventListener("notifications", (event) => {
        const notifications = JSON.parse((event as MessageEvent<string>).data) as Notification[];
        setState((s) => ({ ...s, notifications }));
      });
      source.addEventListener("refresh", () => {
        lastFullRefresh = Date.now();
        router.refresh();
      });
      // GitHub no longer accepts the token: a reload renews it (proxy) or leads to the sign-in.
      source.addEventListener("reauth", () => {
        disconnect();
        window.location.reload();
      });
      // Refused (signed out, too many tabs): EventSource gives up; try again later.
      source.onerror = () => {
        if (source?.readyState !== EventSource.CLOSED) return;
        disconnect();
        retry = setTimeout(connect, 30_000);
      };
      source.addEventListener("pushes", (event) => {
        const pushes = JSON.parse((event as MessageEvent<string>).data) as RecentPush[];
        setState((s) => ({ ...s, pushes }));
      });
      source.addEventListener("main", (event) => {
        const mains = JSON.parse((event as MessageEvent<string>).data) as MainStatus[];
        setState((s) => ({ ...s, mains }));
        // The first report is the baseline; afterwards a default branch turning red or green is a toast.
        const before = previousMains.current;
        previousMains.current = new Map(mains.map((m) => [m.repo, m]));
        if (!before) return;
        for (const main of mains) {
          const prev = before.get(main.repo);
          if (!prev || prev.state === main.state) continue;
          if (main.state === "failure") {
            toasts.add({
              id: `main-${main.repo}`,
              title: `${main.branch} ist rot`,
              description: `${main.repo} · ${main.message}`,
              data: { tone: "failure", url: main.url, linkLabel: "Checks ansehen" } satisfies ToastData,
            });
          } else if (main.state === "success" && prev.state === "failure") {
            toasts.add({
              id: `main-${main.repo}`,
              title: `${main.branch} ist wieder grün`,
              description: `${main.repo} · ${main.message}`,
              data: { tone: "success", url: main.url, linkLabel: "Checks ansehen" } satisfies ToastData,
            });
          }
        }
      });
    }

    function disconnect() {
      clearTimeout(retry);
      source?.close();
      source = null;
    }

    function onVisibility() {
      if (document.hidden) {
        disconnect();
        return;
      }
      connect();
      if (Date.now() - lastFullRefresh > HIDDEN_REFRESH_MS) {
        lastFullRefresh = Date.now();
        router.refresh();
      }
    }

    const fullRefresh = setInterval(() => {
      if (document.hidden) return;
      lastFullRefresh = Date.now();
      router.refresh();
    }, FULL_REFRESH_MS);

    connect();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      disconnect();
      clearInterval(fullRefresh);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [idsKey, router, toasts, login]);

  const value = useMemo<LiveContextValue>(
    () => ({
      ...state,
      dismissNotifications: (ids) =>
        setState((s) => ({
          ...s,
          notifications: ids === null ? [] : (s.notifications ?? []).filter((n) => !ids.includes(n.id)),
        })),
    }),
    [state],
  );
  return <LiveContext.Provider value={value}>{children}</LiveContext.Provider>;
}

type ToastManager = ReturnType<typeof Toast.useToastManager>;

/** Turns the difference between two live states of one item into toasts. */
function notify(
  toasts: ToastManager,
  open: Set<string>,
  item: TrackedItem,
  prev: LiveStatus,
  next: LiveStatus,
  login: string,
) {
  const description = `${item.repo} · ${item.title}`;

  // Pipeline: one toast per PR that follows the run from start to result.
  if (item.kind === "pr" && !item.review) {
    const ciId = `ci-${item.id}`;
    const runs = next.checkRuns ?? [];
    const done = runs.filter((r) => r.state !== "pending").length;
    const progress = runs.length > 0 ? `${done} von ${runs.length} Schritten fertig` : undefined;

    if (next.checks === "pending" && prev.checks !== "pending") {
      toasts.add({ id: ciId, title: "Pipeline läuft", description, data: { tone: "pending", detail: progress, url: item.url } satisfies ToastData });
    } else if (next.checks === "pending" && open.has(ciId)) {
      toasts.update(ciId, { data: { tone: "pending", detail: progress, url: item.url } satisfies ToastData });
    } else if (prev.checks === "pending" && next.checks === "success") {
      // `add` with an existing id updates that toast in place (or shows it again if dismissed).
      toasts.add({ id: ciId, title: "Pipeline grün", description, data: { tone: "success", detail: progress, url: item.url } satisfies ToastData });
    } else if (prev.checks === "pending" && next.checks === "failure") {
      const failed = runs.filter((r) => r.state === "failure");
      toasts.add({
        id: ciId,
        title: "Pipeline fehlgeschlagen",
        description,
        data: {
          tone: "failure",
          detail: failed.length > 0 ? `Fehlgeschlagen: ${failed.map((r) => r.name).join(", ")}` : undefined,
          url: failed.find((r) => r.url)?.url ?? item.url,
          linkLabel: failed.some((r) => r.url) ? "Log öffnen" : undefined,
        } satisfies ToastData,
      });
    }
  }

  // Someone newly requests changes (re-requested reviewers do not count, see changesRequestedBy).
  const newRequesters = (next.changesRequestedBy ?? []).filter((login) => !(prev.changesRequestedBy ?? []).includes(login));
  if (item.kind === "pr" && newRequesters.length > 0) {
    toasts.add({
      id: `review-state-${item.id}`,
      title: "Änderungen angefragt",
      description,
      data: { tone: "failure", detail: `von ${newRequesters.join(", ")}`, url: item.url } satisfies ToastData,
    });
  }

  if (item.kind === "pr" && prev.reviewDecision !== next.reviewDecision) {
    if (next.reviewDecision === "APPROVED") {
      toasts.add({ id: `review-state-${item.id}`, title: "Freigegeben", description, data: { tone: "success", url: item.url } satisfies ToastData });
    }
  }

  if (item.kind === "pr" && !prev.hasConflicts && next.hasConflicts) {
    toasts.add({ id: `conflict-${item.id}`, title: "Merge-Konflikt", description, data: { tone: "warning", url: item.url } satisfies ToastData });
  }

  const c = next.comments;
  if (c.count > prev.comments.count && c.lastAuthor && c.lastAuthor !== login) {
    toasts.add({
      id: `comment-${item.id}-${c.count}`,
      title: `Neuer Kommentar von ${c.lastAuthor}`,
      description,
      data: { tone: "info", detail: c.lastText || undefined, url: c.lastUrl ?? item.url } satisfies ToastData,
    });
  }
}
