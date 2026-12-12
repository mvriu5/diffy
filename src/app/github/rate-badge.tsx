"use client";

import { Tip } from "@/components/ui";
import { useRate } from "./live";
import styles from "./github.module.css";

const number = new Intl.NumberFormat("de");
const clock = new Intl.DateTimeFormat("de", { hour: "2-digit", minute: "2-digit" });

/** Remaining GitHub API points: quiet while plenty, amber when low, red when nearly gone. */
export function RateBadge() {
  const rate = useRate();
  if (!rate) return null;
  const share = Math.max(0, Math.min(1, rate.remaining / rate.limit));
  const tone = rate.remaining < 300 ? "danger" : rate.remaining < 1000 ? "warning" : "ok";
  return (
    <Tip
      side="bottom"
      content={
        <>
          GitHub-API: {number.format(rate.remaining)} von {number.format(rate.limit)} Punkten übrig.
          <br />
          Wird um {clock.format(rate.resetAt)} Uhr zurückgesetzt.
        </>
      }
    >
      <span className={styles.rate} data-tone={tone} aria-label={`${rate.remaining} API-Punkte übrig`}>
        <span className={styles.rateMeter} aria-hidden>
          <span style={{ width: `${share * 100}%` }} />
        </span>
        {number.format(rate.remaining)}
      </span>
    </Tip>
  );
}
