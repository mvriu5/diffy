"use client";

import { useState, useSyncExternalStore, type ReactNode } from "react";
import { Collapsible } from "@base-ui/react/collapsible";
import { Banner, Button, buttonClass, CloseIcon } from "@/components/ui";
import type { MainStatus, RecentPush } from "@/lib/pushes";
import { CreatePrDialog } from "./create-pr-dialog";
import { useMainStatuses, useRecentPushes } from "./live";
import styles from "./notices.module.css";

const STORAGE_KEY = "dashboard:dismissed-pushes";

/**
 * Dismissed notices, per branch head or failing commit: a newer push or another red
 * commit shows the notice again.
 */
const dismissedStore = {
  listeners: new Set<() => void>(),
  read(): string {
    return typeof localStorage === "undefined" ? "[]" : (localStorage.getItem(STORAGE_KEY) ?? "[]");
  },
  add(key: string) {
    const list = (JSON.parse(this.read()) as string[]).filter((k) => k !== key).slice(-80);
    localStorage.setItem(STORAGE_KEY, JSON.stringify([...list, key]));
    this.listeners.forEach((l) => l());
  },
  subscribe(listener: () => void) {
    dismissedStore.listeners.add(listener);
    return () => dismissedStore.listeners.delete(listener);
  },
};

const pushKey = (push: RecentPush) => `${push.repo}#${push.branch}@${push.head}`;
const mainKey = (main: MainStatus) => `main:${main.repo}@${main.sha}`;

const relative = new Intl.RelativeTimeFormat("de", { numeric: "auto" });

function ago(iso: string) {
  const minutes = Math.round((Date.now() - Date.parse(iso)) / 60_000);
  return minutes < 1 ? "gerade eben" : relative.format(-minutes, "minute");
}

interface Notice {
  key: string;
  tone: "danger" | "warning";
  summary: string;
  render: () => ReactNode;
}

/**
 * Notices above the list: red default branches and recent pushes without a PR.
 * One notice is shown as is; several collapse into a single line that expands.
 */
export function Notices() {
  const pushes = useRecentPushes();
  const mains = useMainStatuses();
  const dismissedRaw = useSyncExternalStore(
    (l) => dismissedStore.subscribe(l),
    () => dismissedStore.read(),
    () => "[]",
  );
  const [creating, setCreating] = useState<RecentPush | null>(null);
  const [expanded, setExpanded] = useState(false);
  const dismissed = new Set(JSON.parse(dismissedRaw) as string[]);

  const dismiss = (key: string) => (
    <Button variant="icon" onClick={() => dismissedStore.add(key)} aria-label="Ausblenden" title="Ausblenden">
      <CloseIcon />
    </Button>
  );

  const notices: Notice[] = [
    ...mains
      .filter((m) => m.state === "failure" && !dismissed.has(mainKey(m)))
      .map(
        (main): Notice => ({
          key: mainKey(main),
          tone: "danger",
          summary: `${main.branch} in ${main.repo.split("/")[1]} ist rot`,
          render: () => (
            <Banner
              tone="danger"
              icon={<span className={styles.redDot} />}
              actions={
                <>
                  <a href={main.url} target="_blank" rel="noreferrer" className={buttonClass()}>
                    Checks ansehen
                  </a>
                  {dismiss(mainKey(main))}
                </>
              }
            >
              <code>{main.branch}</code> in <strong>{main.repo}</strong> ist rot
              {main.message && <> · {main.message}</>}
            </Banner>
          ),
        }),
      ),
    ...pushes
      .filter((p) => !dismissed.has(pushKey(p)))
      .map(
        (push): Notice => ({
          key: pushKey(push),
          tone: "warning",
          summary: `${push.branch} gepusht`,
          render: () => (
            <Banner
              icon={<BranchIcon />}
              actions={
                <>
                  <Button variant="primary" onClick={() => setCreating(push)}>
                    Pull Request erstellen
                  </Button>
                  {dismiss(pushKey(push))}
                </>
              }
            >
              <code>{push.branch}</code> in <strong>{push.repo}</strong> wurde{" "}
              <time dateTime={push.pushedAt}>{ago(push.pushedAt)}</time> gepusht
            </Banner>
          ),
        }),
      ),
  ];

  const dialog = (
    <CreatePrDialog
      key={creating ? pushKey(creating) : "closed"}
      push={creating}
      onClose={() => setCreating(null)}
      onCreated={(push) => {
        dismissedStore.add(pushKey(push));
        setCreating(null);
      }}
    />
  );

  if (notices.length === 0) return dialog;
  if (notices.length === 1) {
    return (
      <div className={styles.notices}>
        {notices[0].render()}
        {dialog}
      </div>
    );
  }

  const danger = notices.some((n) => n.tone === "danger");
  return (
    <Collapsible.Root open={expanded} onOpenChange={setExpanded} className={styles.notices}>
      <Collapsible.Trigger className={styles.summary} data-tone={danger ? "danger" : "warning"}>
        <BellIcon />
        <span className={styles.summaryCount}>{notices.length} Hinweise</span>
        <span className={styles.summaryText}>{notices.map((n) => n.summary).join(" · ")}</span>
        <span className={styles.summaryToggle}>
          {expanded ? "Ausblenden" : "Anzeigen"}
          <ChevronIcon />
        </span>
      </Collapsible.Trigger>
      <Collapsible.Panel className={styles.panel}>
        <div className={styles.list}>
          {notices.map((n) => (
            <div key={n.key}>{n.render()}</div>
          ))}
        </div>
      </Collapsible.Panel>
      {dialog}
    </Collapsible.Root>
  );
}

function BranchIcon() {
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
      <circle cx="4.5" cy="3.5" r="1.75" />
      <circle cx="4.5" cy="12.5" r="1.75" />
      <circle cx="11.5" cy="5" r="1.75" />
      <path d="M4.5 5.25v5.5M11.5 6.75c0 3-7 2-7 4" />
    </svg>
  );
}

function BellIcon() {
  return (
    <svg className={styles.summaryIcon} viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M4 11V7a4 4 0 0 1 8 0v4l1 1.5H3L4 11zM6.5 14h3" />
    </svg>
  );
}

function ChevronIcon() {
  return (
    <svg className={styles.chevron} viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M4 6l4 4 4-4" />
    </svg>
  );
}
