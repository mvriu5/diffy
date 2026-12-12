"use client";

import type { Item } from "@/lib/github";
import { useNow, useRunEstimates } from "./pipeline";
import styles from "./github.module.css";

const SIZE = 12;
const STROKE = 2;
const RADIUS = (SIZE - STROKE) / 2;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

/**
 * Running CI as a ring that fills up: progress of the job expected to finish last,
 * from typical durations of earlier runs. Without an estimate it spins.
 */
export function CiProgress({ item }: { item: Item }) {
  const pending = item.checkRuns.filter((r) => r.state === "pending");
  const runIds = [...new Set(pending.map((r) => r.runId).filter((id): id is number => id !== null))];
  const estimates = useRunEstimates(item.repo, runIds);
  const now = useNow(true);

  let progress: number | null = null;
  let latestEnd = 0;
  for (const run of pending) {
    if (!run.startedAt || !run.runId) continue;
    const estimate = estimates[run.runId]?.jobs[run.name] ?? estimates[run.runId]?.run;
    if (!estimate) continue;
    const started = Date.parse(run.startedAt);
    const end = started + estimate * 1000;
    if (end > latestEnd) {
      latestEnd = end;
      progress = Math.min(0.97, Math.max(0.03, (now - started) / (estimate * 1000)));
    }
  }

  const remaining = latestEnd > now ? Math.round((latestEnd - now) / 60_000) : null;
  return (
    <svg
      className={`${styles.ciRing} ${progress === null ? styles.ciRingSpin : ""}`}
      viewBox={`0 0 ${SIZE} ${SIZE}`}
      width={SIZE}
      height={SIZE}
      role="img"
      aria-label={remaining !== null ? `Pipeline läuft, noch etwa ${remaining} min` : "Pipeline läuft"}
    >
      <circle cx={SIZE / 2} cy={SIZE / 2} r={RADIUS} className={styles.ciRingTrack} strokeWidth={STROKE} fill="none" />
      <circle
        cx={SIZE / 2}
        cy={SIZE / 2}
        r={RADIUS}
        className={styles.ciRingValue}
        strokeWidth={STROKE}
        fill="none"
        strokeLinecap="round"
        strokeDasharray={CIRCUMFERENCE}
        strokeDashoffset={CIRCUMFERENCE * (1 - (progress ?? 0.25))}
        transform={`rotate(-90 ${SIZE / 2} ${SIZE / 2})`}
      />
    </svg>
  );
}
