"use client";

import { Avatar } from "@base-ui/react/avatar";
import { Popover } from "@base-ui/react/popover";
import type { ContributionCalendar, Viewer } from "@/lib/github";
import styles from "./profile.module.css";

export function ProfileBadge({ viewer, canSignOut = true }: { viewer: Viewer; canSignOut?: boolean }) {
  return (
    <Popover.Root>
      <Popover.Trigger className={styles.trigger}>
        <Avatar.Root className={styles.avatar}>
          <Avatar.Image src={viewer.avatarUrl} alt="" width={20} height={20} />
          <Avatar.Fallback className={styles.fallback}>{viewer.login.slice(0, 1).toUpperCase()}</Avatar.Fallback>
        </Avatar.Root>
        <span>@{viewer.login}</span>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={8} className={styles.positioner}>
          <Popover.Popup className={styles.popup}>
            <div className={styles.head}>
              <Avatar.Root className={styles.avatarLarge}>
                <Avatar.Image src={viewer.avatarUrl} alt="" width={40} height={40} />
                <Avatar.Fallback className={styles.fallback}>{viewer.login.slice(0, 1).toUpperCase()}</Avatar.Fallback>
              </Avatar.Root>
              <div>
                <Popover.Title className={styles.name}>{viewer.name ?? viewer.login}</Popover.Title>
                <a href={viewer.url} target="_blank" rel="noreferrer" className={styles.login}>
                  @{viewer.login}
                </a>
              </div>
            </div>
            <Popover.Description className={styles.total}>
              {viewer.contributions.total.toLocaleString("de")} Beiträge im letzten Jahr
            </Popover.Description>
            <Heatmap calendar={viewer.contributions} />
            {canSignOut && (
              // A plain form POST: the sign-out route only accepts it from this site.
              <form method="post" action="/auth/logout" className={styles.signOut}>
                <button type="submit" className={styles.signOutButton}>
                  <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
                    <path d="M6 2.75H3.75a1 1 0 0 0-1 1v8.5a1 1 0 0 0 1 1H6M10.5 11l3-3-3-3M13.25 8H6" />
                  </svg>
                  Abmelden
                </button>
              </form>
            )}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

const monthFormat = new Intl.DateTimeFormat("de", { month: "short" });
const dayFormat = new Intl.DateTimeFormat("de", { day: "numeric", month: "long", year: "numeric" });

function Heatmap({ calendar }: { calendar: ContributionCalendar }) {
  // Label a month above the first week that starts in it.
  const months = calendar.weeks.map((week, i) => {
    const first = new Date(week[0].date);
    const prev = i > 0 ? new Date(calendar.weeks[i - 1][0].date) : null;
    return !prev || prev.getMonth() !== first.getMonth() ? monthFormat.format(first).replace(".", "") : null;
  });

  return (
    <div className={styles.heatmap}>
      <div className={styles.weekdays} aria-hidden>
        <span />
        <span>Mo</span>
        <span />
        <span>Mi</span>
        <span />
        <span>Fr</span>
        <span />
      </div>
      <div className={styles.scroll}>
        <div className={styles.months} aria-hidden>
          {months.map((m, i) => (
            <span key={i}>{i < calendar.weeks.length - 2 ? m : null}</span>
          ))}
        </div>
        <div className={styles.grid}>
          {calendar.weeks.map((week, i) => (
            <div key={i} className={styles.week}>
              {week.map((day) => (
                <span
                  key={day.date}
                  className={styles.day}
                  data-level={day.level}
                  style={{ gridRow: day.weekday + 1 }}
                  title={`${day.count === 0 ? "Keine" : day.count} ${day.count === 1 ? "Beitrag" : "Beiträge"} am ${dayFormat.format(new Date(day.date))}`}
                />
              ))}
            </div>
          ))}
        </div>
        <div className={styles.legend} aria-hidden>
          <span>Weniger</span>
          {[0, 1, 2, 3, 4].map((l) => (
            <span key={l} className={styles.day} data-level={l} />
          ))}
          <span>Mehr</span>
        </div>
      </div>
    </div>
  );
}
