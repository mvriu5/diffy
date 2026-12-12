"use client";

import { buttonClass } from "@/components/ui";
import { useTransition } from "react";
import { useRouter } from "next/navigation";
import { Button } from "@base-ui/react/button";
import styles from "./github.module.css";

export function RefreshButton() {
  const router = useRouter();
  const [pending, startTransition] = useTransition();
  const label = pending ? "Aktualisiere…" : "Aktualisieren";

  return (
    <Button
      className={`${buttonClass({ variant: "icon" })} ${pending ? styles.refreshing : ""}`}
      disabled={pending}
      aria-label={label}
      title={label}
      onClick={() => startTransition(() => router.refresh())}
    >
      <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
        <path d="M13.25 8a5.25 5.25 0 1 1-1.54-3.71" />
        <path d="M13.25 2.5v2.75H10.5" />
      </svg>
    </Button>
  );
}
