import "server-only";
import { restGet, restSend } from "./github-rest";
import { getAuth } from "./auth/context";
import { userState } from "./auth/state";

/* GitHub Actions: logs, re-runs, cancelling, recent runs and duration estimates. */

const REST_ENDPOINT = process.env.GITHUB_REST_URL ?? "https://api.github.com";

export interface LogSection {
  /** Failing step or (for the GitLab pipeline action) failing GitLab job. */
  title: string;
  lines: string[];
  /** Lines cut off before the excerpt. */
  omitted: number;
}

export interface JobLog {
  sections: LogSection[];
  totalLines: number;
  /** Raw log is too large or expired. */
  unavailable: string | null;
}

const MAX_SECTIONS = 3;
const SECTION_LINES = 40;

// Completed job logs never change: cache them (bounded).
// Per user: a cached log must not reach someone without access to the repository.
const logState = () => userState<Map<string, JobLog>>("job-logs", () => new Map());

const TIMESTAMP = /^\d{4}-\d\d-\d\dT[\d:.]+Z ?/;
const ANSI = /\x1b\[[0-9;?]*[A-Za-z]|\[0K|\[0;m|\[\d+(;\d+)*m/g;
/** GitLab job trace prefix as printed by the pipeline action: "2026-…Z 01O " / "00O+". */
const GITLAB_PREFIX = /^\d{4}-\d\d-\d\dT[\d:.]+Z \d\d[OE][ +]?/;

function clean(line: string) {
  return line.replace(TIMESTAMP, "").replace(GITLAB_PREFIX, "").replace(ANSI, "").replace(/\r$/, "");
}

function isNoise(line: string) {
  return !line.trim() || /^section_(start|end):/.test(line) || line === "::***::";
}

/** The parts of a job log worth reading: failing groups, else the lines before the first error, else the end. */
export function excerptLog(raw: string): LogSection[] {
  const lines = raw.split("\n").map(clean);

  // Groups ("##[group]…" … "##[endgroup]"); failing ones are marked "(failed)" by the GitLab pipeline action.
  const groups: { title: string; start: number; end: number }[] = [];
  let open: { title: string; start: number } | null = null;
  lines.forEach((line, i) => {
    if (line.startsWith("##[group]")) open = { title: line.slice(9).trim(), start: i + 1 };
    else if (line.startsWith("##[endgroup]") && open) {
      groups.push({ ...open, end: i });
      open = null;
    }
  });

  const take = (title: string, from: number, to: number): LogSection => {
    const body = lines.slice(from, to).filter((l) => !isNoise(l) && !l.startsWith("##["));
    const kept = body.slice(-SECTION_LINES);
    return { title, lines: kept, omitted: body.length - kept.length };
  };

  const failed = groups.filter((g) => /\((failed|failure)\)\s*$/i.test(g.title));
  if (failed.length > 0) {
    return failed.slice(0, MAX_SECTIONS).map((g) => take(g.title.replace(/\s*\((failed|failure)\)\s*$/i, ""), g.start, g.end));
  }

  const firstError = lines.findIndex((l) => l.startsWith("##[error]"));
  if (firstError !== -1) {
    const group = groups.filter((g) => g.start <= firstError).at(-1);
    const errors = lines.filter((l) => l.startsWith("##[error]")).map((l) => l.slice(9));
    const section = take(group?.title.replace(/^Run /, "") ?? "Fehler", Math.max(0, firstError - SECTION_LINES * 2), firstError);
    section.lines.push(...errors.slice(0, 5).map((e) => `Error: ${e}`));
    return [section];
  }

  return [take("Ende des Logs", Math.max(0, lines.length - SECTION_LINES * 2), lines.length)];
}

export async function getJobLog(repo: string, jobId: number): Promise<JobLog> {
  const key = `${repo}#${jobId}`;
  const logCache = await logState();
  const cached = logCache.get(key);
  const { token } = await getAuth();
  if (cached) return cached;

  const res = await fetch(`${REST_ENDPOINT}/repos/${repo}/actions/jobs/${jobId}/logs`, {
    headers: { Authorization: `Bearer ${token}`, Accept: "application/vnd.github+json" },
    redirect: "follow",
    cache: "no-store",
  });
  if (res.status === 404 || res.status === 410) {
    return { sections: [], totalLines: 0, unavailable: "Log nicht verfügbar (gelöscht, abgelaufen oder Job läuft noch)." };
  }
  if (!res.ok) throw new Error(`Log konnte nicht geladen werden (${res.status}).`);
  const raw = await res.text();
  const log: JobLog = { sections: excerptLog(raw), totalLines: raw.split("\n").length, unavailable: null };

  if (logCache.size > 100) logCache.delete(logCache.keys().next().value!);
  logCache.set(key, log);
  return log;
}

/** Re-runs the failed jobs of a workflow run, or all of them. */
export async function rerunWorkflow(repo: string, runId: number, onlyFailed: boolean) {
  await restSend("POST", `/repos/${repo}/actions/runs/${runId}/${onlyFailed ? "rerun-failed-jobs" : "rerun"}`, {});
}

export async function cancelWorkflow(repo: string, runId: number) {
  await restSend("POST", `/repos/${repo}/actions/runs/${runId}/cancel`, {});
}

/* ---------- duration estimates ---------- */

interface RawRun {
  id: number;
  name: string | null;
  display_title: string;
  workflow_id: number;
  head_branch: string | null;
  event: string;
  status: "queued" | "in_progress" | "completed" | "waiting" | "requested" | "pending";
  conclusion: string | null;
  html_url: string;
  run_started_at: string | null;
  updated_at: string;
  run_attempt: number;
  actor: { login: string; avatar_url: string } | null;
  triggering_actor: { login: string } | null;
  repository: { full_name: string };
}

interface RawJob {
  name: string;
  started_at: string | null;
  completed_at: string | null;
  conclusion: string | null;
}

const seconds = (from: string | null, to: string | null) =>
  from && to ? Math.max(0, (Date.parse(to) - Date.parse(from)) / 1000) : null;

function median(values: number[]): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
}

export interface WorkflowEstimate {
  /** Typical duration of the whole run, in seconds. */
  run: number | null;
  /** Typical duration per job name, in seconds. */
  jobs: Record<string, number>;
}

const ESTIMATE_TTL_MS = 30 * 60_000;
type EstimateCache = Map<string, { at: number; value: Promise<WorkflowEstimate> }>;

/** Median durations of the last successful runs of a workflow (cached for 30 minutes, per user). */
export async function getWorkflowEstimate(repo: string, workflowId: number): Promise<WorkflowEstimate> {
  const estimates = await userState<EstimateCache>("workflow-estimates", () => new Map());
  const key = `${repo}#${workflowId}`;
  const hit = estimates.get(key);
  if (hit && Date.now() - hit.at < ESTIMATE_TTL_MS) return hit.value;

  const value = (async () => {
    const { data } = await restGet<{ workflow_runs: RawRun[] }>(
      `/repos/${repo}/actions/workflows/${workflowId}/runs?status=success&per_page=5`,
    );
    const runs = data.workflow_runs;
    const jobLists = await Promise.all(
      runs.map((r) =>
        restGet<{ jobs: RawJob[] }>(`/repos/${repo}/actions/runs/${r.id}/jobs?per_page=100`).then(
          (res) => res.data.jobs,
          () => [] as RawJob[],
        ),
      ),
    );
    const byJob = new Map<string, number[]>();
    for (const job of jobLists.flat()) {
      const s = job.conclusion === "success" ? seconds(job.started_at, job.completed_at) : null;
      if (s === null) continue;
      if (!byJob.has(job.name)) byJob.set(job.name, []);
      byJob.get(job.name)!.push(s);
    }
    return {
      run: median(runs.map((r) => seconds(r.run_started_at, r.updated_at)).filter((s): s is number => s !== null)),
      jobs: Object.fromEntries([...byJob].map(([name, list]) => [name, median(list)!])),
    };
  })();
  value.catch(() => estimates.delete(key));
  estimates.set(key, { at: Date.now(), value });
  return value;
}

/** Estimates for the workflow runs of some running checks, keyed by run id. */
export async function getRunEstimates(repo: string, runIds: number[]): Promise<Record<number, WorkflowEstimate>> {
  const entries = await Promise.all(
    [...new Set(runIds)].slice(0, 10).map(async (runId) => {
      const { data: run } = await restGet<RawRun>(`/repos/${repo}/actions/runs/${runId}`);
      return [runId, await getWorkflowEstimate(repo, run.workflow_id)] as const;
    }),
  );
  return Object.fromEntries(entries);
}

/* ---------- recent runs (Actions page) ---------- */

export interface WorkflowRun {
  id: number;
  repo: string;
  workflowId: number;
  workflow: string;
  title: string;
  branch: string | null;
  event: string;
  status: RawRun["status"];
  conclusion: string | null;
  url: string;
  startedAt: string | null;
  updatedAt: string;
  attempt: number;
  actor: { login: string; avatarUrl: string } | null;
  /** Typical duration of this workflow, for running runs. */
  estimate: number | null;
}

export interface RecentRuns {
  viewer: string;
  runs: WorkflowRun[];
  repos: string[];
}

const RUN_REPOS = 12;
const RUNS_PER_REPO = 10;
const MAX_AGE_MS = 7 * 86_400_000;

/** The user's own latest workflow runs (pushes, PRs, manual starts) across their most recently pushed repositories. ETags keep polling cheap. */
export async function getRecentRuns(): Promise<RecentRuns> {
  const [{ data: viewer }, { data: repos }] = await Promise.all([
    restGet<{ login: string }>("/user"),
    restGet<{ full_name: string; archived: boolean; pushed_at: string | null }[]>(
      `/user/repos?sort=pushed&per_page=${RUN_REPOS}&affiliation=owner,collaborator,organization_member`,
    ),
  ]);
  const names = repos.filter((r) => !r.archived).map((r) => r.full_name);

  const lists = await Promise.all(
    names.map((repo) =>
      restGet<{ workflow_runs: RawRun[] }>(`/repos/${repo}/actions/runs?actor=${encodeURIComponent(viewer.login)}&per_page=${RUNS_PER_REPO}`).then(
        (r) => r.data.workflow_runs,
        () => [] as RawRun[],
      ),
    ),
  );

  const cutoff = Date.now() - MAX_AGE_MS;
  const raw = lists.flat().filter((r) => Date.parse(r.updated_at) >= cutoff);
  const running = raw.filter((r) => r.status !== "completed");
  const runEstimates = new Map(
    await Promise.all(
      running.map(
        async (r) =>
          [r.id, await getWorkflowEstimate(r.repository.full_name, r.workflow_id).then((e) => e.run, () => null)] as const,
      ),
    ),
  );

  const runs = raw
    .map(
      (r): WorkflowRun => ({
        id: r.id,
        repo: r.repository.full_name,
        workflowId: r.workflow_id,
        workflow: r.name ?? "Workflow",
        title: r.display_title,
        branch: r.head_branch,
        event: r.event,
        status: r.status,
        conclusion: r.conclusion,
        url: r.html_url,
        startedAt: r.run_started_at,
        updatedAt: r.updated_at,
        attempt: r.run_attempt,
        actor: r.triggering_actor
          ? { login: r.triggering_actor.login, avatarUrl: r.actor?.login === r.triggering_actor.login ? r.actor.avatar_url : `https://github.com/${r.triggering_actor.login}.png?size=40` }
          : r.actor
            ? { login: r.actor.login, avatarUrl: r.actor.avatar_url }
            : null,
        estimate: runEstimates.get(r.id) ?? null,
      }),
    )
    .sort(
      (a, b) =>
        Number(b.status !== "completed") - Number(a.status !== "completed") ||
        (b.startedAt ?? b.updatedAt).localeCompare(a.startedAt ?? a.updatedAt),
    )
    .slice(0, 60);

  return { viewer: viewer.login, runs, repos: names };
}

/* ---------- jobs of one run (Actions page details) ---------- */

export interface RunStep {
  number: number;
  name: string;
  status: string;
  conclusion: string | null;
  startedAt: string | null;
  completedAt: string | null;
}

export interface RunJob {
  id: number;
  name: string;
  status: string;
  conclusion: string | null;
  startedAt: string | null;
  completedAt: string | null;
  url: string;
  steps: RunStep[];
  /** Typical duration of this job, in seconds. */
  estimate: number | null;
}

interface RawJobFull {
  id: number;
  name: string;
  status: string;
  conclusion: string | null;
  started_at: string | null;
  completed_at: string | null;
  html_url: string;
  steps?: { number: number; name: string; status: string; conclusion: string | null; started_at: string | null; completed_at: string | null }[];
}

export async function getRunJobs(repo: string, runId: number, workflowId: number): Promise<RunJob[]> {
  const [{ data }, estimate] = await Promise.all([
    restGet<{ jobs: RawJobFull[] }>(`/repos/${repo}/actions/runs/${runId}/jobs?per_page=100`),
    getWorkflowEstimate(repo, workflowId).catch(() => null),
  ]);
  return data.jobs.map((j) => ({
    id: j.id,
    name: j.name,
    status: j.status,
    conclusion: j.conclusion,
    startedAt: j.started_at,
    completedAt: j.completed_at,
    url: j.html_url,
    steps: (j.steps ?? []).map((s) => ({
      number: s.number,
      name: s.name,
      status: s.status,
      conclusion: s.conclusion,
      startedAt: s.started_at,
      completedAt: s.completed_at,
    })),
    estimate: estimate?.jobs[j.name] ?? null,
  }));
}
