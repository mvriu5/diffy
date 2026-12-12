"use client";

import { useState } from "react";
import { Popover } from "@base-ui/react/popover";
import { Toast } from "@base-ui/react/toast";
import { buttonClass, EmptyState } from "@/components/ui";
import type { ToastData } from "@/components/toaster";
import type { Notification } from "@/lib/notifications";
import { markNotificationsReadAction } from "./actions";
import { useNotifications } from "./live";
import styles from "./notifications.module.css";

/** GitHub fetches at most this many per poll; a full page means "at least". */
const PAGE = 30;

const REASONS: Record<string, string> = {
  assign: "Zugewiesen",
  author: "Dein Beitrag",
  comment: "Kommentar",
  ci_activity: "CI",
  invitation: "Einladung",
  manual: "Abonniert",
  member_feature_requested: "Feature-Anfrage",
  mention: "Erwähnt",
  review_requested: "Review angefragt",
  security_alert: "Sicherheitswarnung",
  security_advisory_credit: "Sicherheitshinweis",
  state_change: "Status geändert",
  subscribed: "Beobachtet",
  team_mention: "Team erwähnt",
  approval_requested: "Freigabe angefragt",
};

const relative = new Intl.RelativeTimeFormat("de", { numeric: "auto" });

function ago(iso: string, now: number) {
  const minutes = Math.round((now - Date.parse(iso)) / 60_000);
  if (minutes < 1) return "gerade eben";
  if (minutes < 60) return relative.format(-minutes, "minute");
  const hours = Math.round(minutes / 60);
  if (hours < 24) return relative.format(-hours, "hour");
  return relative.format(-Math.round(hours / 24), "day");
}

/**
 * Bell in the header with the unread GitHub notifications (mentions, comments,
 * reviews, CI …). Live via the page's stream; opening one marks it read.
 */
export function NotificationsButton() {
  const { notifications, dismiss } = useNotifications();
  const toasts = Toast.useToastManager();
  const [now, setNow] = useState(0);
  const list = notifications ?? [];
  const count = list.length;
  const label = count >= PAGE ? `${PAGE}+` : String(count);

  async function markRead(ids: string[] | null) {
    const removed = ids === null ? list : list.filter((n) => ids.includes(n.id));
    dismiss(ids);
    const results = await Promise.all((ids ?? [null]).map((id) => markNotificationsReadAction(id)));
    const failed = results.find((r) => "error" in r);
    if (failed && "error" in failed) {
      toasts.add({
        title: removed.length === 1 ? "Nicht als gelesen markiert" : "Nicht alle als gelesen markiert",
        description: failed.error,
        data: { tone: "failure" } satisfies ToastData,
      });
    }
  }

  return (
    <Popover.Root onOpenChange={(open) => open && setNow(Date.now())}>
      <Popover.Trigger
        className={`${buttonClass({ variant: "icon" })} ${styles.trigger}`}
        aria-label={count > 0 ? `Benachrichtigungen (${label} ungelesen)` : "Benachrichtigungen"}
        title="Benachrichtigungen"
      >
        <BellIcon />
        {count > 0 && <span className={styles.badge}>{label}</span>}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={8} className={styles.positioner}>
          <Popover.Popup className={styles.popup}>
            <div className={styles.head}>
              <Popover.Title className={styles.title}>Benachrichtigungen</Popover.Title>
              {count > 0 && (
                <button type="button" className={styles.allRead} onClick={() => void markRead(null)}>
                  Alle gelesen
                </button>
              )}
            </div>
            {notifications === null ? (
              <p className={styles.note}>Lädt …</p>
            ) : count === 0 ? (
              <div className={styles.empty}>
                <EmptyState compact icon="check" title="Alles gelesen" />
              </div>
            ) : (
              <ul className={styles.list}>
                {list.map((n) => (
                  <NotificationRow key={n.id} notification={n} now={now} onRead={() => void markRead([n.id])} />
                ))}
              </ul>
            )}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

function NotificationRow({ notification: n, now, onRead }: { notification: Notification; now: number; onRead: () => void }) {
  return (
    <li className={styles.row}>
      <a
        href={n.url}
        target="_blank"
        rel="noreferrer"
        className={styles.link}
        // Opening it on GitHub reads it: drop it here too.
        onClick={onRead}
      >
        <span className={styles.icon} data-type={n.type} aria-hidden>
          <TypeIcon type={n.type} />
        </span>
        <span className={styles.text}>
          <span className={styles.subject}>{n.title}</span>
          <span className={styles.meta}>
            {n.repo} · <span className={styles.reason} data-reason={n.reason}>{REASONS[n.reason] ?? n.reason}</span>
            {now > 0 && <> · {ago(n.updatedAt, now)}</>}
          </span>
        </span>
      </a>
      <button type="button" className={styles.read} onClick={onRead} aria-label="Als gelesen markieren" title="Als gelesen markieren">
        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M3.5 8.5l3 3 6-7" />
        </svg>
      </button>
    </li>
  );
}

function BellIcon() {
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M4 11.5V7a4 4 0 0 1 8 0v4.5l1 1.25H3l1-1.25Z" />
      <path d="M6.5 14a1.5 1.5 0 0 0 3 0" />
    </svg>
  );
}

function TypeIcon({ type }: { type: string }) {
  const common = { viewBox: "0 0 16 16", width: 14, height: 14, fill: "none", stroke: "currentColor", strokeWidth: 1.5, strokeLinecap: "round" as const, strokeLinejoin: "round" as const };
  switch (type) {
    case "PullRequest":
      return (
        <svg {...common}>
          <circle cx="4.5" cy="3.5" r="1.5" />
          <circle cx="4.5" cy="12.5" r="1.5" />
          <circle cx="11.5" cy="12.5" r="1.5" />
          <path d="M4.5 5v6M11.5 11V6.5a2 2 0 0 0-2-2H7.5M9 3l-1.5 1.5L9 6" />
        </svg>
      );
    case "CheckSuite":
    case "WorkflowRun":
      return (
        <svg {...common}>
          <circle cx="8" cy="8" r="6.25" />
          <path d="M6.5 5.5l4 2.5-4 2.5Z" />
        </svg>
      );
    case "Release":
      return (
        <svg {...common}>
          <path d="M2.5 8.5l6-6h5v5l-6 6Z" />
          <circle cx="10.75" cy="5.25" r="0.75" />
        </svg>
      );
    case "Discussion":
      return (
        <svg {...common}>
          <path d="M2.5 3.5h8v6h-5l-3 2.5Z" />
          <path d="M10.5 6h3v6l-2-1.5h-4.5" />
        </svg>
      );
    default:
      return (
        <svg {...common}>
          <circle cx="8" cy="8" r="6.25" />
          <circle cx="8" cy="8" r="1" fill="currentColor" />
        </svg>
      );
  }
}
