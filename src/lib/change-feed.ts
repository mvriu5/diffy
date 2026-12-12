import { waitForScrollEnd } from "./scroll-idle";
import { userState } from "./auth/state";
import { restGet } from "./github-rest";
import { updateNotifications, type RawNotification } from "./notifications";

/**
 * Cheap change detection: the user's event feed and notifications over REST with ETags.
 * An unchanged feed is answered with 304, which costs no rate limit at all, so the
 * expensive GraphQL polls only run when something actually happened.
 */

export interface FeedChanges {
  /** First look: only sets the baseline. */
  first: boolean;
  /** The user's own events moved (push, branch created or deleted, PR opened …). */
  ownActivity: boolean;
  /** New or updated notifications (comments, reviews, CI, mentions …). */
  activity: boolean;
  /** Someone assigned the user or asked for their review: the list itself changes. */
  newWork: boolean;
}

interface RawEvent {
  id: string;
  type: string;
}

const NEW_WORK_REASONS = new Set(["assign", "review_requested"]);
const DEFAULT_POLL_MS = 60_000;

/** Per user: where their feeds stood at the last look. */
interface FeedState {
  login: string | null;
  lastCheck: number;
  pollMs: number;
  eventId: string | null;
  notificationsAt: string | null;
  /** Tokens without notification access (fine-grained, GitHub App) fall back to events only. */
  notificationsOff: boolean;
  initialized: boolean;
}
const feedState = () =>
  userState<FeedState>("change-feed", () => ({
    login: null,
    lastCheck: 0,
    pollMs: DEFAULT_POLL_MS,
    eventId: null,
    notificationsAt: null,
    notificationsOff: false,
    initialized: false,
  }));

const NOTHING: FeedChanges = { first: false, ownActivity: false, activity: false, newWork: false };

/** Looks at both feeds, at most as often as GitHub's X-Poll-Interval allows. */
export async function checkFeeds(): Promise<FeedChanges> {
  const feed = await feedState();
  if (Date.now() - feed.lastCheck < feed.pollMs) return NOTHING;
  feed.lastCheck = Date.now();

  feed.login ??= (await restGet<{ login: string }>("/user")).data.login;
  const first = !feed.initialized;
  let pollSeconds = 0;

  const events = await restGet<RawEvent[]>(`/users/${feed.login}/events?per_page=10`);
  pollSeconds = Math.max(pollSeconds, events.pollInterval ?? 0);
  const topEvent = events.data[0]?.id ?? null;
  const ownActivity = !first && topEvent !== feed.eventId;
  feed.eventId = topEvent;

  let activity = false;
  let newWork = false;
  if (!feed.notificationsOff) {
    try {
      const notes = await restGet<RawNotification[]>("/notifications?per_page=30");
      pollSeconds = Math.max(pollSeconds, notes.pollInterval ?? 0);
      // Same (free when unchanged) read feeds the notification list in the header.
      await waitForScrollEnd();
      await updateNotifications(notes.data);
      const latest = notes.data.reduce<string | null>((max, n) => (!max || n.updated_at > max ? n.updated_at : max), null);
      if (!first && latest && latest !== feed.notificationsAt) {
        activity = true;
        const since = feed.notificationsAt;
        newWork = notes.data.some((n) => (!since || n.updated_at > since) && NEW_WORK_REASONS.has(n.reason));
      }
      if (latest) feed.notificationsAt = latest;
    } catch {
      feed.notificationsOff = true;
    }
  }

  feed.pollMs = Math.max(DEFAULT_POLL_MS, pollSeconds * 1000);
  feed.initialized = true;
  return { first, ownActivity, activity, newWork };
}
