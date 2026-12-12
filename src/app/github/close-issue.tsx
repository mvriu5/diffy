"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import { Menu } from "@base-ui/react/menu";
import { Toast } from "@base-ui/react/toast";
import { buttonClass } from "@/components/ui";
import type { ToastData } from "@/components/toaster";
import type { Item } from "@/lib/github";
import type { CloseReason } from "@/lib/issue-state";
import { closeItemAction, reopenItemAction } from "./actions";
import { useList } from "./list-context";
import styles from "./github.module.css";

const REASONS: { value: CloseReason; label: string; hint: string }[] = [
  { value: "COMPLETED", label: "Als erledigt schließen", hint: "Fertig, behoben oder umgesetzt" },
  { value: "NOT_PLANNED", label: "Als nicht geplant schließen", hint: "Wird nicht gemacht, veraltet oder doppelt" },
];

/**
 * Closes an issue (choosing GitHub's reason) or a pull request (without merging);
 * the row fades out and the toast can undo it.
 */
export function CloseButton({ item }: { item: Item }) {
  const router = useRouter();
  const toasts = Toast.useToastManager();
  const { hide, show } = useList();
  const [busy, setBusy] = useState(false);
  const noun = item.kind === "pr" ? "Pull Request" : "Issue";

  async function close(reason: CloseReason) {
    setBusy(true);
    const result = await closeItemAction(item.id, item.kind, reason);
    setBusy(false);
    if ("error" in result) {
      toasts.add({
        title: `${noun} #${item.number} nicht geschlossen`,
        description: result.error,
        data: { tone: "failure" } satisfies ToastData,
      });
      return;
    }
    hide(item.id);
    router.refresh();
    const id = toasts.add({
      timeout: 8000,
      title: `${noun} #${item.number} geschlossen`,
      description: item.kind === "pr" ? item.title : `${reason === "COMPLETED" ? "Erledigt" : "Nicht geplant"} · ${item.title}`,
      data: { tone: "success", url: item.url } satisfies ToastData,
      actionProps: {
        children: "Rückgängig",
        onClick: async () => {
          toasts.close(id);
          const undo = await reopenItemAction(item.id, item.kind);
          if ("error" in undo) {
            toasts.add({
              title: `${noun} #${item.number} nicht wieder geöffnet`,
              description: undo.error,
              data: { tone: "failure", url: item.url } satisfies ToastData,
            });
            return;
          }
          show(item.id);
          router.refresh();
        },
      },
    });
  }

  // A PR has no reason to pick: one click, undo in the toast.
  if (item.kind === "pr") {
    return (
      <button type="button" className={buttonClass()} disabled={busy} onClick={() => void close("COMPLETED")}>
        <ClosedPrIcon />
        {busy ? "Wird geschlossen…" : "Schließen"}
      </button>
    );
  }

  return (
    <span className={styles.closeTrigger}>
      <Menu.Root>
        <Menu.Trigger className={buttonClass()} disabled={busy}>
          <ClosedIcon />
          {busy ? "Wird geschlossen…" : "Schließen"}
          <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M4 6l4 4 4-4" />
          </svg>
        </Menu.Trigger>
        <Menu.Portal>
          <Menu.Positioner side="bottom" align="end" sideOffset={6} className={styles.menuPositioner}>
            <Menu.Popup className={styles.menuPopup}>
              {REASONS.map((reason) => (
                <Menu.Item key={reason.value} className={styles.menuItem} onClick={() => void close(reason.value)}>
                  <span className={reason.value === "COMPLETED" ? styles.closedDone : styles.closedSkip} aria-hidden>
                    {reason.value === "COMPLETED" ? <ClosedIcon /> : <SkipIcon />}
                  </span>
                  <span className={styles.menuItemText}>
                    {reason.label}
                    <span className={styles.menuItemHint}>{reason.hint}</span>
                  </span>
                </Menu.Item>
              ))}
            </Menu.Popup>
          </Menu.Positioner>
        </Menu.Portal>
      </Menu.Root>
    </span>
  );
}

function ClosedIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <circle cx="8" cy="8" r="6.25" />
      <path d="M5.5 8.25l1.75 1.75 3.25-3.5" />
    </svg>
  );
}

function ClosedPrIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
      <circle cx="4.5" cy="3.5" r="1.5" />
      <circle cx="4.5" cy="12.5" r="1.5" />
      <circle cx="11.5" cy="12.5" r="1.5" />
      <path d="M4.5 5v6M10 3l3 3M13 3l-3 3M11.5 8.5V11" />
    </svg>
  );
}

function SkipIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
      <circle cx="8" cy="8" r="6.25" />
      <path d="M4.25 11.75l7.5-7.5" />
    </svg>
  );
}
