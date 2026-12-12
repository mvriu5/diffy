import "server-only";
import { gql, invalidateOverview } from "./github";

/** An issue to pick as a blocker, from any repository. */
export interface IssueOption {
  id: string;
  number: number;
  title: string;
  /** owner/name */
  repo: string;
}

interface RawIssue {
  __typename?: string;
  id: string;
  number: number;
  title: string;
  repository: { nameWithOwner: string };
}

const ISSUE_FIELDS = "id number title repository { nameWithOwner }";

function toOption(raw: RawIssue): IssueOption {
  return { id: raw.id, number: raw.number, title: raw.title, repo: raw.repository.nameWithOwner };
}

/** "owner/name#12" or an issue URL. */
const ISSUE_REF = /^(?:https?:\/\/github\.com\/)?([\w.-]+\/[\w.-]+)(?:#|\/issues\/)(\d+)\/?$/;
/** "12" or "#12": an issue of the current repository. */
const ISSUE_NUMBER = /^#?(\d+)$/;
/** The user scoped the search themselves (repo:, org:, user:). */
const HAS_SCOPE = /\b(?:repo|org|user):\S+/;

async function issueByNumber(repo: string, number: number): Promise<IssueOption | null> {
  const [owner, name] = repo.split("/");
  const data = await gql<{ repository: { issue: RawIssue | null } | null }>(
    `query ($owner: String!, $name: String!, $number: Int!) {
      repository(owner: $owner, name: $name) { issue(number: $number) { ${ISSUE_FIELDS} } }
    }`,
    { owner, name, number },
  ).catch(() => null);
  const issue = data?.repository?.issue;
  return issue ? toOption(issue) : null;
}

async function openIssuesOf(repo: string): Promise<IssueOption[]> {
  const [owner, name] = repo.split("/");
  const data = await gql<{ repository: { issues: { nodes: RawIssue[] } } | null }>(
    `query ($owner: String!, $name: String!) {
      repository(owner: $owner, name: $name) {
        issues(first: 50, states: OPEN, orderBy: { field: UPDATED_AT, direction: DESC }) { nodes { ${ISSUE_FIELDS} } }
      }
    }`,
    { owner, name },
  );
  return (data.repository?.issues.nodes ?? []).map(toOption);
}

/**
 * Issues to choose as blockers. Empty query: open issues of `repo`. A reference
 * ("owner/name#12", URL, "#12") resolves that issue. Text searches open issues
 * of the repository owner's account, or wherever the query scopes it (repo:, org:).
 */
export async function searchIssues(repo: string, query: string): Promise<IssueOption[]> {
  const q = query.trim();
  if (!q) return openIssuesOf(repo);

  const ref = ISSUE_REF.exec(q);
  if (ref) {
    const issue = await issueByNumber(ref[1], Number(ref[2]));
    return issue ? [issue] : [];
  }

  const owner = repo.split("/")[0];
  const scope = HAS_SCOPE.test(q) ? "" : ` user:${owner}`;
  const number = ISSUE_NUMBER.exec(q);
  const [direct, found] = await Promise.all([
    number ? issueByNumber(repo, Number(number[1])) : Promise.resolve(null),
    gql<{ search: { nodes: RawIssue[] } }>(
      `query ($q: String!) {
        search(query: $q, type: ISSUE, first: 20) { nodes { __typename ... on Issue { ${ISSUE_FIELDS} } } }
      }`,
      { q: `is:issue is:open archived:false ${q.replace(/^#/, "")}${scope}` },
    ),
  ]);
  const results = found.search.nodes.filter((n) => n.__typename === "Issue").map(toOption);
  // Same repository first, then the rest as GitHub ranks them.
  results.sort((a, b) => Number(b.repo === repo) - Number(a.repo === repo));
  return direct ? [direct, ...results.filter((r) => r.id !== direct.id)] : results;
}

/** Adds and removes "blocked by" links of one issue; returns messages for links that failed. */
export async function updateBlockedBy(issueId: string, add: string[], remove: string[]): Promise<string[]> {
  const failures: string[] = [];
  for (const [blockingIssueId, mutation] of [
    ...add.map((id) => [id, "addBlockedBy"] as const),
    ...remove.map((id) => [id, "removeBlockedBy"] as const),
  ]) {
    try {
      await gql(
        `mutation ($issue: ID!, $blocking: ID!) {
          ${mutation}(input: { issueId: $issue, blockingIssueId: $blocking }) { clientMutationId }
        }`,
        { issue: issueId, blocking: blockingIssueId },
      );
    } catch (error) {
      failures.push(error instanceof Error ? error.message : String(error));
    }
  }
  if (add.length + remove.length > failures.length) await invalidateOverview();
  return failures;
}
