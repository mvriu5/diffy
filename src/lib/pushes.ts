import "server-only";
import { getRateBudget, gql } from "./github";
import { getAuth, type Auth } from "./auth/context";
import { userState } from "./auth/state";
import { stateFor } from "./auth/user-state";
import { restGet } from "./github-rest";

/** A branch the user pushed to recently that has no open pull request yet. */
export interface RecentPush {
  repo: string;
  branch: string;
  /** Commit after the push; dismissing is remembered per head, so a new push shows again. */
  head: string;
  pushedAt: string;
  defaultBranch: string;
}

/** Like GitHub's "had recent pushes" banner. */
const WINDOW_MS = 60 * 60_000;
/** Skip polling when the GraphQL budget is this low; the overview needs it more. */
const MIN_BUDGET = 200;

/*
 * GitHub's events feed lags by minutes to hours, so pushes are detected from the
 * repositories themselves: a cheap query lists the user's most recently pushed repos
 * (1 point); only a repo whose pushedAt changed has its branches loaded, and branches
 * that are new or moved since the last look (with a commit by the user) count as pushed.
 */

const RECENT_REPOS_QUERY = /* GraphQL */ `
  query RecentRepos {
    viewer {
      login
      repositories(first: 10, affiliations: [OWNER, COLLABORATOR, ORGANIZATION_MEMBER], orderBy: { field: PUSHED_AT, direction: DESC }) {
        nodes {
          nameWithOwner pushedAt isArchived
          defaultBranchRef {
            name
            target { ... on Commit { oid url messageHeadline statusCheckRollup { state } } }
          }
        }
      }
      repositoriesContributedTo(
        first: 25
        includeUserRepositories: true
        contributionTypes: [COMMIT, PULL_REQUEST, ISSUE, PULL_REQUEST_REVIEW, REPOSITORY]
        orderBy: { field: PUSHED_AT, direction: DESC }
      ) {
        nodes {
          nameWithOwner pushedAt isArchived
          defaultBranchRef {
            name
            target { ... on Commit { oid url messageHeadline statusCheckRollup { state } } }
          }
        }
      }
    }
  }
`;

const BRANCHES_QUERY = /* GraphQL */ `
  query Branches($owner: String!, $name: String!) {
    repository(owner: $owner, name: $name) {
      defaultBranchRef { name }
      refs(refPrefix: "refs/heads/", first: 100) {
        nodes {
          name
          target {
            ... on Commit { oid committedDate author { user { login } } committer { user { login } } }
          }
        }
      }
    }
  }
`;

interface RawBranch {
  name: string;
  target: {
    oid?: string;
    committedDate?: string;
    author?: { user: { login: string } | null } | null;
    committer?: { user: { login: string } | null } | null;
  } | null;
}

interface RepoSnapshot {
  pushedAt: string;
  defaultBranch: string;
  /** branch → head oid at the last look */
  heads: Map<string, string>;
}

/** Per user: what their branches looked like, detected pushes, default-branch CI. */
interface PushState {
  repos: Map<string, RepoSnapshot>;
  /** "repo#branch" → detected push */
  pushes: Map<string, RecentPush>;
  /** pushed_at signature of /user/repos at the last look */
  signature: string | null;
  main: MainStatus[];
}
const newState = (): PushState => ({ repos: new Map(), pushes: new Map(), signature: null, main: [] });
const pushState = () => userState<PushState>("pushes", newState);

async function loadBranches(repo: string): Promise<{ defaultBranch: string; branches: RawBranch[] }> {
  const [owner, name] = repo.split("/");
  const data = await gql<{ repository: { defaultBranchRef: { name: string } | null; refs: { nodes: RawBranch[] } } | null }>(
    BRANCHES_QUERY,
    { owner, name },
  );
  return {
    defaultBranch: data.repository?.defaultBranchRef?.name ?? "main",
    branches: data.repository?.refs.nodes ?? [],
  };
}

function byUser(branch: RawBranch, login: string) {
  return branch.target?.author?.user?.login === login || branch.target?.committer?.user?.login === login;
}

/** Record pushes for one repo by comparing its branches with the previous look. */
async function scanRepo(state: PushState, repo: string, pushedAt: string, login: string) {
  const previous = state.repos.get(repo);
  const { defaultBranch, branches } = await loadBranches(repo);
  const heads = new Map<string, string>();

  for (const branch of branches) {
    const oid = branch.target?.oid;
    if (!oid) continue;
    heads.set(branch.name, oid);
    if (branch.name === defaultBranch || !byUser(branch, login)) continue;

    const key = `${repo}#${branch.name}`;
    if (previous) {
      // Seen before: only a new branch or a moved head is a push, timed by when we saw it.
      if (previous.heads.get(branch.name) !== oid) {
        state.pushes.set(key, { repo, branch: branch.name, head: oid, pushedAt: new Date().toISOString(), defaultBranch });
      }
    } else if (branch.target?.committedDate && Date.now() - Date.parse(branch.target.committedDate) < WINDOW_MS) {
      // First look (e.g. after a server start): recent commits by the user stand in for pushes.
      state.pushes.set(key, { repo, branch: branch.name, head: oid, pushedAt: branch.target.committedDate, defaultBranch });
    }
  }

  // Branches that were deleted are no longer suggestions.
  for (const [key, push] of state.pushes) {
    if (push.repo === repo && !heads.has(push.branch)) state.pushes.delete(key);
  }
  state.repos.set(repo, { pushedAt, defaultBranch, heads });
}


/**
 * Free push detection: the user's repositories ordered by last push, over REST with an
 * ETag. GitHub answers an unchanged list with 304, which costs no rate limit, so this
 * can run every few seconds; a push anywhere moves a `pushed_at` and returns true.
 * Repositories the user only contributes to (no membership) are not listed here.
 */
export async function userReposPushed(): Promise<boolean> {
  const { data } = await restGet<{ full_name: string; pushed_at: string | null }[]>(
    "/user/repos?sort=pushed&direction=desc&per_page=20&affiliation=owner,collaborator,organization_member",
  );
  const signature = data.map((r) => `${r.full_name}@${r.pushed_at}`).join(",");
  const pushWatch = await pushState();
  const changed = pushWatch.signature !== null && signature !== pushWatch.signature;
  pushWatch.signature = signature;
  return changed;
}

async function hasOpenPr(repo: string, branch: string): Promise<boolean> {
  const owner = repo.split("/")[0];
  const q = `/repos/${repo}/pulls?state=open&per_page=1&head=${encodeURIComponent(`${owner}:${branch}`)}`;
  return (await restGet<unknown[]>(q)).data.length > 0;
}

/**
 * Pushes by the user in the last hour to non-default branches without an open PR.
 * Costs 1 GraphQL point per call, plus ~2 per repository that was pushed to since the last call.
 */
/** CI state of a repository's default branch (for the "main is red" warning). */
export interface MainStatus {
  repo: string;
  branch: string;
  sha: string;
  state: "success" | "failure" | "pending" | null;
  url: string;
  message: string;
}

interface RawRepoWithMain {
  isArchived: boolean;
  defaultBranchRef: {
    name: string;
    target: { oid?: string; url?: string; messageHeadline?: string; statusCheckRollup?: { state: string } | null } | null;
  } | null;
}

function toMainStatus(r: RawRepoWithMain & { nameWithOwner: string }): MainStatus {
  const target = r.defaultBranchRef!.target;
  const raw = target?.statusCheckRollup?.state;
  return {
    repo: r.nameWithOwner,
    branch: r.defaultBranchRef!.name,
    sha: target?.oid ?? "",
    state: !raw ? null : raw === "SUCCESS" ? "success" : raw === "FAILURE" || raw === "ERROR" ? "failure" : "pending",
    url: target?.url ? `${target.url}/checks` : `https://github.com/${r.nameWithOwner}/actions`,
    message: target?.messageHeadline ?? "",
  };
}

const MAIN_WINDOW_MS = 14 * 86_400_000;

/** Default-branch CI state of the user's recently pushed repositories, as of the last push poll. */
export function getMainStatuses(auth: Auth): MainStatus[] {
  return stateFor(auth, "pushes", newState).main;
}

/**
 * `scan: false` skips the GraphQL look at the repositories (branches and default-branch
 * CI) and only re-checks the known pushes for PRs (REST, ETag-cached, usually free).
 */
export async function getRecentPushes({ scan = true }: { scan?: boolean } = {}): Promise<RecentPush[]> {
  const state = await pushState();
  const budget = getRateBudget(await getAuth());
  if (scan && (!budget || budget.remaining > MIN_BUDGET)) {
    const { viewer } = await gql<{
      viewer: {
        login: string;
        repositories: { nodes: (RawRepoWithMain & { nameWithOwner: string; pushedAt: string | null })[] };
        repositoriesContributedTo: { nodes: (RawRepoWithMain & { nameWithOwner: string; pushedAt: string | null })[] };
      };
    }>(RECENT_REPOS_QUERY, {});

    // Watched default branches: repositories pushed to within the last two weeks.
    const watched = new Map(
      [...viewer.repositories.nodes, ...viewer.repositoriesContributedTo.nodes]
        .filter((r) => !r.isArchived && r.defaultBranchRef && r.pushedAt && Date.now() - Date.parse(r.pushedAt) < MAIN_WINDOW_MS)
        .map((r) => [r.nameWithOwner, toMainStatus(r)]),
    );
    state.main = [...watched.values()];

    const recent = new Map<string, string>();
    for (const repo of [...viewer.repositories.nodes, ...viewer.repositoriesContributedTo.nodes]) {
      if (repo.pushedAt && Date.now() - Date.parse(repo.pushedAt) < WINDOW_MS) recent.set(repo.nameWithOwner, repo.pushedAt);
    }

    for (const [repo, pushedAt] of recent) {
      if (state.repos.get(repo)?.pushedAt === pushedAt) continue; // nothing pushed since the last look
      try {
        await scanRepo(state, repo, pushedAt, viewer.login);
      } catch (error) {
        console.error(`[pushes] ${repo}:`, error instanceof Error ? error.message : error);
      }
    }
  }

  for (const [key, push] of state.pushes) {
    if (Date.now() - Date.parse(push.pushedAt) > WINDOW_MS) state.pushes.delete(key);
  }

  const candidates = await Promise.all(
    [...state.pushes.values()].map(async (push) => {
      try {
        return (await hasOpenPr(push.repo, push.branch)) ? null : push;
      } catch {
        return null;
      }
    }),
  );
  return candidates.filter((p): p is RecentPush => p !== null).sort((a, b) => b.pushedAt.localeCompare(a.pushedAt));
}
