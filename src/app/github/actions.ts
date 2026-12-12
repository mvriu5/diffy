import { getPrFiles, type PrFile } from "@/lib/pr-files";
import {
  getReviewData,
  replyToThread,
  setThreadResolved,
  submitReview,
  type DraftComment,
  type ReviewData,
  type ReviewEvent,
  type ThreadComment,
} from "@/lib/reviews";
import { createPullRequest, getPrDraft, type CreatedPr, type PrDraft } from "@/lib/create-pr";
import {
  createIssue,
  getIssueRepoDetails,
  getIssueRepos,
  type CreatedIssue,
  type IssueRepoDetails,
  type IssueRepoOption,
} from "@/lib/create-issue";
import {
  cancelWorkflow,
  getJobLog,
  getRecentRuns,
  getRunEstimates,
  getRunJobs,
  rerunWorkflow,
  type JobLog,
  type RecentRuns,
  type RunJob,
  type WorkflowEstimate,
} from "@/lib/ci";
import { searchIssues, updateBlockedBy, type IssueOption } from "@/lib/issue-links";
import { closeItem, reopenItem, type ClosableKind, type CloseReason } from "@/lib/issue-state";
import { markAllNotificationsRead, markNotificationRead } from "@/lib/notifications";
import { defaultProjectFor, getProjectFields, setProjectStatus, type ProjectFields } from "@/lib/projects";
import {
  addComment,
  getComments,
  getConflictInfo,
  getMergeInfo,
  mergePullRequest,
  setPullRequestDraft,
  type Comment,
  type ConflictInfo,
  type MergeInfo,
  type MergeMethod,
} from "@/lib/github";

type Result<T> = T | { error: string };

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export async function loadComments(id: string): Promise<Result<{ comments: Comment[] }>> {
  if (typeof id !== "string" || !id) return { error: "Ungültige ID" };
  try {
    return { comments: await getComments(id) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function postComment(id: string, body: string): Promise<Result<{ comment: Comment }>> {
  if (typeof id !== "string" || !id || typeof body !== "string" || !body.trim()) return { error: "Leerer Kommentar" };
  if (body.length > 65_000) return { error: "Kommentar ist zu lang." };
  try {
    return { comment: await addComment(id, body) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function loadMergeInfo(id: string): Promise<Result<{ info: MergeInfo }>> {
  if (typeof id !== "string" || !id) return { error: "Ungültige ID" };
  try {
    return { info: await getMergeInfo(id) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

/** Draft ⇄ ready for review. */
export async function setPrDraft(id: string, draft: boolean): Promise<Result<{ isDraft: boolean }>> {
  if (typeof id !== "string" || !id || typeof draft !== "boolean") return { error: "Ungültige Eingabe" };
  try {
    return { isDraft: await setPullRequestDraft(id, draft) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

const METHODS: MergeMethod[] = ["MERGE", "SQUASH", "REBASE"];

export async function mergePr(input: {
  id: string;
  method: MergeMethod;
  headline: string;
  body: string;
  expectedHeadOid: string;
}): Promise<Result<{ ok: true }>> {
  if (
    typeof input?.id !== "string" ||
    !METHODS.includes(input.method) ||
    typeof input.headline !== "string" ||
    typeof input.body !== "string" ||
    typeof input.expectedHeadOid !== "string"
  ) {
    return { error: "Ungültige Eingabe" };
  }
  try {
    await mergePullRequest(input);
    return { ok: true };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function loadConflicts(repo: string, number: number): Promise<Result<{ info: ConflictInfo }>> {
  if (typeof repo !== "string" || !/^[\w.-]+\/[\w.-]+$/.test(repo) || !Number.isInteger(number) || number <= 0) {
    return { error: "Ungültige Eingabe" };
  }
  try {
    return { info: await getConflictInfo(repo, number) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

const REPO = /^[\w.-]+\/[\w.-]+$/;
const BRANCH = /^[\w./-]+$/;

export async function loadPrDraft(repo: string, head: string): Promise<Result<{ draft: PrDraft }>> {
  if (typeof repo !== "string" || !REPO.test(repo) || typeof head !== "string" || !BRANCH.test(head)) {
    return { error: "Ungültige Eingabe" };
  }
  try {
    return { draft: await getPrDraft(repo, head) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function createPr(input: {
  repo: string;
  head: string;
  base: string;
  title: string;
  body: string;
  draft: boolean;
  reviewers: string[];
  projectId: string | null;
  statusOptionId: string | null;
  sprintId: string | null;
  issueId: string | null;
}): Promise<Result<{ pr: CreatedPr }>> {
  const valid =
    REPO.test(input?.repo ?? "") &&
    BRANCH.test(input.head ?? "") &&
    BRANCH.test(input.base ?? "") &&
    typeof input.title === "string" &&
    input.title.trim().length > 0 &&
    typeof input.body === "string" &&
    typeof input.draft === "boolean" &&
    Array.isArray(input.reviewers) &&
    input.reviewers.every((r) => typeof r === "string" && /^[\w-]+$/.test(r)) &&
    optionalId(input.projectId) &&
    optionalId(input.statusOptionId) &&
    optionalId(input.sprintId) &&
    optionalId(input.issueId);
  if (!valid) return { error: "Ungültige Eingabe" };
  try {
    return { pr: await createPullRequest({ ...input, title: input.title.trim() }) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function loadPrFiles(repo: string, number: number): Promise<Result<{ files: PrFile[]; truncated: boolean }>> {
  if (typeof repo !== "string" || !REPO.test(repo) || !Number.isInteger(number) || number <= 0) {
    return { error: "Ungültige Eingabe" };
  }
  try {
    return await getPrFiles(repo, number);
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

/** GraphQL node ids and project option ids: letters, digits, "_" and "-". */
const ID = /^[\w-]{1,100}$/;

function optionalId(value: unknown): boolean {
  return value === null || (typeof value === "string" && ID.test(value));
}

/** Status and Sprint options of a project; without a project id, the repository's default project. */
export async function loadProjectFields(projectId: string | null, repo?: string): Promise<Result<{ fields: ProjectFields | null }>> {
  if (!optionalId(projectId) || (repo !== undefined && !REPO.test(repo))) return { error: "Ungültige Eingabe" };
  try {
    const id = projectId ?? (repo ? (await defaultProjectFor(repo))?.id : null);
    return { fields: id ? await getProjectFields(id) : null };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

/** Sets the project status of an issue/PR and of its linked PRs/issues. Returns all updated ids. */
export async function setItemStatus(
  contentId: string,
  projectId: string,
  statusOptionId: string | null,
): Promise<Result<{ updated: string[] }>> {
  if (!ID.test(contentId ?? "") || !ID.test(projectId ?? "") || !optionalId(statusOptionId)) return { error: "Ungültige Eingabe" };
  try {
    return { updated: await setProjectStatus({ contentId, projectId, statusOptionId }) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function loadIssueRepos(): Promise<Result<{ viewer: string; repos: IssueRepoOption[] }>> {
  try {
    return await getIssueRepos();
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function loadIssueRepoDetails(repo: string): Promise<Result<IssueRepoDetails>> {
  if (typeof repo !== "string" || !REPO.test(repo)) return { error: "Ungültige Eingabe" };
  try {
    return await getIssueRepoDetails(repo);
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function createIssueAction(input: {
  repo: string;
  title: string;
  body: string;
  assignees: string[];
  blockedBy: string[];
  projectId: string | null;
  statusOptionId: string | null;
  sprintId: string | null;
}): Promise<Result<{ issue: CreatedIssue }>> {
  const valid =
    REPO.test(input?.repo ?? "") &&
    typeof input.title === "string" &&
    input.title.trim().length > 0 &&
    input.title.length <= 256 &&
    typeof input.body === "string" &&
    input.body.length <= 65_000 &&
    Array.isArray(input.assignees) &&
    input.assignees.length <= 10 &&
    input.assignees.every((login) => typeof login === "string" && /^[A-Za-z0-9-]{1,39}$/.test(login)) &&
    Array.isArray(input.blockedBy) &&
    input.blockedBy.length <= 20 &&
    input.blockedBy.every(isId) &&
    optionalId(input.projectId) &&
    optionalId(input.statusOptionId) &&
    optionalId(input.sprintId);
  if (!valid) return { error: "Ungültige Eingabe" };
  try {
    return {
      issue: await createIssue({
        repo: input.repo,
        title: input.title.trim(),
        body: input.body,
        assignees: [...new Set(input.assignees)],
        blockedBy: [...new Set(input.blockedBy)],
        projectId: input.projectId,
        statusOptionId: input.statusOptionId,
        sprintId: input.sprintId,
      }),
    };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

const isRunId = (n: unknown): n is number => Number.isSafeInteger(n) && (n as number) > 0;

export async function loadJobLog(repo: string, jobId: number): Promise<Result<{ log: JobLog }>> {
  if (typeof repo !== "string" || !REPO.test(repo) || !isRunId(jobId)) return { error: "Ungültige Eingabe" };
  try {
    return { log: await getJobLog(repo, jobId) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function rerunRun(repo: string, runId: number, onlyFailed: boolean): Promise<Result<{ ok: true }>> {
  if (typeof repo !== "string" || !REPO.test(repo) || !isRunId(runId) || typeof onlyFailed !== "boolean") {
    return { error: "Ungültige Eingabe" };
  }
  try {
    await rerunWorkflow(repo, runId, onlyFailed);
    return { ok: true };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function cancelRun(repo: string, runId: number): Promise<Result<{ ok: true }>> {
  if (typeof repo !== "string" || !REPO.test(repo) || !isRunId(runId)) return { error: "Ungültige Eingabe" };
  try {
    await cancelWorkflow(repo, runId);
    return { ok: true };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function loadRunEstimates(
  repo: string,
  runIds: number[],
): Promise<Result<{ estimates: Record<number, WorkflowEstimate> }>> {
  if (typeof repo !== "string" || !REPO.test(repo) || !Array.isArray(runIds) || !runIds.every(isRunId)) {
    return { error: "Ungültige Eingabe" };
  }
  try {
    return { estimates: await getRunEstimates(repo, runIds) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function loadRecentRuns(): Promise<Result<RecentRuns>> {
  try {
    return await getRecentRuns();
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function loadRunJobs(repo: string, runId: number, workflowId: number): Promise<Result<{ jobs: RunJob[] }>> {
  if (typeof repo !== "string" || !REPO.test(repo) || !isRunId(runId) || !isRunId(workflowId)) return { error: "Ungültige Eingabe" };
  try {
    return { jobs: await getRunJobs(repo, runId, workflowId) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

const isId = (value: unknown): value is string => typeof value === "string" && ID.test(value);

const REVIEW_EVENTS: ReviewEvent[] = ["COMMENT", "APPROVE", "REQUEST_CHANGES"];
const MAX_REVIEW_COMMENTS = 100;

export async function loadReviewData(prId: string): Promise<Result<{ review: ReviewData }>> {
  if (!isId(prId)) return { error: "Ungültige ID" };
  try {
    return { review: await getReviewData(prId) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function submitReviewAction(input: {
  prId: string;
  event: ReviewEvent;
  body: string;
  comments: DraftComment[];
}): Promise<Result<{ url: string }>> {
  if (!isId(input?.prId) || !REVIEW_EVENTS.includes(input.event)) return { error: "Ungültige Eingabe" };
  const body = typeof input.body === "string" ? input.body.trim() : "";
  const comments = Array.isArray(input.comments) ? input.comments : [];
  if (comments.length > MAX_REVIEW_COMMENTS) return { error: "Zu viele Kommentare." };
  const valid = comments.every(
    (c) =>
      c &&
      typeof c.path === "string" &&
      c.path.length > 0 &&
      Number.isInteger(c.line) &&
      c.line > 0 &&
      (c.side === "LEFT" || c.side === "RIGHT") &&
      (c.startLine == null || (Number.isInteger(c.startLine) && c.startLine > 0 && c.startLine < c.line)) &&
      typeof c.body === "string" &&
      c.body.trim().length > 0 &&
      c.body.length <= 65_000,
  );
  if (!valid || body.length > 65_000) return { error: "Ungültiger Kommentar" };
  if (input.event === "REQUEST_CHANGES" && !body && comments.length === 0)
    return { error: "Beschreibe, welche Änderungen nötig sind." };
  if (input.event === "COMMENT" && !body && comments.length === 0) return { error: "Leeres Review" };
  try {
    return await submitReview({ prId: input.prId, event: input.event, body, comments: comments.map((c) => ({
        path: c.path,
        line: c.line,
        startLine: c.startLine ?? null,
        side: c.side,
        body: c.body.trim(),
      })) });
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function replyToThreadAction(threadId: string, body: string): Promise<Result<{ comment: ThreadComment }>> {
  if (!isId(threadId) || typeof body !== "string" || !body.trim() || body.length > 65_000) return { error: "Ungültige Antwort" };
  try {
    return { comment: await replyToThread(threadId, body.trim()) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

export async function resolveThreadAction(threadId: string, resolved: boolean): Promise<Result<{ ok: true }>> {
  if (!isId(threadId) || typeof resolved !== "boolean") return { error: "Ungültige Eingabe" };
  try {
    await setThreadResolved(threadId, resolved);
    return { ok: true };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

/** Issues to pick as blockers: open issues of the repository, a reference, or a search. */
export async function searchIssuesAction(repo: string, query: string): Promise<Result<{ issues: IssueOption[] }>> {
  if (typeof repo !== "string" || !REPO.test(repo) || typeof query !== "string" || query.length > 200) {
    return { error: "Ungültige Eingabe" };
  }
  try {
    return { issues: await searchIssues(repo, query) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

/** Changes which issues block `issueId`. */
export async function updateBlockedByAction(input: {
  issueId: string;
  add: string[];
  remove: string[];
}): Promise<Result<{ failures: string[] }>> {
  const ids = (list: unknown) => Array.isArray(list) && list.length <= 20 && list.every(isId);
  if (!isId(input?.issueId) || !ids(input.add) || !ids(input.remove)) return { error: "Ungültige Eingabe" };
  try {
    return { failures: await updateBlockedBy(input.issueId, input.add, input.remove) };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

const isKind = (kind: unknown): kind is ClosableKind => kind === "issue" || kind === "pr";

/** Closes an issue (as done or not planned) or a pull request. */
export async function closeItemAction(id: string, kind: ClosableKind, reason: CloseReason): Promise<Result<{ ok: true }>> {
  if (!isId(id) || !isKind(kind) || (reason !== "COMPLETED" && reason !== "NOT_PLANNED")) return { error: "Ungültige Eingabe" };
  try {
    await closeItem(id, kind, reason);
    return { ok: true };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

/** Reopens an issue or pull request (undo of a close). */
export async function reopenItemAction(id: string, kind: ClosableKind): Promise<Result<{ ok: true }>> {
  if (!isId(id) || !isKind(kind)) return { error: "Ungültige Eingabe" };
  try {
    await reopenItem(id, kind);
    return { ok: true };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}

/** Marks one notification thread, or all (`id` null), as read. */
export async function markNotificationsReadAction(id: string | null): Promise<Result<{ ok: true }>> {
  if (id !== null && !(typeof id === "string" && /^\d{1,20}$/.test(id))) return { error: "Ungültige Eingabe" };
  try {
    await (id === null ? markAllNotificationsRead() : markNotificationRead(id));
    return { ok: true };
  } catch (error) {
    return { error: errorMessage(error) };
  }
}
