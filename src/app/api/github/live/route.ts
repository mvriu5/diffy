import { getAuthOrNull } from "@/lib/auth/context";
import { activeStreams, holdUser } from "@/lib/auth/user-state";
import { getRateBudget } from "@/lib/github";
import { subscribe, subscribePushes, subscribeReauth, subscribeRefresh } from "@/lib/live-poller";
import { getMainStatuses } from "@/lib/pushes";
import { subscribeNotifications } from "@/lib/notifications";

const HEARTBEAT_MS = 20_000;
/** Open tabs per user; more are refused so one account cannot tie up the server. */
const MAX_STREAMS_PER_USER = 12;

/**
 * Server-Sent Events stream with live CI/merge status for the PRs in `?ids=a,b,c`.
 * The server polls GitHub once for all open tabs and only pushes when something changed.
 */
export async function GET(request: Request) {
  // The stream polls GitHub with this user's token, for this user only.
  const auth = await getAuthOrNull();
  if (!auth) return Response.json({ error: "Nicht angemeldet." }, { status: 401 });
  if (activeStreams(auth) >= MAX_STREAMS_PER_USER) {
    return Response.json({ error: "Zu viele offene Tabs." }, { status: 429 });
  }
  const ids = (new URL(request.url).searchParams.get("ids") ?? "")
    .split(",")
    .map((id) => id.trim())
    .filter((id) => /^[\w-]+$/.test(id))
    .slice(0, 300);

  const encoder = new TextEncoder();
  let cleanup = () => {};

  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      const release = holdUser(auth);
      let last = "";
      const send = (chunk: string) => {
        try {
          controller.enqueue(encoder.encode(chunk));
        } catch {
          cleanup();
        }
      };

      let lastRate = "";
      // Remaining GraphQL points, rounded so small changes don't cause a message each poll.
      const sendRate = () => {
        const budget = getRateBudget(auth);
        if (!budget) return;
        const payload = JSON.stringify({ ...budget, remaining: Math.floor(budget.remaining / 10) * 10 });
        if (payload === lastRate) return;
        lastRate = payload;
        send(`event: rate\ndata: ${payload}\n\n`);
      };

      const unsubscribe = subscribe(auth, ids, (status) => {
        sendRate();
        const payload = JSON.stringify(status);
        if (payload === last) return;
        last = payload;
        send(`data: ${payload}\n\n`);
      });
      // New assignment or review request: the page reloads its list.
      const unsubscribeRefresh = subscribeRefresh(auth, () => send(`event: refresh\ndata: {}\n\n`));
      // Token no longer accepted: the page reconnects (the proxy renews it or asks to sign in).
      const unsubscribeReauth = subscribeReauth(auth, () => send(`event: reauth\ndata: {}\n\n`));
      let lastPushes = "";
      let lastMain = "";
      const unsubscribePushes = subscribePushes(auth, (pushes) => {
        const payload = JSON.stringify(pushes);
        if (payload !== lastPushes) {
          lastPushes = payload;
          send(`event: pushes\ndata: ${payload}\n\n`);
        }
        // Default-branch CI comes with the same poll.
        const main = JSON.stringify(getMainStatuses(auth));
        if (main !== lastMain) {
          lastMain = main;
          send(`event: main\ndata: ${main}\n\n`);
        }
      });
      // Unread notifications: the current list on connect, then every change.
      const unsubscribeNotifications = subscribeNotifications(auth, (list) =>
        send(`event: notifications\ndata: ${JSON.stringify(list)}\n\n`),
      );
      const heartbeat = setInterval(() => send(": ping\n\n"), HEARTBEAT_MS);

      cleanup = () => {
        release();
        unsubscribeReauth();
        clearInterval(heartbeat);
        unsubscribe();
        unsubscribePushes();
        unsubscribeRefresh();
        unsubscribeNotifications();
      };
      request.signal.addEventListener("abort", () => {
        cleanup();
        try {
          controller.close();
        } catch {}
      });
      send(": connected\n\n");
    },
    cancel() {
      cleanup();
    },
  });

  return new Response(stream, {
    headers: {
      "Content-Type": "text/event-stream; charset=utf-8",
      "Cache-Control": "no-cache, no-transform",
      Connection: "keep-alive",
    },
  });
}
