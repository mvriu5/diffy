"use client";

import type { ReactNode } from "react";
import { Toast } from "@base-ui/react/toast";
import styles from "./toaster.module.css";

export type ToastTone = "pending" | "success" | "failure" | "warning" | "info";

export interface ToastData {
  tone: ToastTone;
  /** Extra line, e.g. pipeline progress or a comment excerpt. */
  detail?: string;
  url?: string;
  linkLabel?: string;
}

/**
 * App-wide toasts, bottom right. They never time out: every toast stays until the user
 * dismisses it (close button or swipe), so nothing is missed while looking elsewhere.
 */
export function Toaster({ children }: { children: ReactNode }) {
  return (
    <Toast.Provider timeout={0} limit={6}>
      {children}
      <Toast.Portal>
        <Toast.Viewport className={styles.viewport}>
          <ToastList />
        </Toast.Viewport>
      </Toast.Portal>
    </Toast.Provider>
  );
}

function ToastList() {
  const { toasts, close } = Toast.useToastManager();
  return (
    <>
      {toasts.length > 1 && (
        <button type="button" className={styles.clearAll} onClick={() => close()}>
          Alle schließen
        </button>
      )}
      {toasts.map((toast) => {
        const data = (toast.data ?? { tone: "info" }) as ToastData;
        return (
          <Toast.Root key={toast.id} toast={toast} className={styles.toast} data-tone={data.tone}>
            <Toast.Content className={styles.content}>
              <span className={styles.indicator} aria-hidden />
              <div className={styles.text}>
                <Toast.Title className={styles.title} />
                <Toast.Description className={styles.description} />
                {data.detail && <p className={styles.detail}>{data.detail}</p>}
                {data.url && (
                  <a href={data.url} target="_blank" rel="noreferrer" className={styles.link}>
                    {data.linkLabel ?? "Auf GitHub öffnen"}
                  </a>
                )}
                <Toast.Action className={styles.action} />
              </div>
              <Toast.Close className={styles.close} aria-label="Schließen">
                <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
                  <path d="M4 4l8 8M12 4l-8 8" />
                </svg>
              </Toast.Close>
            </Toast.Content>
          </Toast.Root>
        );
      })}
    </>
  );
}
