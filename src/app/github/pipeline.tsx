import { isScrolling } from "@/lib/scroll-idle";
import { Bone, buttonClass } from "@/components/ui";
import { useEffect, useState } from "react";
import { Collapsible } from "@base-ui/react/collapsible";
import { Toast } from "@base-ui/react/toast";
import type { ToastData } from "@/components/toaster";
import type { JobLog, WorkflowEstimate } from "@/lib/ci";
import type { CheckRun, Item } from "@/lib/github";
import { cancelRun, loadJobLog, loadRunEstimates, rerunRun } from "./actions";
import { copyText } from "./item-details";
import gh from "./github.module.css";
import styles from "./pipeline.module.css";

const ORDER: Record<CheckRun["state"], number> = { failure: 0, pending: 1, success: 2, skipped: 3 };

/** Job logs and workflow estimates survive collapsing the item. */
import { withTimeout } from "@/lib/timeout";

const logCache = new Map<string, Promise<JobLog>>();
const estimateCache = new Map<number, WorkflowEstimate>();

function fetchLog(repo: string, jobId: number): Promise<JobLog> {
  const key = `${repo}#${jobId}`;
  if (!logCache.has(key)) {
    const load = withTimeout(loadJobLog(repo, jobId)).then((r) => {
      if ("error" in r) throw new Error(r.error);
      return r.log;
    });
    load.catch(() => logCache.delete(key));
    logCache.set(key, load);
  }
  return logCache.get(key)!;
}

const estimateLoads = new Map<string, Promise<void>>();

/**
 * Typical durations of the given workflow runs, shared by the pipeline tab and the
 * progress ring in the list. Each run is asked for once (REST, ETag-cached).
 */
export function useRunEstimates(repo: string, runIds: number[]): Record<number, WorkflowEstimate> {
  const pick = () => Object.fromEntries(runIds.filter((id) => estimateCache.has(id)).map((id) => [id, estimateCache.get(id)!]));
  const [estimates, setEstimates] = useState<Record<number, WorkflowEstimate>>(pick);
  const missing = runIds.filter((id) => !estimateCache.has(id)).join(",");

  useEffect(() => {
    if (!missing) return;
    let active = true;
    const key = `${repo}:${missing}`;
    let load = estimateLoads.get(key);
    if (!load) {
      load = withTimeout(loadRunEstimates(repo, missing.split(",").map(Number))).then((result) => {
        if ("error" in result) return;
        for (const [id, value] of Object.entries(result.estimates)) estimateCache.set(Number(id), value);
      });
      load.catch(() => undefined).finally(() => estimateLoads.delete(key));
      estimateLoads.set(key, load);
    }
    load.then(
      () => {
        if (!active) return;
        setEstimates((prev) => {
          const next = { ...prev };
          for (const id of missing.split(",").map(Number)) if (estimateCache.has(id)) next[id] = estimateCache.get(id)!;
          return next;
        });
      },
      () => undefined,
    );
    return () => {
      active = false;
    };
  }, [missing, repo]);

  return estimates;
}

/** Seconds as "45 s", "3:07 min", "1 h 12 min". */
export function formatDuration(total: number) {
  const s = Math.round(total);
  if (s < 60) return `${s} s`;
  if (s < 3600) return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")} min`;
  return `${Math.floor(s / 3600)} h ${Math.round((s % 3600) / 60)} min`;
}

/** Re-renders every second while something is running. */
export function useNow(active: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    const timer = setInterval(() => { if (!isScrolling()) setNow(Date.now()); }, 1000);
    return () => clearInterval(timer);
  }, [active]);
  return now;
}

export function PipelinePanel({ item }: { item: Item }) {
  const toasts = Toast.useToastManager();
  const runs = [...item.checkRuns].sort((a, b) => ORDER[a.state] - ORDER[b.state] || a.name.localeCompare(b.name));
  const failed = runs.filter((r) => r.state === "failure");
  const pending = runs.filter((r) => r.state === "pending");
  const actionRuns = (list: CheckRun[]) => [...new Set(list.map((r) => r.runId).filter((id): id is number => id !== null))];
  const failedRunIds = actionRuns(failed);
  const pendingRunIds = actionRuns(pending);
  const allRunIds = actionRuns(runs);

  const now = useNow(pending.length > 0);
  const estimates = useRunEstimates(item.repo, pendingRunIds);
  const [busy, setBusy] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);

  async function act(label: string, runIds: number[], run: (id: number) => ReturnType<typeof rerunRun>, success: string) {
    setBusy(label);
    const results = await Promise.all(runIds.map(run));
    setBusy(null);
    const error = results.find((r): r is { error: string } => "error" in r);
    toasts.add({
      title: error ? `${label} fehlgeschlagen` : success,
      description: `${item.repo} · ${item.title}`,
      data: { tone: error ? "failure" : "info", detail: error?.error, url: item.url } satisfies ToastData,
    });
  }

  async function copyPrompt() {
    setBusy("prompt");
    const logs = await Promise.all(
      failed.slice(0, 3).map(async (run) => ({
        run,
        log: run.jobId ? await fetchLog(item.repo, run.jobId).catch(() => null) : null,
      })),
    );
    setBusy(null);
    setCopied(await copyText(fixPrompt(item, failed, logs)));
  }

  if (runs.length === 0) return <p className={gh.noBody}>Keine Pipeline-Schritte für den letzten Commit.</p>;

  return (
    <div className={styles.pipeline}>
      <div className={styles.toolbar}>
        <span className={styles.summary}>
          {failed.length > 0
            ? `${failed.length} von ${runs.length} Schritten fehlgeschlagen`
            : pending.length > 0
              ? `${runs.length - pending.length} von ${runs.length} Schritten fertig`
              : "Alle Schritte erfolgreich"}
        </span>
        {failed.length > 0 && (
          <button type="button" className={buttonClass()} onClick={copyPrompt} disabled={busy !== null}>
            {busy === "prompt" ? "Lade Logs…" : copied ? "Kopiert" : "Agent-Prompt: Pipeline fixen"}
          </button>
        )}
        {failedRunIds.length > 0 && (
          <button
            type="button"
            className={buttonClass()}
            disabled={busy !== null}
            onClick={() => act("Neustart", failedRunIds, (id) => rerunRun(item.repo, id, true), "Fehlgeschlagene Jobs neu gestartet")}
          >
            {busy === "Neustart" ? "Startet…" : "Fehlgeschlagene neu starten"}
          </button>
        )}
        {pendingRunIds.length > 0 ? (
          <button
            type="button"
            className={buttonClass()}
            disabled={busy !== null}
            onClick={() => act("Abbrechen", pendingRunIds, (id) => cancelRun(item.repo, id), "Pipeline abgebrochen")}
          >
            {busy === "Abbrechen" ? "Bricht ab…" : "Abbrechen"}
          </button>
        ) : (
          allRunIds.length > 0 && (
            <button
              type="button"
              className={buttonClass()}
              disabled={busy !== null}
              onClick={() => act("Neustart", allRunIds, (id) => rerunRun(item.repo, id, false), "Pipeline neu gestartet")}
            >
              Alle neu starten
            </button>
          )
        )}
      </div>

      <ul className={styles.steps}>
        {runs.map((run, i) => (
          <Step
            key={`${run.name}-${run.jobId ?? i}`}
            run={run}
            repo={item.repo}
            now={now}
            estimate={run.runId ? estimates[run.runId]?.jobs[run.name] : undefined}
            defaultOpen={run === failed[0]}
          />
        ))}
      </ul>
    </div>
  );
}

function Step({
  run,
  repo,
  now,
  estimate,
  defaultOpen,
}: {
  run: CheckRun;
  repo: string;
  now: number;
  estimate: number | undefined;
  defaultOpen: boolean;
}) {
  const hasLog = run.state === "failure" && run.jobId !== null;
  const started = run.startedAt ? Date.parse(run.startedAt) : null;
  const finished = run.completedAt ? Date.parse(run.completedAt) : null;
  const elapsed = started !== null ? ((run.state === "pending" ? now : (finished ?? now)) - started) / 1000 : null;
  const progress = run.state === "pending" && estimate && elapsed !== null ? Math.min(0.97, elapsed / estimate) : null;

  let timing: string | null = null;
  if (run.state === "pending") {
    timing = elapsed !== null && run.jobId !== null ? `läuft seit ${formatDuration(elapsed)}` : "wartet";
    if (estimate) timing += ` · sonst ~${formatDuration(estimate)}`;
  } else if (elapsed !== null && run.jobId !== null && finished !== null) {
    timing = formatDuration(elapsed);
  }

  const head = (
    <>
      <span className={`${gh.checksDot} ${gh[`checks_${run.state === "skipped" ? "success" : run.state}`]}`} data-skipped={run.state === "skipped" || undefined} />
      <span className={styles.stepName}>{run.name}</span>
      {run.workflow && <span className={styles.stepMuted}>{run.workflow}</span>}
      {timing && <span className={styles.stepTime}>{timing}</span>}
      {run.url && (
        <a href={run.url} target="_blank" rel="noreferrer" className={styles.stepLink} onClick={(e) => e.stopPropagation()}>
          Log
        </a>
      )}
    </>
  );

  return (
    <li className={styles.step} data-state={run.state}>
      {hasLog ? (
        <Collapsible.Root defaultOpen={defaultOpen}>
          <Collapsible.Trigger className={styles.stepHead}>
            <Chevron />
            {head}
          </Collapsible.Trigger>
          <Collapsible.Panel className={styles.logPanel}>
            <LogExcerpt repo={repo} jobId={run.jobId!} />
          </Collapsible.Panel>
        </Collapsible.Root>
      ) : (
        <div className={`${styles.stepHead} ${styles.stepStatic}`}>
          <span className={styles.chevronSpace} />
          {head}
        </div>
      )}
      {progress !== null && (
        <span className={styles.progress} aria-hidden>
          <span style={{ width: `${progress * 100}%` }} />
        </span>
      )}
    </li>
  );
}

export function LogExcerpt({ repo, jobId }: { repo: string; jobId: number }) {
  const [state, setState] = useState<{ log?: JobLog; error?: string } | null>(null);
  useEffect(() => {
    let active = true;
    fetchLog(repo, jobId).then(
      (log) => active && setState({ log }),
      (error: Error) => active && setState({ error: error.message }),
    );
    return () => {
      active = false;
    };
  }, [repo, jobId]);

  if (!state) return <LogSkeleton />;
  if (state.error) return <p className={styles.logNote}>{state.error}</p>;
  const log = state.log!;
  if (log.unavailable) return <p className={styles.logNote}>{log.unavailable}</p>;
  return (
    <div className={styles.logSections}>
      {log.sections.map((section, i) => (
        <div key={i}>
          {log.sections.length > 1 || section.title !== "Ende des Logs" ? <div className={styles.logTitle}>{section.title}</div> : null}
          <pre className={styles.log}>
            {section.omitted > 0 && <span className={styles.logOmitted}>… {section.omitted} Zeilen davor{"\n"}</span>}
            {section.lines.map((line, j) => (
              <span key={j} className={/\berror\b|ERROR|✗|⨯|failed/i.test(line) ? styles.logError : undefined}>
                {line}
                {"\n"}
              </span>
            ))}
          </pre>
        </div>
      ))}
    </div>
  );
}

const LOG_LINES = ["72%", "54%", "88%", "46%", "64%", "80%", "38%"];

/** A log excerpt while it loads: section title and the monospace log box with its lines. */
function LogSkeleton() {
  return (
    <div className={styles.logSections} aria-busy="true" aria-label="Log laden">
      <div>
        <div className={styles.logTitle}>
          <Bone width={96} height={10} />
        </div>
        <div className={`${styles.log} ${styles.logSkeleton}`}>
          {LOG_LINES.map((width, i) => (
            <span key={i} className={styles.logSkeletonLine}>
              <Bone width={width} height={8} />
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}

function fixPrompt(item: Item, failed: CheckRun[], logs: { run: CheckRun; log: JobLog | null }[]) {
  const branch = item.headRef ?? "(Branch des PRs)";
  const excerpts = logs
    .map(({ run, log }) => {
      const body = log?.sections
        .map((s) => `${log.sections.length > 1 ? `[${s.title}]\n` : ""}${s.lines.join("\n")}`)
        .join("\n\n");
      return `### ${run.workflow ? `${run.workflow} / ` : ""}${run.name}\n${run.url ?? ""}\n${body ? "```\n" + body + "\n```" : "(kein Log verfügbar)"}`;
    })
    .join("\n\n");
  const more = failed.length > logs.length ? `\nWeitere fehlgeschlagene Schritte: ${failed.slice(logs.length).map((r) => r.name).join(", ")}\n` : "";

  return `Die Pipeline von Pull Request ${item.repo}#${item.number} „${item.title}“ ist fehlgeschlagen:
${item.url}

Branch: \`${branch}\`${item.baseRef ? ` → \`${item.baseRef}\`` : ""}

Fehlgeschlagene Schritte und Log-Auszüge:

${excerpts}
${more}
Vorgehen:
1. \`git fetch origin\` ausführen und \`${branch}\` auschecken (auf dem neuesten Stand).
2. Die Ursache aus den Logs ableiten und lokal nachstellen: denselben Befehl wie in der Pipeline ausführen (siehe Workflow-/CI-Konfiguration im Repository).
3. Die Ursache beheben, nicht das Symptom: keine Tests oder Lint-Regeln abschalten und keine Checks überspringen. Wenn ein Fehler nichts mit diesem PR zu tun hat (z. B. instabiler Test, kaputtes \`${item.baseRef ?? "main"}\`), sag das, statt herumzuflicken.
4. Build, Lint und Tests lokal ausführen, bis alles grün ist.
5. Committen und \`${branch}\` pushen. Kein Force-Push.
6. Kurz zusammenfassen, was die Ursache war und was du geändert hast.
`;
}

function Chevron() {
  return (
    <svg className={styles.chevron} viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M6 4l4 4-4 4" />
    </svg>
  );
}
