"use client";

import type { ReactNode } from "react";
import { EmptyState } from "@/components/ui";
import { useList, type ListFilter } from "./list-context";
import styles from "./github.module.css";

/** A count in the summary line that narrows the list to that kind; clicking again shows all. */
export function FilterButton({ value, children }: { value: Exclude<ListFilter, "all">; children: ReactNode }) {
  const { filter, setFilter } = useList();
  const active = filter === value;
  return (
    <button
      type="button"
      className={styles.filterButton}
      aria-pressed={active}
      onClick={() => setFilter(active ? "all" : value)}
      title={active ? "Filter aufheben" : "Nur diese anzeigen"}
    >
      {children}
      {active && (
        <svg viewBox="0 0 16 16" width="10" height="10" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden>
          <path d="M4 4l8 8M12 4l-8 8" />
        </svg>
      )}
    </button>
  );
}

const EMPTY: Record<Exclude<ListFilter, "all">, { title: string; hint: string }> = {
  issues: { title: "Keine Issues", hint: "Dir sind gerade keine offenen Issues zugewiesen." },
  prs: { title: "Keine Pull Requests", hint: "Dir sind gerade keine offenen Pull Requests zugewiesen." },
  reviews: { title: "Keine Reviews offen", hint: "Niemand wartet gerade auf dein Review." },
};

/** Shown when the active filter leaves nothing. */
export function FilterEmpty({ counts }: { counts: Record<Exclude<ListFilter, "all">, number> }) {
  const { filter, setFilter } = useList();
  if (filter === "all" || counts[filter] > 0) return null;
  return (
    <EmptyState
      title={EMPTY[filter].title}
      hint={EMPTY[filter].hint}
      action={
        <button type="button" className={styles.filterReset} onClick={() => setFilter("all")}>
          Alle anzeigen
        </button>
      }
    />
  );
}
