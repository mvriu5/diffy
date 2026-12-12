import { github } from "./native";
import { getAuth, NotSignedInError, runAs, type Auth } from "./auth/context";
import { userState } from "./auth/state";
import { stateFor } from "./auth/user-state";
import { mergeBlockedReason } from "./merge-rules";

export type ItemKind = "issue" | "pr";

export interface Label {
  name: string;
  color: string;
}

export interface Item {
  kind: ItemKind;
  id: string;
  number: number;
  title: string;
  url: string;
  repo: string;
  state: "OPEN" | "CLOSED" | "MERGED";
  isDraft: boolean;
  /** Whether the item is assigned to the current user. */
  assigned: boolean;
  labels: Label[];
  updatedAt: string | null;
  reviewDecision: "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | null;
  /** PRs only: whether the branch conflicts with its base. */
  hasConflicts: boolean;
  /** PRs only: combined CI state of the latest commit, null if there are no checks. */
  checks: CheckState | null;
  /** PRs only: the individual CI steps of the latest commit. */
  checkRuns: CheckRun[];
  /** Issues only: open issues blocking this one. */
  blockedBy: BlockingIssue[];
  /** PRs only: latest review per reviewer that requests changes. */
  changeRequests: ChangeRequest[];
  /** PRs only: everyone involved in review with their current verdict. */
  reviewers: Reviewer[];
  /**
   * Reviewers whose latest review requests changes and who were not asked to review
   * again since. Empty once every such reviewer was re-requested (the ball is theirs).
   */
  changesRequestedBy: string[];
  /** Description as rendered (and sanitized) by GitHub. */
  bodyHtml: string;
  /** Description as raw markdown. */
  body: string;
  /** PRs only: opened by a dependency bot (Renovate, Dependabot). */
  isDependency: boolean;
  /** PRs only: GitHub merge readiness (CLEAN = mergeable, checks and reviews satisfied). */
  mergeStateStatus: MergeStateStatus | null;
  /** The item's place on its (first open) GitHub Project board, null if on none. */
  project: ProjectState | null;
  /** PRs only: source and target branch. */
  headRef: string | null;
  baseRef: string | null;
  /** Who opened it; null for deleted accounts. */
  author: ItemAuthor | null;
}

export interface ItemAuthor {
  login: string;
  avatarUrl: string | null;
  url: string | null;
  isBot: boolean;
}

export interface ProjectState {
  projectId: string;
  projectTitle: string;
  status: { name: string; optionId: string; color: "GRAY" | "BLUE" | "GREEN" | "YELLOW" | "ORANGE" | "RED" | "PINK" | "PURPLE" } | null;
  sprint: string | null;
}

export interface Reviewer {
  login: string;
  avatarUrl: string | null;
  /** Requested (again) and not answered yet counts as pending, whatever they said before. */
  state: "approved" | "changes" | "commented" | "pending";
}

export type MergeStateStatus = "BEHIND" | "BLOCKED" | "CLEAN" | "DIRTY" | "DRAFT" | "HAS_HOOKS" | "UNKNOWN" | "UNSTABLE";

export interface ChangeRequest {
  author: string;
  avatarUrl: string | null;
  body: string;
  url: string;
  submittedAt: string | null;
  commentCount: number;
  comments: { path: string | null; body: string }[];
}

export type CheckState = "success" | "failure" | "pending";

export interface CheckRun {
  name: string;
  state: CheckState | "skipped";
  /** Link to the run log / details page. */
  url: string | null;
  /** GitHub Actions only: job and workflow run ids (logs, re-runs), workflow name. */
  jobId: number | null;
  runId: number | null;
  workflow: string | null;
  /** When the step started / finished (status contexts: when reported). */
  startedAt: string | null;
  completedAt: string | null;
}

export interface BlockingIssue {
  id: string;
  title: string;
  repo: string;
  number: number;
}

/** A primary item (assigned issue or PR) plus the items linked to it. */
export interface Group {
  primary: Item;
  linked: Item[];
}

export interface RepoGroup {
  name: string;
  url: string;
  groups: Group[];
  issueCount: number;
  prCount: number;
}

export interface Viewer {
  login: string;
  name: string | null;
  avatarUrl: string;
  url: string;
  contributions: ContributionCalendar;
}

export type ContributionLevel = 0 | 1 | 2 | 3 | 4;

export interface ContributionCalendar {
  total: number;
  /** Weeks (Sunday first), each with up to 7 days. */
  weeks: { date: string; count: number; level: ContributionLevel; weekday: number }[][];
}

export interface Overview {
  viewer: Viewer;
  login: string;
  repos: RepoGroup[];
  /** Open PRs where the user (or one of their teams) is requested as reviewer. */
  reviewRequests: Item[];
  totalIssues: number;
  totalPrs: number;
  /** Set when GitHub could not be reached and this is the last good result. */
  staleError?: string;
  /** When this data was loaded (ms since epoch). */
  loadedAt: number;
}

const PAGE_SIZE = 50;
const MAX_PAGES = 6;

/** GraphQL rate-limit budget from the last response (5000 points per hour). */
export interface RateBudget {
  remaining: number;
  limit: number;
  /** ms since epoch */
  resetAt: number;
}

/** The user's GraphQL budget as of their last call (every token has its own). */
export function getRateBudget(auth: Auth): RateBudget | null {
  return stateFor<{ value: RateBudget | null }>(auth, "budget", () => ({ value: null })).value;
}

function setRateBudget(auth: Auth, value: RateBudget) {
  stateFor<{ value: RateBudget | null }>(auth, "budget", () => ({ value: null })).value = value;
}

const timeFormat = new Intl.DateTimeFormat("de", { hour: "2-digit", minute: "2-digit" });

function rateLimitMessage(auth: Auth) {
  const budget = getRateBudget(auth);
  return budget
    ? `GitHub-API-Limit erreicht. Wieder verfügbar ab ${timeFormat.format(budget.resetAt)} Uhr.`
    : "GitHub-API-Limit erreicht.";
}

export async function gql<T>(query: string, variables: Record<string, unknown>): Promise<T> {
  return (await requestGraphQL<T>(query, variables)).data;
}

async function requestGraphQL<T>(query: string, variables: Record<string, unknown>) {
  const auth = await getAuth();

  let res: Response;
  try {
    res = await github("/graphql", "POST", { query, variables });
  } catch (error) {
    const cause = (error as { cause?: { code?: string; message?: string } }).cause;
    const reason = cause?.code ?? cause?.message ?? (error as Error).message;
    throw new Error(`Keine Verbindung zu GitHub (${reason})`);
  }

  const remaining = Number(res.headers.get("x-ratelimit-remaining"));
  const reset = Number(res.headers.get("x-ratelimit-reset"));
  if (Number.isFinite(remaining) && Number.isFinite(reset) && res.headers.has("x-ratelimit-remaining")) {
    const limit = Number(res.headers.get("x-ratelimit-limit"));
    setRateBudget(auth, { remaining, limit: Number.isFinite(limit) && limit > 0 ? limit : 5000, resetAt: reset * 1000 });
  }

  if (!res.ok) {
    // Token revoked or expired: the user has to sign in again.
    if (res.status === 401) throw new NotSignedInError();
    if (res.status === 403 || res.status === 429) {
      if (getRateBudget(auth)?.remaining === 0) throw new Error(rateLimitMessage(auth));
    }
    throw new Error(`GitHub API antwortete mit ${res.status} ${res.statusText}`);
  }
  const json = (await res.json()) as { data?: T; errors?: { message: string; type?: string }[] };
  if (json.errors?.some((e) => e.type === "RATE_LIMITED" || /rate limit/i.test(e.message))) {
    throw new Error(rateLimitMessage(auth));
  }
  if (json.errors?.length) {
    if (json.errors.every((e) => e.message.includes("required scopes") && e.message.includes("read:project"))) {
      throw new Error("Für GitHub Projects fehlt die Berechtigung „read:project“.");
    }
    throw new Error(json.errors.map((e) => e.message).join("; "));
  }
  return { data: json.data as T, scopes: res.headers.get("x-oauth-scopes") };
}

const PROJECT_FIELDS = /* GraphQL */ `
    projectItems(first: 3, includeArchived: false) {
      nodes {
        project { id title closed }
        status: fieldValueByName(name: "Status") { ... on ProjectV2ItemFieldSingleSelectValue { name optionId color } }
        sprint: fieldValueByName(name: "Sprint") { ... on ProjectV2ItemFieldIterationValue { title } }
      }
    }
`;

/** GitHub validates project field permissions even when no items match. */
const refFragments = (projects: boolean) => /* GraphQL */ `
  fragment IssueRef on Issue {
    id number title url state body bodyHTML
    author { __typename login avatarUrl(size: 40) url }
    repository { nameWithOwner }
    ${projects ? PROJECT_FIELDS : ""}
    blockedBy(first: 10) {
      nodes { id number title state repository { nameWithOwner } }
    }
  }
  fragment PrRef on PullRequest {
    id number title url state isDraft body bodyHTML headRefName baseRefName
    author { __typename login avatarUrl(size: 40) url }
    reviewDecision
    mergeable
    mergeStateStatus
    ${projects ? PROJECT_FIELDS : ""}
    reviewRequests(first: 20) { nodes { requestedReviewer { __typename ... on User { login avatarUrl(size: 32) } } } }
    latestOpinionatedReviews(first: 20) {
      nodes {
        state body url submittedAt
        author { login avatarUrl(size: 32) }
        comments(first: 3) { totalCount nodes { path body } }
      }
    }
    repository { nameWithOwner }
    commits(last: 1) {
      nodes {
        commit {
          statusCheckRollup {
            state
            contexts(first: 50) {
              nodes {
                __typename
                ... on CheckRun { name status conclusion detailsUrl databaseId startedAt completedAt checkSuite { workflowRun { databaseId workflow { name } } } }
                ... on StatusContext { context state targetUrl createdAt }
              }
            }
          }
        }
      }
    }
  }
`;

/** Everything the overview needs of an assigned issue or PR. */
const NODE_FIELDS = /* GraphQL */ `
        __typename
        ... on Issue {
          ...IssueRef
          updatedAt
          repository { nameWithOwner url }
          labels(first: 10) { nodes { name color } }
          closedByPullRequestsReferences(first: 10, includeClosedPrs: false) {
            nodes { ...PrRef }
          }
        }
        ... on PullRequest {
          ...PrRef
          updatedAt
          repository { nameWithOwner url }
          labels(first: 10) { nodes { name color } }
          closingIssuesReferences(first: 10) {
            nodes { ...IssueRef }
          }
        }
`;

const searchQuery = (projects: boolean) => /* GraphQL */ `
${refFragments(projects)}
  query Assigned($q: String!, $cursor: String) {
    search(query: $q, type: ISSUE, first: ${PAGE_SIZE}, after: $cursor) {
      pageInfo { hasNextPage endCursor }
      nodes {
${NODE_FIELDS}
      }
    }
  }
`;

const byIdQuery = (projects: boolean) => /* GraphQL */ `
${refFragments(projects)}
  query ById($ids: [ID!]!) {
    nodes(ids: $ids) {
${NODE_FIELDS}
    }
  }
`;

interface RawRef {
  id: string;
  number: number;
  title: string;
  url: string;
  state: Item["state"];
  isDraft?: boolean;
  headRefName?: string;
  baseRefName?: string;
  author?: { __typename: string; login: string; avatarUrl?: string; url?: string } | null;
  bodyHTML?: string;
  body?: string;
  reviewDecision?: Item["reviewDecision"];
  mergeable?: "MERGEABLE" | "CONFLICTING" | "UNKNOWN";
  mergeStateStatus?: MergeStateStatus;
  commits?: {
    nodes: { commit: { statusCheckRollup: { state: RollupState; contexts: { nodes: RawContext[] } } | null } }[];
  };
  latestOpinionatedReviews?: { nodes: RawReview[] };
  reviewRequests?: { nodes: { requestedReviewer: { __typename: string; login?: string; avatarUrl?: string } | null }[] };
  projectItems?: { nodes: RawProjectItem[] };
  blockedBy?: { nodes: { id: string; number: number; title: string; state: string; repository: { nameWithOwner: string } }[] };
  repository: { nameWithOwner: string; url?: string };
}

interface RawProjectItem {
  project: { id: string; title: string; closed: boolean };
  status: { name?: string; optionId?: string; color?: NonNullable<ProjectState["status"]>["color"] } | null;
  sprint: { title?: string } | null;
}

function toProjectState(raw: RawRef): ProjectState | null {
  const item = raw.projectItems?.nodes.find((n) => n && !n.project.closed);
  if (!item) return null;
  return {
    projectId: item.project.id,
    projectTitle: item.project.title,
    status: item.status?.optionId ? { name: item.status.name!, optionId: item.status.optionId, color: item.status.color ?? "GRAY" } : null,
    sprint: item.sprint?.title ?? null,
  };
}

interface RawReview {
  state: string;
  body: string;
  url: string;
  submittedAt: string | null;
  author: { login: string; avatarUrl: string } | null;
  comments: { totalCount: number; nodes: { path: string | null; body: string }[] };
}

type RollupState = "SUCCESS" | "FAILURE" | "ERROR" | "PENDING" | "EXPECTED";

type RawContext =
  | {
      __typename: "CheckRun";
      name: string;
      status: string;
      conclusion: string | null;
      detailsUrl: string | null;
      databaseId: number | null;
      startedAt: string | null;
      completedAt: string | null;
      checkSuite: { workflowRun: { databaseId: number; workflow: { name: string } } | null } | null;
    }
  | { __typename: "StatusContext"; context: string; state: RollupState; targetUrl: string | null; createdAt: string | null };

function toCheckRun(c: RawContext): CheckRun {
  if (c.__typename === "StatusContext") {
    const state = c.state === "SUCCESS" ? "success" : c.state === "FAILURE" || c.state === "ERROR" ? "failure" : "pending";
    return {
      name: c.context,
      state,
      url: c.targetUrl,
      jobId: null,
      runId: null,
      workflow: null,
      startedAt: c.createdAt ?? null,
      completedAt: state === "pending" ? null : (c.createdAt ?? null),
    };
  }
  const run = c.checkSuite?.workflowRun ?? null;
  const base = {
    name: c.name,
    url: c.detailsUrl,
    jobId: run ? c.databaseId : null,
    runId: run?.databaseId ?? null,
    workflow: run?.workflow.name ?? null,
    startedAt: c.startedAt,
    completedAt: c.completedAt,
  };
  if (c.status !== "COMPLETED") return { ...base, state: "pending" };
  switch (c.conclusion) {
    case "SUCCESS":
      return { ...base, state: "success" };
    case "SKIPPED":
    case "NEUTRAL":
    case "STALE":
      return { ...base, state: "skipped" };
    default:
      return { ...base, state: "failure" };
  }
}

const DEPENDENCY_BOTS = /renovate|dependabot/i;

function isDependency(raw: RawRef): boolean {
  return raw.author?.__typename === "Bot" && DEPENDENCY_BOTS.test(raw.author.login);
}

function checkState(raw: RawRef): CheckState | null {
  const state = raw.commits?.nodes[0]?.commit.statusCheckRollup?.state;
  if (!state) return null;
  if (state === "SUCCESS") return "success";
  if (state === "FAILURE" || state === "ERROR") return "failure";
  return "pending";
}

interface RawNode extends RawRef {
  __typename: "Issue" | "PullRequest";
  updatedAt: string;
  labels: { nodes: Label[] };
  closedByPullRequestsReferences?: { nodes: RawRef[] };
  closingIssuesReferences?: { nodes: RawRef[] };
}

interface SearchResult {
  search: {
    pageInfo: { hasNextPage: boolean; endCursor: string | null };
    nodes: (RawNode | Record<string, never>)[];
  };
}

function openLinksInNewTab(html: string) {
  return html.replace(/<a (?![^>]*\btarget=)/g, '<a target="_blank" rel="noreferrer" ');
}

/** Latest verdict per reviewer; a pending (re-)request wins over an older review. */
function toReviewers(raw: Pick<RawRef, "latestOpinionatedReviews" | "reviewRequests">): Reviewer[] {
  const byLogin = new Map<string, Reviewer>();
  for (const r of raw.latestOpinionatedReviews?.nodes ?? []) {
    if (!r.author) continue;
    const state = r.state === "APPROVED" ? "approved" : r.state === "CHANGES_REQUESTED" ? "changes" : "commented";
    byLogin.set(r.author.login, { login: r.author.login, avatarUrl: r.author.avatarUrl ?? null, state });
  }
  for (const node of raw.reviewRequests?.nodes ?? []) {
    const user = node.requestedReviewer;
    if (!user?.login) continue;
    byLogin.set(user.login, { login: user.login, avatarUrl: user.avatarUrl ?? byLogin.get(user.login)?.avatarUrl ?? null, state: "pending" });
  }
  const order = { changes: 0, pending: 1, commented: 2, approved: 3 } as const;
  return [...byLogin.values()].sort((a, b) => order[a.state] - order[b.state] || a.login.localeCompare(b.login));
}

/** Reviewers still requesting changes: latest review is CHANGES_REQUESTED and no pending re-request. */
function openChangeRequesters(raw: Pick<RawRef, "latestOpinionatedReviews" | "reviewRequests">): string[] {
  const requested = new Set(
    (raw.reviewRequests?.nodes ?? []).map((r) => r.requestedReviewer?.login).filter((l): l is string => !!l),
  );
  return (raw.latestOpinionatedReviews?.nodes ?? [])
    .filter((r) => r.state === "CHANGES_REQUESTED" && r.author && !requested.has(r.author.login))
    .map((r) => r.author!.login);
}

function toItem(raw: RawRef, kind: ItemKind, assigned: boolean, full?: RawNode): Item {
  return {
    kind,
    id: raw.id,
    number: raw.number,
    title: raw.title,
    url: raw.url,
    repo: raw.repository.nameWithOwner,
    state: raw.state,
    isDraft: raw.isDraft ?? false,
    project: toProjectState(raw),
    headRef: raw.headRefName ?? null,
    baseRef: raw.baseRefName ?? null,
    author: raw.author
      ? {
          login: raw.author.login,
          avatarUrl: raw.author.avatarUrl ?? null,
          url: raw.author.url ?? null,
          isBot: raw.author.__typename === "Bot",
        }
      : null,
    assigned,
    labels: full?.labels.nodes ?? [],
    updatedAt: full?.updatedAt ?? null,
    reviewDecision: raw.reviewDecision ?? null,
    hasConflicts: raw.mergeable === "CONFLICTING",
    checks: kind === "pr" ? checkState(raw) : null,
    checkRuns: (raw.commits?.nodes[0]?.commit.statusCheckRollup?.contexts.nodes ?? [])
      .filter((c) => c.__typename === "CheckRun" || c.__typename === "StatusContext")
      .map(toCheckRun),
    bodyHtml: openLinksInNewTab(raw.bodyHTML ?? ""),
    body: raw.body ?? "",
    isDependency: kind === "pr" && isDependency(raw),
    mergeStateStatus: raw.mergeStateStatus ?? null,
    changesRequestedBy: kind === "pr" ? openChangeRequesters(raw) : [],
    reviewers: kind === "pr" ? toReviewers(raw) : [],
    changeRequests: (raw.latestOpinionatedReviews?.nodes ?? [])
      .filter((r) => r.state === "CHANGES_REQUESTED")
      .map((r) => ({
        author: r.author?.login ?? "ghost",
        avatarUrl: r.author?.avatarUrl ?? null,
        body: r.body.trim(),
        url: r.url,
        submittedAt: r.submittedAt,
        commentCount: r.comments.totalCount,
        comments: r.comments.nodes.map((c) => ({ path: c.path, body: c.body.trim() })),
      })),
    blockedBy: (raw.blockedBy?.nodes ?? [])
      .filter((b) => b.state === "OPEN")
      .map((b) => ({ id: b.id, title: b.title, number: b.number, repo: b.repository.nameWithOwner })),
  };
}

const VIEWER_QUERY = /* GraphQL */ `
  query {
    viewer {
      login name url
      avatarUrl(size: 64)
      contributionsCollection {
        contributionCalendar {
          totalContributions
          weeks { contributionDays { date contributionCount contributionLevel weekday } }
        }
      }
    }
  }
`;

interface RawViewer {
  login: string;
  name: string | null;
  url: string;
  avatarUrl: string;
  contributionsCollection: {
    contributionCalendar: {
      totalContributions: number;
      weeks: { contributionDays: { date: string; contributionCount: number; contributionLevel: string; weekday: number }[] }[];
    };
  };
}

const LEVELS: Record<string, ContributionLevel> = {
  NONE: 0,
  FIRST_QUARTILE: 1,
  SECOND_QUARTILE: 2,
  THIRD_QUARTILE: 3,
  FOURTH_QUARTILE: 4,
};

/** Viewer for the header on every page; refreshed with each overview load, otherwise every 10 min. */
const VIEWER_TTL_MS = 10 * 60_000;
type ViewerCache = { value: Viewer | null; at: number; pending: Promise<Viewer> | null };
const viewerState = () => userState<ViewerCache>("viewer", () => ({ value: null, at: 0, pending: null }));

export async function getViewer(): Promise<Viewer> {
  const auth = await getAuth();
  const viewerCache = await viewerState();
  // Background refreshes outlive the request: they carry the user explicitly.
  const refresh = () =>
    (viewerCache.pending ??= runAs(auth, () => gql<{ viewer: RawViewer }>(VIEWER_QUERY, {}))
      .then(({ viewer }) => {
        viewerCache.value = toViewer(viewer);
        viewerCache.at = Date.now();
        return viewerCache.value;
      })
      .finally(() => {
        viewerCache.pending = null;
      }));
  if (!viewerCache.value) return refresh();
  if (Date.now() - viewerCache.at > VIEWER_TTL_MS) refresh().catch(() => {});
  return viewerCache.value;
}

function toViewer(raw: RawViewer): Viewer {
  const cal = raw.contributionsCollection.contributionCalendar;
  return {
    login: raw.login,
    name: raw.name,
    url: raw.url,
    avatarUrl: raw.avatarUrl,
    contributions: {
      total: cal.totalContributions,
      weeks: cal.weeks.map((w) =>
        w.contributionDays.map((d) => ({
          date: d.date,
          count: d.contributionCount,
          level: LEVELS[d.contributionLevel] ?? 0,
          weekday: d.weekday,
        })),
      ),
    },
  };
}

async function search(q: string, projects: boolean): Promise<RawNode[]> {
  const nodes: RawNode[] = [];
  let cursor: string | null = null;
  for (let page = 0; page < MAX_PAGES; page++) {
    const data: SearchResult = await gql<SearchResult>(searchQuery(projects), { q, cursor });
    for (const n of data.search.nodes) {
      if ("__typename" in n) nodes.push(n as RawNode);
    }
    if (!data.search.pageInfo.hasNextPage) break;
    cursor = data.search.pageInfo.endCursor;
  }
  return nodes;
}

/**
 * Items the user just created (or reopened) here. GitHub's search index lags behind (seconds to
 * minutes), so until the search returns them they are loaded by id.
 */
const createdState = () => userState<Map<string, number>>("created", () => new Map());
const CREATED_GRACE_MS = 15 * 60_000;

export async function rememberCreated(id: string) {
  (await createdState()).set(id, Date.now());
}

async function fetchCreated(missing: string[], projects: boolean): Promise<RawNode[]> {
  if (missing.length === 0) return [];
  const data = await gql<{ nodes: (RawNode | null)[] }>(byIdQuery(projects), { ids: missing });
  return data.nodes.filter((n): n is RawNode => !!n && "__typename" in n);
}

async function fetchAssigned(): Promise<{ viewer: Viewer; nodes: RawNode[]; reviewNodes: RawNode[] }> {
  const { data: { viewer: rawViewer }, scopes } = await requestGraphQL<{ viewer: RawViewer }>(VIEWER_QUERY, {});
  // GitHub Apps use permissions instead of OAuth scopes and omit this header.
  const projects = scopes === null || scopes.split(",").some((s) => ["project", "read:project"].includes(s.trim()));
  const viewer = toViewer(rawViewer);
  const viewerCache = await viewerState();
  viewerCache.value = viewer;
  viewerCache.at = Date.now();
  const created = await createdState();
  const [nodes, reviewNodes] = await Promise.all([
    search(`is:open assignee:${viewer.login} archived:false sort:updated-desc`, projects),
    search(`is:open is:pr review-requested:${viewer.login} archived:false sort:updated-desc`, projects),
  ]);

  const found = new Set(nodes.map((n) => n.id));
  for (const [id, at] of created) {
    if (found.has(id) || Date.now() - at > CREATED_GRACE_MS) created.delete(id);
  }
  try {
    nodes.unshift(...(await fetchCreated([...created.keys()], projects)));
  } catch (error) {
    console.error("[overview] created items:", error instanceof Error ? error.message : error);
  }
  return { viewer, nodes, reviewNodes };
}

/**
 * Builds the per-repository overview:
 * - every assigned issue becomes a group with the PRs that close it,
 * - every assigned PR that is not already shown under an assigned issue becomes
 *   its own group with the issues it closes.
 */
/** Reloads (refresh button, dev hot reload, several tabs) within this window share one result. */
const OVERVIEW_TTL_MS = 30_000;

type OverviewCache = { value: Overview | null; pending: Promise<Overview> | null; invalid?: boolean };
const overviewState = () => userState<OverviewCache>("overview", () => ({ value: null, pending: null }));

/**
 * The overview costs ~170 rate-limit points, so it is cached briefly and loads are
 * de-duplicated. If GitHub fails (e.g. the hourly limit), the last good result is
 * returned with `staleError` instead of failing the page.
 */
export async function getOverview(): Promise<Overview> {
  const auth = await getAuth();
  const store = await overviewState();
  const refresh = () =>
    (store.pending ??= runAs(auth, loadOverview)
      .then((value) => {
        store.invalid = false;
        return (store.value = value);
      })
      .finally(() => (store.pending = null)));

  if (store.value && !store.invalid) {
    // Stale-while-revalidate: the page renders at once from the last state while a
    // fresh one loads for the next visit; CI and review changes arrive live anyway.
    if (Date.now() - store.value.loadedAt >= OVERVIEW_TTL_MS) refresh().catch(() => undefined);
    return store.value;
  }

  const pending = refresh();
  try {
    return await pending;
  } catch (error) {
    if (store.value && !(error instanceof NotSignedInError)) {
      return { ...store.value, staleError: error instanceof Error ? error.message : String(error) };
    }
    throw error;
  }
}

async function loadOverview(): Promise<Overview> {
  const fetched = await fetchAssigned();
  const viewer = fetched.viewer;
  // GitHub's search index can lag a few seconds behind a merge or close.
  const nodes = fetched.nodes.filter((n) => n.state === "OPEN");
  const reviewNodes = fetched.reviewNodes.filter((n) => n.state === "OPEN");

  const issues = nodes.filter((n) => n.__typename === "Issue");
  const prs = nodes.filter((n) => n.__typename === "PullRequest");

  const assignedIds = new Set(nodes.map((n) => n.id));
  const prById = new Map(prs.map((p) => [p.id, p]));
  const repoUrls = new Map(nodes.map((n) => [n.repository.nameWithOwner, n.repository.url ?? ""]));

  const prItem = (ref: RawRef) => {
    const full = prById.get(ref.id);
    return toItem(full ?? ref, "pr", assignedIds.has(ref.id), full);
  };

  // Issue id -> PR ids linking to it (from both directions of the relation).
  const prsForIssue = new Map<string, Map<string, RawRef>>();
  const link = (issueId: string, pr: RawRef) => {
    if (!prsForIssue.has(issueId)) prsForIssue.set(issueId, new Map());
    prsForIssue.get(issueId)!.set(pr.id, pr);
  };
  for (const issue of issues) {
    for (const pr of issue.closedByPullRequestsReferences?.nodes ?? []) {
      if (pr.state === "OPEN") link(issue.id, pr);
    }
  }
  for (const pr of prs) {
    for (const issue of pr.closingIssuesReferences?.nodes ?? []) link(issue.id, pr);
  }

  const groupsByRepo = new Map<string, Group[]>();
  const push = (repo: string, group: Group) => {
    if (!groupsByRepo.has(repo)) groupsByRepo.set(repo, []);
    groupsByRepo.get(repo)!.push(group);
  };

  const prsShownUnderIssue = new Set<string>();
  for (const issue of issues) {
    const linked = [...(prsForIssue.get(issue.id)?.values() ?? [])].map(prItem);
    linked.forEach((p) => p.assigned && prsShownUnderIssue.add(p.id));
    push(issue.repository.nameWithOwner, {
      primary: toItem(issue, "issue", true, issue),
      linked,
    });
  }

  for (const pr of prs) {
    if (prsShownUnderIssue.has(pr.id)) continue;
    const linked = (pr.closingIssuesReferences?.nodes ?? []).map((i) =>
      toItem(i, "issue", assignedIds.has(i.id)),
    );
    push(pr.repository.nameWithOwner, { primary: toItem(pr, "pr", true, pr), linked });
  }

  const repos: RepoGroup[] = [...groupsByRepo.entries()]
    .map(([name, groups]) => {
      groups.sort((a, b) => (b.primary.updatedAt ?? "").localeCompare(a.primary.updatedAt ?? ""));
      const all = groups.flatMap((g) => [g.primary, ...g.linked]).filter((i) => i.assigned && i.repo === name);
      const unique = new Map(all.map((i) => [i.id, i]));
      return {
        name,
        url: repoUrls.get(name) || `https://github.com/${name}`,
        groups,
        issueCount: [...unique.values()].filter((i) => i.kind === "issue").length,
        prCount: [...unique.values()].filter((i) => i.kind === "pr").length,
      };
    })
    .sort((a, b) => a.name.localeCompare(b.name));

  const reviewRequests = reviewNodes.map((n) => toItem(n, "pr", assignedIds.has(n.id), n));

  return {
    viewer,
    login: viewer.login,
    repos,
    reviewRequests,
    totalIssues: issues.length,
    totalPrs: prs.length,
    loadedAt: Date.now(),
  };
}

export interface Comment {
  id: string;
  kind: "comment" | "review";
  author: string;
  avatarUrl: string | null;
  authorUrl: string | null;
  createdAt: string | null;
  url: string;
  bodyHtml: string;
  /** Raw markdown. */
  body: string;
  /** Reviews only. */
  reviewState: "APPROVED" | "CHANGES_REQUESTED" | "COMMENTED" | "DISMISSED" | "PENDING" | null;
  /** Reviews only: inline code comments. */
  codeComments: { id: string; path: string | null; bodyHtml: string; body: string; url: string }[];
}

const COMMENTS_QUERY = /* GraphQL */ `
  fragment Author on Actor { login avatarUrl(size: 64) url }
  fragment C on IssueComment { id url body bodyHTML createdAt author { ...Author } }
  query Comments($id: ID!) {
    node(id: $id) {
      __typename
      ... on Issue {
        comments(first: 100) { nodes { ...C } }
      }
      ... on PullRequest {
        timelineItems(first: 100, itemTypes: [ISSUE_COMMENT, PULL_REQUEST_REVIEW]) {
          nodes {
            __typename
            ... on IssueComment { ...C }
            ... on PullRequestReview {
              id url state body bodyHTML
              createdAt: submittedAt
              author { ...Author }
              comments(first: 50) { nodes { id path body bodyHTML url } }
            }
          }
        }
      }
    }
  }
`;

interface RawAuthor {
  login: string;
  avatarUrl: string;
  url: string;
}

interface RawComment {
  __typename?: "IssueComment" | "PullRequestReview";
  id: string;
  url: string;
  bodyHTML: string;
  body: string;
  createdAt: string | null;
  author: RawAuthor | null;
  state?: Comment["reviewState"];
  comments?: { nodes: { id: string; path: string | null; bodyHTML: string; body: string; url: string }[] };
}

function toComment(c: RawComment): Comment {
  const isReview = c.__typename === "PullRequestReview";
  return {
    id: c.id,
    kind: isReview ? "review" : "comment",
    author: c.author?.login ?? "ghost",
    avatarUrl: c.author?.avatarUrl ?? null,
    authorUrl: c.author?.url ?? null,
    createdAt: c.createdAt,
    url: c.url,
    bodyHtml: openLinksInNewTab(c.bodyHTML ?? ""),
    body: c.body ?? "",
    reviewState: isReview ? (c.state ?? null) : null,
    codeComments: (c.comments?.nodes ?? []).map((cc) => ({
      id: cc.id,
      path: cc.path,
      bodyHtml: openLinksInNewTab(cc.bodyHTML),
      body: cc.body,
      url: cc.url,
    })),
  };
}

/** Posts a conversation comment on an issue or PR and returns it. */
export async function addComment(subjectId: string, body: string): Promise<Comment> {
  const data = await gql<{ addComment: { commentEdge: { node: RawComment } | null } }>(
    `mutation AddComment($input: AddCommentInput!) {
      addComment(input: $input) {
        commentEdge { node { id url body bodyHTML createdAt author { login avatarUrl(size: 64) url } } }
      }
    }`,
    { input: { subjectId, body } },
  );
  const node = data.addComment.commentEdge?.node;
  if (!node) throw new Error("Kommentar wurde nicht angelegt.");
  return toComment({ ...node, __typename: "IssueComment" });
}

/** All conversation comments (and for PRs, reviews) of an issue or PR, oldest first. */
export async function getComments(id: string): Promise<Comment[]> {
  const data = await gql<{
    node:
      | { __typename: "Issue"; comments: { nodes: RawComment[] } }
      | { __typename: "PullRequest"; timelineItems: { nodes: RawComment[] } }
      | null;
  }>(COMMENTS_QUERY, { id });

  const node = data.node;
  if (!node) return [];
  const raw = node.__typename === "Issue" ? node.comments.nodes : node.timelineItems.nodes;

  return raw
    .filter((c) => c && "id" in c)
    .map(toComment)
    // Reviews without text or code comments (e.g. a review that only re-requested) add nothing.
    .filter((c) => c.kind === "comment" || c.bodyHtml || c.codeComments.length || c.reviewState === "APPROVED" || c.reviewState === "CHANGES_REQUESTED");
}

/** Latest conversation comment, to notify about new ones. */
export interface CommentActivity {
  count: number;
  lastAuthor: string | null;
  lastUrl: string | null;
  lastText: string;
}

/**
 * The parts of an item that change often. PR fields (CI, mergeability, review state)
 * are absent for issues, so merging this into an issue leaves it untouched.
 */
export interface LiveStatus {
  kind: ItemKind;
  comments: CommentActivity;
  checks?: CheckState | null;
  checkRuns?: CheckRun[];
  hasConflicts?: boolean;
  reviewDecision?: Item["reviewDecision"];
  mergeStateStatus?: MergeStateStatus | null;
  changesRequestedBy?: string[];
  isDraft?: boolean;
}

const LIVE_QUERY = /* GraphQL */ `
  query Live($ids: [ID!]!) {
    nodes(ids: $ids) {
      __typename
      ... on Issue {
        id
        comments(last: 1) { totalCount nodes { url bodyText author { login } } }
      }
      ... on PullRequest {
        id
        comments(last: 1) { totalCount nodes { url bodyText author { login } } }
        isDraft
        mergeable
        mergeStateStatus
        reviewDecision
        reviewRequests(first: 20) { nodes { requestedReviewer { __typename ... on User { login avatarUrl(size: 32) } } } }
        latestOpinionatedReviews(first: 20) { nodes { state author { login } } }
        commits(last: 1) {
          nodes {
            commit {
              statusCheckRollup {
                state
                contexts(first: 50) {
                  nodes {
                    __typename
                    ... on CheckRun { name status conclusion detailsUrl databaseId startedAt completedAt checkSuite { workflowRun { databaseId workflow { name } } } }
                    ... on StatusContext { context state targetUrl createdAt }
                  }
                }
              }
            }
          }
        }
      }
    }
  }
`;

interface RawLiveNode extends RawRef {
  __typename?: string;
  comments?: { totalCount: number; nodes: { url: string; bodyText: string; author: { login: string } | null }[] };
}

/** Cheap status poll (about 1 rate-limit point) for up to 100 issues and PRs. */
export async function getLiveStatus(ids: string[]): Promise<Record<string, LiveStatus>> {
  if (ids.length === 0) return {};
  const data = await gql<{ nodes: (RawLiveNode | null)[] }>(LIVE_QUERY, { ids });
  const result: Record<string, LiveStatus> = {};
  for (const node of data.nodes) {
    if (!node?.id) continue;
    const last = node.comments?.nodes[0];
    const comments: CommentActivity = {
      count: node.comments?.totalCount ?? 0,
      lastAuthor: last?.author?.login ?? null,
      lastUrl: last?.url ?? null,
      lastText: (last?.bodyText ?? "").replace(/\s+/g, " ").trim().slice(0, 160),
    };
    if (node.__typename === "Issue") {
      result[node.id] = { kind: "issue", comments };
      continue;
    }
    result[node.id] = {
      kind: "pr",
      comments,
      checks: checkState(node),
      checkRuns: (node.commits?.nodes[0]?.commit.statusCheckRollup?.contexts.nodes ?? [])
        .filter((c) => c.__typename === "CheckRun" || c.__typename === "StatusContext")
        .map(toCheckRun),
      hasConflicts: node.mergeable === "CONFLICTING",
      reviewDecision: node.reviewDecision ?? null,
      mergeStateStatus: node.mergeStateStatus ?? null,
      changesRequestedBy: openChangeRequesters(node),
      isDraft: node.isDraft ?? false,
    };
  }
  return result;
}

export type MergeMethod = "MERGE" | "SQUASH" | "REBASE";

export interface MergeInfo {
  number: number;
  title: string;
  repo: string;
  baseRefName: string;
  headRefName: string;
  headRefOid: string;
  methods: MergeMethod[];
  defaultMethod: MergeMethod;
  /** GitHub's default commit headline/body per method, as in its own merge box. */
  messages: Record<MergeMethod, { headline: string; body: string }>;
  /** Null when the PR may be merged, otherwise the reason it may not. */
  blockedReason: string | null;
}

const MERGE_INFO_QUERY = /* GraphQL */ `
  query MergeInfo($id: ID!) {
    node(id: $id) {
      ... on PullRequest {
        id number title state isDraft mergeable mergeStateStatus reviewDecision
        baseRefName headRefName headRefOid
        mergeHeadline: viewerMergeHeadlineText(mergeType: MERGE)
        mergeBody: viewerMergeBodyText(mergeType: MERGE)
        squashHeadline: viewerMergeHeadlineText(mergeType: SQUASH)
        squashBody: viewerMergeBodyText(mergeType: SQUASH)
        repository {
          nameWithOwner viewerPermission viewerDefaultMergeMethod
          mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed
        }
        commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
      }
    }
  }
`;

interface RawMergeInfo extends Omit<RawRef, "repository"> {
  isDraft: boolean;
  baseRefName: string;
  headRefName: string;
  headRefOid: string;
  mergeHeadline: string;
  mergeBody: string;
  squashHeadline: string;
  squashBody: string;
  repository: {
    nameWithOwner: string;
    viewerPermission: string | null;
    viewerDefaultMergeMethod: MergeMethod;
    mergeCommitAllowed: boolean;
    squashMergeAllowed: boolean;
    rebaseMergeAllowed: boolean;
  };
}

export async function getMergeInfo(id: string): Promise<MergeInfo> {
  const { node } = await gql<{ node: RawMergeInfo | null }>(MERGE_INFO_QUERY, { id });
  if (!node?.id) throw new Error("Pull Request nicht gefunden.");
  const repo = node.repository;
  const allowed: [MergeMethod, boolean][] = [
    ["MERGE", repo.mergeCommitAllowed],
    ["SQUASH", repo.squashMergeAllowed],
    ["REBASE", repo.rebaseMergeAllowed],
  ];
  const methods = allowed.filter(([, ok]) => ok).map(([method]) => method);

  return {
    number: node.number,
    title: node.title,
    repo: repo.nameWithOwner,
    baseRefName: node.baseRefName,
    headRefName: node.headRefName,
    headRefOid: node.headRefOid,
    methods,
    defaultMethod: methods.includes(repo.viewerDefaultMergeMethod) ? repo.viewerDefaultMergeMethod : methods[0],
    messages: {
      MERGE: { headline: node.mergeHeadline, body: node.mergeBody },
      SQUASH: { headline: node.squashHeadline, body: node.squashBody },
      REBASE: { headline: "", body: "" },
    },
    blockedReason:
      methods.length === 0
        ? "Das Repository erlaubt keine Merge-Methode."
        : !["WRITE", "MAINTAIN", "ADMIN"].includes(repo.viewerPermission ?? "")
          ? "Keine Schreibrechte für dieses Repository."
          : mergeBlockedReason({
              state: node.state,
              isDraft: node.isDraft,
              hasConflicts: node.mergeable === "CONFLICTING",
              reviewDecision: node.reviewDecision ?? null,
              checks: checkState(node as RawRef),
              mergeStateStatus: node.mergeStateStatus ?? null,
            }),
  };
}

/**
 * Merges a PR after re-checking on the server that it is fully green. `expectedHeadOid`
 * makes GitHub refuse the merge if new commits were pushed after the dialog opened.
 */
export async function mergePullRequest(input: {
  id: string;
  method: MergeMethod;
  headline: string;
  body: string;
  expectedHeadOid: string;
}): Promise<void> {
  const info = await getMergeInfo(input.id);
  if (info.blockedReason) throw new Error(info.blockedReason);
  if (!info.methods.includes(input.method)) throw new Error("Diese Merge-Methode ist im Repository nicht erlaubt.");
  if (info.headRefOid !== input.expectedHeadOid) {
    throw new Error("Es wurden neue Commits gepusht. Bitte den Dialog neu öffnen.");
  }

  await gql(
    `mutation Merge($input: MergePullRequestInput!) { mergePullRequest(input: $input) { pullRequest { merged } } }`,
    {
      input: {
        pullRequestId: input.id,
        mergeMethod: input.method,
        expectedHeadOid: input.expectedHeadOid,
        ...(input.method === "REBASE" ? {} : { commitHeadline: input.headline, commitBody: input.body }),
      },
    },
  );
}

/**
 * Switches an open PR between draft and ready for review
 * (convertPullRequestToDraft / markPullRequestReadyForReview). Returns the new state.
 */
export async function setPullRequestDraft(id: string, draft: boolean): Promise<boolean> {
  if (draft) {
    const data = await gql<{ convertPullRequestToDraft: { pullRequest: { isDraft: boolean } } }>(
      `mutation ToDraft($input: ConvertPullRequestToDraftInput!) { convertPullRequestToDraft(input: $input) { pullRequest { isDraft } } }`,
      { input: { pullRequestId: id } },
    );
    return data.convertPullRequestToDraft.pullRequest.isDraft;
  }
  const data = await gql<{ markPullRequestReadyForReview: { pullRequest: { isDraft: boolean } } }>(
    `mutation ReadyForReview($input: MarkPullRequestReadyForReviewInput!) { markPullRequestReadyForReview(input: $input) { pullRequest { isDraft } } }`,
    { input: { pullRequestId: id } },
  );
  return data.markPullRequestReadyForReview.pullRequest.isDraft;
}

/** Files a merge conflict most likely involves, plus what an agent needs to resolve it. */
export interface ConflictInfo {
  repo: string;
  number: number;
  title: string;
  url: string;
  baseRef: string;
  headRef: string;
  /** owner/name of the head branch's repository when it is a fork, else null. */
  headRepo: string | null;
  /** Changed by the PR and, since the branch point, on the base branch too. */
  files: string[];
}


/** REST call; uses the separate "core" rate limit, not the GraphQL budget. */
async function rest<T>(path: string): Promise<T> {
  const res = await github(path);
  if (!res.ok) throw new Error(`GitHub API antwortete mit ${res.status} ${res.statusText}`);
  return (await res.json()) as T;
}

interface RestCompare {
  merge_base_commit: { sha: string };
  files?: { filename: string; previous_filename?: string }[];
}

export async function getConflictInfo(repo: string, number: number): Promise<ConflictInfo> {
  const pr = await rest<{
    title: string;
    html_url: string;
    base: { ref: string };
    head: { ref: string; sha: string; repo: { full_name: string } | null };
  }>(`/repos/${repo}/pulls/${number}`);

  // `pr.base.sha` is the base as of the last PR update; compare with the branch as it is now.
  const base = encodeURIComponent(pr.base.ref);
  // PR side: everything the branch changed since it split off the base branch.
  const prSide = await rest<RestCompare>(`/repos/${repo}/compare/${base}...${pr.head.sha}`);
  // Base side: everything the base branch changed since that same point.
  const baseSide = await rest<RestCompare>(`/repos/${repo}/compare/${prSide.merge_base_commit.sha}...${base}`);

  const names = (c: RestCompare) =>
    new Set((c.files ?? []).flatMap((f) => (f.previous_filename ? [f.filename, f.previous_filename] : [f.filename])));
  const baseFiles = names(baseSide);
  const files = [...names(prSide)].filter((f) => baseFiles.has(f)).sort();

  const headRepo = pr.head.repo?.full_name;
  return {
    repo,
    number,
    title: pr.title,
    url: pr.html_url,
    baseRef: pr.base.ref,
    headRef: pr.head.ref,
    headRepo: headRepo && headRepo !== repo ? headRepo : null,
    files,
  };
}

export interface ProjectOption {
  id: string;
  title: string;
  /** Where the project lives, e.g. the organization or "Persönlich". */
  owner: string;
}

const PROJECTS_QUERY = /* GraphQL */ `
  query Projects($owner: String!, $name: String!) {
    viewer {
      login
      projectsV2(first: 20, orderBy: { field: UPDATED_AT, direction: DESC }) { nodes { id title closed } }
    }
    repository(owner: $owner, name: $name) {
      projectsV2(first: 20, orderBy: { field: UPDATED_AT, direction: DESC }) { nodes { id title closed } }
      owner {
        login
        ... on Organization {
          projectsV2(first: 30, orderBy: { field: UPDATED_AT, direction: DESC }) { nodes { id title closed } }
        }
      }
    }
  }
`;

interface RawProjects {
  nodes: ({ id: string; title: string; closed: boolean } | null)[];
}

/** Open GitHub Projects a new PR in this repository could be added to. */
export async function getProjectOptions(repo: string): Promise<ProjectOption[]> {
  const [owner, name] = repo.split("/");
  const data = await gql<{
    viewer: { login: string; projectsV2: RawProjects };
    repository: { projectsV2: RawProjects; owner: { login: string; projectsV2?: RawProjects } } | null;
  }>(PROJECTS_QUERY, { owner, name });

  const options = new Map<string, ProjectOption>();
  const add = (list: RawProjects | undefined, ownerLabel: string) => {
    for (const p of list?.nodes ?? []) if (p && !p.closed && !options.has(p.id)) options.set(p.id, { id: p.id, title: p.title, owner: ownerLabel });
  };
  add(data.repository?.projectsV2, repo);
  add(data.repository?.owner.projectsV2, data.repository?.owner.login ?? owner);
  add(data.viewer.projectsV2, "Persönlich");
  return [...options.values()];
}

export async function addToProject(projectId: string, contentId: string): Promise<void> {
  await gql(
    `mutation AddToProject($input: AddProjectV2ItemByIdInput!) { addProjectV2ItemById(input: $input) { item { id } } }`,
    { input: { projectId, contentId } },
  );
}

/** Drop the cached overview so the next render loads fresh data (e.g. after creating a PR). */
export async function invalidateOverview() {
  (await overviewState()).invalid = true;
}
