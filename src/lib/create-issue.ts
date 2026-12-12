import "server-only";
import {
  getProjectOptions,
  gql,
  invalidateOverview,
  rememberCreated,
  type ProjectOption,
} from "./github";
import { restGet, restSend } from "./github-rest";
import { getAuth, runAs } from "./auth/context";
import { userState } from "./auth/state";
import { setProjectStatus } from "./projects";
import { updateBlockedBy } from "./issue-links";

export interface IssueRepoOption {
  name: string;
  /** Whether the user may set assignees and project fields (write access). */
  canWrite: boolean;
}

const REPOS_QUERY = /* GraphQL */ `
  query IssueRepos {
    viewer {
      login
      repositories(
        first: 60
        affiliations: [OWNER, COLLABORATOR, ORGANIZATION_MEMBER]
        ownerAffiliations: [OWNER, COLLABORATOR, ORGANIZATION_MEMBER]
        orderBy: { field: PUSHED_AT, direction: DESC }
      ) {
        nodes {
          nameWithOwner
          hasIssuesEnabled
          isArchived
          viewerPermission
        }
      }
    }
  }
`;

export interface IssueRepos {
  viewer: string;
  repos: IssueRepoOption[];
}

/** The repository list barely changes: served from memory, refreshed in the background after this. */
const REPOS_TTL_MS = 10 * 60_000;
type ReposCache = {
  value: IssueRepos | null;
  at: number;
  pending: Promise<IssueRepos> | null;
};

/** Repositories the user can open issues in, most recently pushed first (cached). */
export async function getIssueRepos(): Promise<IssueRepos> {
  const auth = await getAuth();
  const reposCache = await userState<ReposCache>("issue-repos", () => ({
    value: null,
    at: 0,
    pending: null,
  }));
  const refresh = () =>
    (reposCache.pending ??= runAs(auth, fetchIssueRepos)
      .then((value) => {
        reposCache.value = value;
        reposCache.at = Date.now();
        return value;
      })
      .finally(() => {
        reposCache.pending = null;
      }));
  if (!reposCache.value) return refresh();
  if (Date.now() - reposCache.at > REPOS_TTL_MS) refresh().catch(() => {});
  return reposCache.value;
}

async function fetchIssueRepos(): Promise<IssueRepos> {
  const { viewer } = await gql<{
    viewer: {
      login: string;
      repositories: {
        nodes: {
          nameWithOwner: string;
          hasIssuesEnabled: boolean;
          isArchived: boolean;
          viewerPermission: string | null;
        }[];
      };
    };
  }>(REPOS_QUERY, {});
  return {
    viewer: viewer.login,
    repos: viewer.repositories.nodes
      .filter((r) => r.hasIssuesEnabled && !r.isArchived)
      .map((r) => ({
        name: r.nameWithOwner,
        canWrite: ["ADMIN", "MAINTAIN", "WRITE", "TRIAGE"].includes(
          r.viewerPermission ?? "",
        ),
      })),
  };
}

export interface PersonOption {
  login: string;
  avatarUrl: string;
}

export interface IssueRepoDetails {
  projects: ProjectOption[];
  projectsError: string | null;
  /** People issues can be assigned to (REST, ETag-cached). */
  assignees: PersonOption[];
  /** Body of the repository's plain markdown issue template, if it has exactly one. */
  template: string | null;
}

/** First markdown issue template (front matter stripped); YAML issue forms are not supported. */
async function issueTemplate(repo: string): Promise<string | null> {
  try {
    const { data } = await restGet<
      { name: string; type: string; download_url: string | null }[]
    >(`/repos/${repo}/contents/.github/ISSUE_TEMPLATE`);
    const md = data.filter((f) => f.type === "file" && /\.md$/i.test(f.name));
    if (md.length !== 1) return null;
    const { data: file } = await restGet<{ content: string }>(
      `/repos/${repo}/contents/.github/ISSUE_TEMPLATE/${md[0].name}`,
    );
    const text = Buffer.from(file.content, "base64").toString("utf8");
    return text.replace(/^---[\s\S]*?\n---\s*\n/, "").trim() || null;
  } catch {
    return null;
  }
}

export async function getIssueRepoDetails(
  repo: string,
): Promise<IssueRepoDetails> {
  const [projects, template, assignees] = await Promise.all([
    getProjectOptions(repo).then(
      (list) => ({ list, error: null }),
      (error: unknown) => ({
        list: [] as ProjectOption[],
        error: error instanceof Error ? error.message : String(error),
      }),
    ),
    issueTemplate(repo),
    restGet<{ login: string; avatar_url: string }[]>(
      `/repos/${repo}/assignees?per_page=100`,
    ).then(
      (r) =>
        r.data
          .map((a) => ({ login: a.login, avatarUrl: a.avatar_url }))
          .sort((a, b) => a.login.localeCompare(b.login)),
      () => [] as PersonOption[],
    ),
  ]);
  return {
    projects: projects.list,
    projectsError: projects.error,
    template,
    assignees,
  };
}

export interface CreatedIssue {
  number: number;
  url: string;
  warnings: string[];
}

export async function createIssue(input: {
  repo: string;
  title: string;
  body: string;
  assignees: string[];
  /** Node ids of issues that block the new one. */
  blockedBy: string[];
  projectId: string | null;
  statusOptionId: string | null;
  sprintId: string | null;
}): Promise<CreatedIssue> {
  const { data: viewer } = await restGet<{ login: string }>("/user");
  const issue = await restSend<{
    number: number;
    node_id: string;
    html_url: string;
  }>("POST", `/repos/${input.repo}/issues`, {
    title: input.title,
    body: input.body,
    ...(input.assignees.length > 0 ? { assignees: input.assignees } : {}),
  });
  // Shown in the list right away, before GitHub's search index has it.
  if (input.assignees.includes(viewer.login))
    await rememberCreated(issue.node_id);

  const warnings: string[] = [];
  for (const failure of await updateBlockedBy(issue.node_id, input.blockedBy, [])) {
    warnings.push(`Blockiert durch: ${failure}`);
  }
  if (input.projectId) {
    try {
      await setProjectStatus({
        contentId: issue.node_id,
        projectId: input.projectId,
        statusOptionId: input.statusOptionId,
        sprintId: input.sprintId,
      });
    } catch (error) {
      warnings.push(
        `Projekt: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }
  await invalidateOverview();
  return { number: issue.number, url: issue.html_url, warnings };
}
