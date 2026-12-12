import "server-only";
import type { Auth } from "./auth/context";
import { userState } from "./auth/state";
import { stateFor } from "./auth/user-state";
import { restSend } from "./github-rest";

/** One unread GitHub notification, ready to show. */
export interface Notification {
  id: string;
  /** Why it arrived: mention, comment, review_requested, ci_activity … */
  reason: string;
  /** Issue, PullRequest, Release, CheckSuite, Discussion, Commit … */
  type: string;
  title: string;
  repo: string;
  /** Web page to open (the comment itself when GitHub says which one). */
  url: string;
  updatedAt: string;
}

export interface RawNotification {
  id: string;
  reason: string;
  unread: boolean;
  updated_at: string;
  subject: { title: string; url: string | null; latest_comment_url: string | null; type: string };
  repository: { full_name: string; html_url: string };
}

/** API URL of an issue/PR/commit → its page; CI and other subjects → the repository's matching page. */
function webUrl(raw: RawNotification): string {
  const repoUrl = raw.repository.html_url;
  const api = raw.subject.url;
  if (!api) return raw.subject.type === "CheckSuite" ? `${repoUrl}/actions` : repoUrl;
  const page = api
    .replace(/^https:\/\/api\.github\.com\/repos\//, "https://github.com/")
    .replace(/\/pulls\/(\d+)$/, "/pull/$1")
    .replace(/\/commits\/([0-9a-f]+)$/, "/commit/$1");
  if (raw.subject.type === "Release") return `${repoUrl}/releases`;
  const comment = /\/issues\/comments\/(\d+)$/.exec(raw.subject.latest_comment_url ?? "");
  return comment && /\/(issues|pull)\/\d+$/.test(page) ? `${page}#issuecomment-${comment[1]}` : page;
}

function toNotification(raw: RawNotification): Notification {
  return {
    id: raw.id,
    reason: raw.reason,
    type: raw.subject.type,
    title: raw.subject.title,
    repo: raw.repository.full_name,
    url: webUrl(raw),
    updatedAt: raw.updated_at,
  };
}

type Listener = (list: Notification[]) => void;

/** Per user: their unread list and the open streams listening to it. */
interface NotificationState {
  list: Notification[] | null;
  listeners: Set<Listener>;
  signature: string;
}
const newState = (): NotificationState => ({ list: null, listeners: new Set(), signature: "" });

function publish(state: NotificationState, list: Notification[]) {
  const signature = list.map((n) => `${n.id}@${n.updatedAt}`).join(",");
  state.list = list;
  if (signature === state.signature) return;
  state.signature = signature;
  for (const listener of state.listeners) listener(list);
}

/** Called by the change feed with every (ETag-cached) read of /notifications. */
export async function updateNotifications(raw: RawNotification[]) {
  publish(await userState("notifications", newState), raw.filter((n) => n.unread).map(toNotification));
}

/** Current unread notifications as they arrive; the latest known list comes right away. */
export function subscribeNotifications(auth: Auth, listener: Listener): () => void {
  const state = stateFor(auth, "notifications", newState);
  state.listeners.add(listener);
  if (state.list) listener(state.list);
  return () => state.listeners.delete(listener);
}

/** Marks one thread as read (it leaves the list). */
export async function markNotificationRead(id: string): Promise<void> {
  await restSend("PATCH", `/notifications/threads/${id}`, undefined);
  const state = await userState("notifications", newState);
  if (state.list) publish(state, state.list.filter((n) => n.id !== id));
}

/** Marks everything up to now as read. */
export async function markAllNotificationsRead(): Promise<void> {
  await restSend("PUT", "/notifications", { last_read_at: new Date().toISOString(), read: true });
  publish(await userState("notifications", newState), []);
}
