import { waitForScrollEnd } from "@/lib/scroll-idle";
import { useViewport, VIRTUALIZE_AT } from "@/components/use-viewport";
import { Bone, buttonClass, EmptyState } from "@/components/ui";
import { memo, useCallback, useEffect, useState } from "react";
import { Avatar } from "@base-ui/react/avatar";
import { Collapsible } from "@base-ui/react/collapsible";
import { Toast } from "@base-ui/react/toast";
import type { ToastData } from "@/components/toaster";
import type { RecentRuns, RunJob, WorkflowRun } from "@/lib/ci";
import {
  cancelRun,
  loadRecentRuns,
  loadRunJobs,
  rerunRun,
} from "../github/actions";
import { formatDuration, LogExcerpt, useNow } from "../github/pipeline";
import pipe from "../github/pipeline.module.css";
import styles from "./actions.module.css";

const FAST_MS = 10_000;
const SLOW_MS = 60_000;

/** The user's workflow runs; polls faster while something runs. One run is expanded at a time. */
export function RunList({ initial }: { initial: RecentRuns }) {
  const [data, setData] = useState(initial);
  const [openId, setOpenId] = useState<number | null>(null);
  const [refreshKey, setRefreshKey] = useState(0);
  const running = data.runs.some((r) => r.status !== "completed");
  const now = useNow(running);

  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const delay = running ? FAST_MS : SLOW_MS;
    const tick = async () => {
      await waitForScrollEnd();
      if (!active) return;
      if (document.visibilityState === "visible") {
        const result = await loadRecentRuns();
        await waitForScrollEnd();
        if (!active) return;
        if (!("error" in result)) setData(result);
      }
      timer = setTimeout(tick, delay);
    };
    // A refresh request (after cancelling/re-running) polls right away.
    timer = setTimeout(tick, refreshKey > 0 ? 1500 : delay);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [running, refreshKey]);

  const active = data.runs.filter((r) => r.status !== "completed");
  const done = data.runs.filter((r) => r.status === "completed");
  const onChanged = useCallback(() => setRefreshKey((k) => k + 1), []);
  const row = (run: WorkflowRun) => (
    <RunRow
      key={run.id}
      run={run}
      viewer={data.viewer}
      virtualize={data.runs.length >= VIRTUALIZE_AT}
      now={run.status === "completed" ? Math.floor(now / 60000) * 60000 : now}
      open={openId === run.id}
      setOpenId={setOpenId}
      onChanged={onChanged}
    />
  );

  return (
    <div className={styles.page}>
      {active.length > 0 && (
        <section className={styles.section}>
          <h2 className={styles.sectionTitle}>
            Läuft <span className={styles.count}>{active.length}</span>
          </h2>
          <ul className={styles.list}>{active.map(row)}</ul>
        </section>
      )}

      {done.length === 0 && active.length === 0 && (
        <EmptyState
          icon="inbox"
          title="Keine Runs in den letzten 7 Tagen"
          hint="Sobald du pushst oder einen Workflow startest, erscheint er hier."
        />
      )}
      {done.length === 0 && active.length > 0 && <p className={styles.note}>Noch keine abgeschlossenen Runs.</p>}
      {groupByDay(done, now).map((group) => {
        const failed = group.runs.filter((r) => state(r) === "failure").length;
        return (
          <section key={group.key} className={styles.section}>
            <h2 className={styles.sectionTitle}>
              {group.label}
              <span className={styles.count}>{group.runs.length}</span>
              {failed > 0 && <span className={styles.failedCount}>{failed} fehlgeschlagen</span>}
            </h2>
            <ul className={styles.list}>{group.runs.map(row)}</ul>
          </section>
        );
      })}
    </div>
  );
}

const weekday = new Intl.DateTimeFormat("de", { weekday: "long", day: "numeric", month: "short" });
const clock = new Intl.DateTimeFormat("de", { hour: "2-digit", minute: "2-digit" });

function dayStart(time: number) {
  const d = new Date(time);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

const runTime = (run: WorkflowRun) => Date.parse(run.startedAt ?? run.updatedAt);

/** Finished runs per calendar day: "Heute", "Gestern", then "Montag, 7. Dez.". */
function groupByDay(runs: WorkflowRun[], now: number) {
  const today = dayStart(now);
  const groups = new Map<number, WorkflowRun[]>();
  for (const run of runs) {
    const day = dayStart(runTime(run));
    groups.set(day, [...(groups.get(day) ?? []), run]);
  }
  return [...groups.entries()]
    .sort(([a], [b]) => b - a)
    .map(([day, list]) => ({
      key: day,
      label: day === today ? "Heute" : today - day <= 86_400_000 * 1.5 ? "Gestern" : weekday.format(day),
      runs: list,
    }));
}

/** Today: "vor 12 Minuten"; earlier days already say the day, so just the time. */
function finishedLabel(run: WorkflowRun, now: number) {
  const finished = Date.parse(run.updatedAt);
  return dayStart(finished) === dayStart(now) ? ago(run.updatedAt, now) : `${clock.format(finished)} Uhr`;
}

const EVENTS: Record<string, string> = {
  push: "Push",
  pull_request: "Pull Request",
  pull_request_target: "Pull Request",
  schedule: "Zeitplan",
  workflow_dispatch: "Manuell",
  release: "Release",
  merge_group: "Merge Queue",
  workflow_run: "Workflow",
};

function state(
  run: WorkflowRun,
): "pending" | "success" | "failure" | "neutral" {
  if (run.status !== "completed") return "pending";
  if (run.conclusion === "success") return "success";
  if (
    run.conclusion === "failure" ||
    run.conclusion === "timed_out" ||
    run.conclusion === "startup_failure"
  )
    return "failure";
  return "neutral";
}

const CONCLUSIONS: Record<string, string> = {
  success: "Erfolgreich",
  failure: "Fehlgeschlagen",
  cancelled: "Abgebrochen",
  skipped: "Übersprungen",
  timed_out: "Zeitüberschreitung",
  action_required: "Aktion nötig",
  neutral: "Neutral",
  stale: "Veraltet",
  startup_failure: "Startfehler",
};

const relative = new Intl.RelativeTimeFormat("de", { numeric: "auto" });

function ago(iso: string, now: number) {
  const s = (now - Date.parse(iso)) / 1000;
  if (s < 60) return "gerade eben";
  if (s < 3600) return relative.format(-Math.round(s / 60), "minute");
  if (s < 86_400) return relative.format(-Math.round(s / 3600), "hour");
  return relative.format(-Math.round(s / 86_400), "day");
}

const RunRow = memo(function RunRow({
  virtualize,
  run,
  viewer,
  now,
  open,
  setOpenId,
  onChanged,
}: {
  run: WorkflowRun;
  viewer: string;
  now: number;
  open: boolean;
  virtualize: boolean;
  setOpenId: (id: number | null) => void;
  onChanged: () => void;
}) {
  const toasts = Toast.useToastManager();
  const [busy, setBusy] = useState(false);
  const onOpenChange = (value: boolean) => setOpenId(value ? run.id : null);
  const row = useViewport<HTMLLIElement>(56, virtualize);
  if (!row.visible && !open && !busy) {
    return <li ref={row.ref} className={styles.item} style={{ height: row.height }} aria-hidden />;
  }
  const s = state(run);
  const started = run.startedAt ? Date.parse(run.startedAt) : null;
  const elapsed =
    started !== null
      ? ((s === "pending" ? now : Date.parse(run.updatedAt)) - started) / 1000
      : null;
  const runningNow = s === "pending" && run.status === "in_progress" && elapsed !== null;

  async function act(kind: "cancel" | "rerun") {
    setBusy(true);
    const result =
      kind === "cancel"
        ? await cancelRun(run.repo, run.id)
        : await rerunRun(run.repo, run.id, true);
    setBusy(false);
    toasts.add({
      title:
        "error" in result
          ? "Aktion fehlgeschlagen"
          : kind === "cancel"
            ? "Run wird abgebrochen"
            : "Fehlgeschlagene Jobs neu gestartet",
      description: `${run.repo} · ${run.workflow}`,
      data: {
        tone: "error" in result ? "failure" : "info",
        detail: "error" in result ? result.error : undefined,
        url: run.url,
      } satisfies ToastData,
    });
    onChanged();
  }

  return (
    <li ref={row.ref} className={styles.item}>
      <Collapsible.Root open={open} onOpenChange={onOpenChange}>
        <div
          className={styles.run}
          data-state={s}
          data-open={open || undefined}
          onClick={(event) => {
            // The title opens GitHub and buttons act; anywhere else expands.
            if ((event.target as Element).closest("a, button")) return;
            if (window.getSelection()?.toString()) return;
            onOpenChange(!open);
          }}
        >
          <span
            className={styles.dot}
            data-state={s}
            title={
              s === "pending"
                ? run.status === "queued"
                  ? "Wartet"
                  : "Läuft"
                : (CONCLUSIONS[run.conclusion ?? ""] ?? run.conclusion ?? "")
            }
          />
          <div className={styles.main}>
            <a
              href={run.url}
              target="_blank"
              rel="noreferrer"
              className={styles.title}
            >
              <span className={styles.workflow}>{run.workflow}</span>
              {run.title}
              {run.attempt > 1 && (
                <span className={styles.muted}> · Versuch {run.attempt}</span>
              )}
            </a>
            <div className={styles.meta}>
              <span>{run.repo}</span>
              {run.branch && (
                <code className={styles.branch}>{run.branch}</code>
              )}
              <span>{EVENTS[run.event] ?? run.event}</span>
              {/* Only worth showing when someone else re-ran it. */}
              {run.actor && run.actor.login !== viewer && (
                <span className={styles.actor}>
                  <Avatar.Root className={styles.avatar}>
                    <Avatar.Image
                      src={run.actor.avatarUrl}
                      alt=""
                      width={14}
                      height={14}
                    />
                    <Avatar.Fallback>
                      {run.actor.login.slice(0, 1).toUpperCase()}
                    </Avatar.Fallback>
                  </Avatar.Root>
                  {run.actor.login}
                </span>
              )}
            </div>
          </div>
          <div className={styles.timing}>
            {s === "pending" ? (
              <>
                <span>
                  {run.status === "queued" || run.status === "waiting"
                    ? "wartet"
                    : elapsed !== null
                      ? `läuft seit ${formatDuration(elapsed)}`
                      : "läuft"}
                </span>
                {runningNow && run.estimate && (
                  <Remaining elapsed={elapsed!} estimate={run.estimate} />
                )}
              </>
            ) : (
              <>
                <span>{elapsed !== null ? formatDuration(elapsed) : "–"}</span>
                <span className={styles.muted}>{finishedLabel(run, now)}</span>
              </>
            )}
          </div>
          <div className={styles.actions}>
            {s === "pending" && (
              <button
                type="button"
                className={buttonClass()}
                disabled={busy}
                onClick={() => act("cancel")}
              >
                {busy ? "…" : "Abbrechen"}
              </button>
            )}
            {(s === "failure" || run.conclusion === "cancelled") && (
              <button
                type="button"
                className={buttonClass()}
                disabled={busy}
                onClick={() => act("rerun")}
              >
                {busy ? "…" : "Neu starten"}
              </button>
            )}
          </div>
          <Collapsible.Trigger
            className={styles.expand}
            aria-label="Details anzeigen"
          >
            <svg
              viewBox="0 0 16 16"
              width="14"
              height="14"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden
            >
              <path d="M6 4l4 4-4 4" />
            </svg>
          </Collapsible.Trigger>
          {runningNow && <EstimateBar elapsed={elapsed!} estimate={run.estimate} />}
        </div>
        <Collapsible.Panel className={styles.panel}>
          <RunDetails run={run} now={now} />
        </Collapsible.Panel>
      </Collapsible.Root>
    </li>
  );
});

/** "noch ~1:40 min" until the estimate is reached, then how far past it the run is. */
function Remaining({ elapsed, estimate }: { elapsed: number; estimate: number }) {
  const left = estimate - elapsed;
  const hint = `Geschätzt ~${formatDuration(estimate)} insgesamt (Median der letzten erfolgreichen Runs)`;
  if (left >= 1)
    return (
      <span className={styles.muted} title={hint}>
        noch ~{formatDuration(left)}
      </span>
    );
  return (
    <span className={styles.overrun} title={hint}>
      {formatDuration(-left)} über ~{formatDuration(estimate)}
    </span>
  );
}

/**
 * Yellow bar along the bottom edge that fills up exactly over the estimated duration.
 * Past the estimate it stays full and shimmers; without an estimate it slides indeterminately.
 */
function EstimateBar({ elapsed, estimate }: { elapsed: number; estimate: number | null }) {
  const progress = estimate ? Math.min(1, Math.max(0, elapsed / estimate)) : null;
  return (
    <span
      className={styles.progress}
      data-mode={progress === null ? "unknown" : progress >= 1 ? "overrun" : "estimate"}
      role="progressbar"
      aria-label="Geschätzter Fortschritt"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={progress === null ? undefined : Math.round(progress * 100)}
    >
      <span style={progress === null ? undefined : { transform: `scaleX(${progress})` }} />
    </span>
  );
}

const POLL_JOBS_MS = 5000;

/** Jobs of a run with their steps; a failed job shows its log excerpt. */
function RunDetails({ run, now }: { run: WorkflowRun; now: number }) {
  const [jobs, setJobs] = useState<{ list?: RunJob[]; error?: string } | null>(
    null,
  );
  const running = run.status !== "completed";

  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const load = async () => {
      await waitForScrollEnd();
      if (!active) return;
      const result = await loadRunJobs(run.repo, run.id, run.workflowId);
      await waitForScrollEnd();
      if (!active) return;
      setJobs(
        "error" in result ? { error: result.error } : { list: result.jobs },
      );
      if (running) timer = setTimeout(load, POLL_JOBS_MS);
    };
    void load();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [run.repo, run.id, run.workflowId, running, run.updatedAt]);

  if (!jobs) return <JobsSkeleton />;
  if (jobs.error) return <p className={styles.detailNote}>{jobs.error}</p>;
  const list = jobs.list!;
  if (list.length === 0)
    return <p className={styles.detailNote}>Keine Jobs.</p>;
  const firstFailed = list.find(
    (j) => jobState(j.status, j.conclusion) === "failure",
  );

  return (
    <div className={styles.details}>
      <ul className={pipe.steps}>
        {list.map((job) => (
          <JobRow
            key={job.id}
            job={job}
            repo={run.repo}
            now={now}
            defaultOpen={
              job === firstFailed ||
              (!firstFailed && job.status === "in_progress")
            }
          />
        ))}
      </ul>
    </div>
  );
}

function jobState(
  status: string,
  conclusion: string | null,
): "pending" | "success" | "failure" | "skipped" {
  if (status !== "completed") return "pending";
  if (conclusion === "success") return "success";
  if (
    conclusion === "skipped" ||
    conclusion === "neutral" ||
    conclusion === "cancelled"
  )
    return "skipped";
  return "failure";
}

function timingText(
  state: string,
  startedAt: string | null,
  completedAt: string | null,
  now: number,
  estimate?: number | null,
) {
  const started = startedAt ? Date.parse(startedAt) : null;
  if (state === "pending") {
    if (started === null) return "wartet";
    const text = `läuft seit ${formatDuration((now - started) / 1000)}`;
    return estimate ? `${text} · sonst ~${formatDuration(estimate)}` : text;
  }
  if (started !== null && completedAt)
    return formatDuration((Date.parse(completedAt) - started) / 1000);
  return null;
}

function JobRow({
  job,
  repo,
  now,
  defaultOpen,
}: {
  job: RunJob;
  repo: string;
  now: number;
  defaultOpen: boolean;
}) {
  const state = jobState(job.status, job.conclusion);
  const timing = timingText(
    state,
    job.startedAt,
    job.completedAt,
    now,
    job.estimate,
  );
  const elapsed = job.startedAt
    ? (now - Date.parse(job.startedAt)) / 1000
    : null;

  return (
    <li className={pipe.step} data-state={state}>
      <Collapsible.Root defaultOpen={defaultOpen}>
        <Collapsible.Trigger className={pipe.stepHead}>
          <svg
            className={pipe.chevron}
            viewBox="0 0 16 16"
            width="12"
            height="12"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden
          >
            <path d="M6 4l4 4-4 4" />
          </svg>
          <span className={styles.jobDot} data-state={state} />
          <span className={pipe.stepName}>{job.name}</span>
          {timing && <span className={pipe.stepTime}>{timing}</span>}
          <a
            href={job.url}
            target="_blank"
            rel="noreferrer"
            className={pipe.stepLink}
            onClick={(e) => e.stopPropagation()}
          >
            Log
          </a>
        </Collapsible.Trigger>
        <Collapsible.Panel className={pipe.logPanel}>
          <ol className={styles.stepList}>
            {job.steps.map((step) => {
              const s = jobState(step.status, step.conclusion);
              const t = timingText(s, step.startedAt, step.completedAt, now);
              return (
                <li
                  key={step.number}
                  className={styles.stepItem}
                  data-state={s}
                >
                  <span className={styles.jobDot} data-state={s} />
                  <span className={styles.stepName}>{step.name}</span>
                  {t && <span className={styles.stepTime}>{t}</span>}
                </li>
              );
            })}
          </ol>
          {state === "failure" && <LogExcerpt repo={repo} jobId={job.id} />}
        </Collapsible.Panel>
      </Collapsible.Root>
      {state === "pending" && elapsed !== null && job.estimate && (
        <EstimateBar elapsed={elapsed} estimate={job.estimate} />
      )}
    </li>
  );
}

const RUN_TITLES = ["58%", "44%", "66%", "50%", "38%", "61%"];

/** The run list while it loads: day sections with run rows, from the same classes as RunRow. */
export function RunListSkeleton() {
  let n = 0;
  return (
    <div className={styles.page} aria-busy="true" aria-label="Runs laden">
      {[3, 4].map((rows, s) => (
        <section key={s} className={styles.section}>
          <h2 className={styles.sectionTitle}>
            <Bone width={s === 0 ? 44 : 120} height={12} />
          </h2>
          <ul className={styles.list}>
            {Array.from({ length: rows }, (_, i) => (
              <li key={i} className={styles.item}>
                <RunRowSkeleton title={RUN_TITLES[n++ % RUN_TITLES.length]} />
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

function RunRowSkeleton({ title }: { title: string }) {
  return (
    <div className={`${styles.run} ${styles.skeletonStatic}`}>
      <Bone width={8} circle />
      <div className={styles.main}>
        <span className={styles.skeletonLine} style={{ height: 21 }}>
          <Bone width={72} height={12} />
          <Bone width={title} height={12} />
        </span>
        <span className={styles.skeletonLine} style={{ height: 18 }}>
          <Bone width={110} height={10} />
          <Bone width={84} height={14} radius={4} />
          <Bone width={36} height={10} />
        </span>
      </div>
      <div className={styles.timing}>
        <span className={styles.skeletonLine} style={{ height: 18 }}>
          <Bone width={40} height={10} />
        </span>
        <span className={styles.skeletonLine} style={{ height: 18 }}>
          <Bone width={64} height={10} />
        </span>
      </div>
      <div className={styles.actions} />
      <span className={styles.expand}>
        <Bone width={12} height={12} radius={3} />
      </span>
    </div>
  );
}

/** Jobs of a run while they load: the bordered step list with name and duration. */
function JobsSkeleton() {
  return (
    <div className={styles.details} aria-busy="true" aria-label="Jobs laden">
      <ul className={pipe.steps}>
        {["46%", "34%", "52%"].map((width, i) => (
          <li key={i} className={pipe.step}>
            <div className={`${pipe.stepHead} ${pipe.stepStatic}`}>
              <Bone width={12} height={12} radius={3} />
              <Bone width={8} circle />
              <Bone width={width} height={12} />
              <span className={pipe.stepTime}>
                <Bone width={42} height={10} />
              </span>
              <Bone width={22} height={10} />
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
