import "server-only";
import { getProjectOptions, invalidateOverview, rememberCreated, type ProjectOption } from "./github";
import { getProjectState, setProjectStatus, type ContentProjectState } from "./projects";
import { restGet, restSend } from "./github-rest";
import { refreshPushes } from "./live-poller";

export interface ReviewerOption {
  login: string;
  avatarUrl: string;
}

export interface PrDraft {
  repo: string;
  head: string;
  base: string;
  title: string;
  body: string;
  /** True when the body comes from the repository's pull request template. */
  fromTemplate: boolean;
  /** Issue referenced by number in the branch name; its title is the suggested PR title. */
  issue: { id: string; number: number; title: string; url: string } | null;
  /** Where the linked issue sits on its project board: the PR starts there too. */
  issueProject: ContentProjectState | null;
  commitCount: number;
  viewer: string;
  reviewers: ReviewerOption[];
  projects: ProjectOption[];
  /** Set when projects could not be loaded (e.g. GraphQL limit); the dialog still works. */
  projectsError: string | null;
}

const TEMPLATE_PATHS = [
  ".github/pull_request_template.md",
  ".github/PULL_REQUEST_TEMPLATE.md",
  "pull_request_template.md",
  "PULL_REQUEST_TEMPLATE.md",
  "docs/pull_request_template.md",
];

async function pullRequestTemplate(repo: string, ref: string): Promise<string | null> {
  for (const path of TEMPLATE_PATHS) {
    try {
      const { data } = await restGet<{ content?: string; encoding?: string }>(
        `/repos/${repo}/contents/${path}?ref=${encodeURIComponent(ref)}`,
      );
      if (data.content && data.encoding === "base64") return Buffer.from(data.content, "base64").toString("utf8");
    } catch {
      // not there, try the next location
    }
  }
  return null;
}

/**
 * Issue numbers a branch name refers to, most likely first: "feat/#43-sheets", "43-fix-login",
 * "issue-43", "fix/GH-43". A number must stand on its own (not part of "v2", "oauth2" or a version like "1.2").
 */
export function issueNumbersInBranch(branch: string): number[] {
  const numbers: number[] = [];
  for (const match of branch.matchAll(/(?:^|[/_-])(?:#|gh-|issue-?)?(\d{1,7})(?=$|[/_-])/gi)) {
    const n = Number(match[1]);
    if (n > 0 && !numbers.includes(n)) numbers.push(n);
  }
  return numbers;
}

/** The first number in the branch name that is an issue (not a PR) of this repository. */
async function issueFromBranch(repo: string, branch: string): Promise<PrDraft["issue"]> {
  for (const n of issueNumbersInBranch(branch).slice(0, 3)) {
    try {
      const { data } = await restGet<{ node_id: string; number: number; title: string; html_url: string; pull_request?: unknown }>(
        `/repos/${repo}/issues/${n}`,
      );
      if (!data.pull_request) return { id: data.node_id, number: data.number, title: data.title, url: data.html_url };
    } catch {
      // no such issue, try the next number
    }
  }
  return null;
}

/**
 * Appends "Closes #n" so GitHub links the PR to the issue (and closes it on merge),
 * unless the text already closes that issue.
 */
function withClosingReference(body: string, issue: number | null): string {
  if (issue === null) return body;
  const alreadyCloses = new RegExp(`\\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\\s*:?\\s+#${issue}\\b`, "i");
  if (alreadyCloses.test(body)) return body;
  const trimmed = body.trimEnd();
  return `${trimmed}${trimmed ? "\n\n" : ""}Closes #${issue}`;
}

/** "feat/add-sftp_action" → "Feat/add sftp action", as GitHub suggests for multi-commit branches. */
function titleFromBranch(branch: string) {
  const text = branch.replace(/[-_]+/g, " ").trim();
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** Defaults for the "create pull request" dialog, the way GitHub fills its compare page. */
export async function getPrDraft(repo: string, head: string): Promise<PrDraft> {
  const [{ data: repoInfo }, { data: viewer }] = await Promise.all([
    restGet<{ default_branch: string }>(`/repos/${repo}`),
    restGet<{ login: string }>("/user"),
  ]);
  const base = repoInfo.default_branch;

  const { data: compare } = await restGet<{ ahead_by: number; commits: { commit: { message: string } }[] }>(
    `/repos/${repo}/compare/${encodeURIComponent(base)}...${encodeURIComponent(head)}`,
  );
  if (compare.ahead_by === 0) throw new Error(`\`${head}\` enthält keine Commits, die nicht schon in \`${base}\` sind.`);

  const [template, assignees, projects, issue] = await Promise.all([
    pullRequestTemplate(repo, base),
    restGet<{ login: string; avatar_url: string }[]>(`/repos/${repo}/assignees?per_page=100`).then((r) => r.data),
    getProjectOptions(repo).then(
      (list) => ({ list, error: null }),
      (error: unknown) => ({ list: [] as ProjectOption[], error: error instanceof Error ? error.message : String(error) }),
    ),
    issueFromBranch(repo, head),
  ]);

  // Linked issue: its title. Otherwise one commit: its message (like GitHub). Several: the branch name.
  const single = compare.commits.length === 1 ? compare.commits[0].commit.message : null;
  const [firstLine, ...rest] = (single ?? "").split("\n");
  const issueProject = issue ? await getProjectState(issue.id).catch(() => null) : null;
  const title = issue ? issue.title : single ? firstLine.trim() : titleFromBranch(head);
  const commitBody = rest.join("\n").trim();

  return {
    repo,
    head,
    base,
    title,
    body: withClosingReference(template ?? commitBody, issue?.number ?? null),
    fromTemplate: template !== null,
    issue,
    issueProject,
    commitCount: compare.ahead_by,
    viewer: viewer.login,
    reviewers: assignees
      .filter((a) => a.login !== viewer.login)
      .map((a) => ({ login: a.login, avatarUrl: a.avatar_url }))
      .sort((a, b) => a.login.localeCompare(b.login)),
    projects: projects.list,
    projectsError: projects.error,
  };
}

export interface CreatedPr {
  number: number;
  url: string;
  /** Steps after creating the PR that failed (it exists either way). */
  warnings: string[];
}

/** Opens the PR, assigns the user, requests reviews and adds it to a project. */
export async function createPullRequest(input: {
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
  /** The issue the PR closes; it gets the same status. */
  issueId: string | null;
}): Promise<CreatedPr> {
  const { data: viewer } = await restGet<{ login: string }>("/user");
  const pr = await restSend<{ number: number; node_id: string; html_url: string }>("POST", `/repos/${input.repo}/pulls`, {
    title: input.title,
    head: input.head,
    base: input.base,
    body: input.body,
    draft: input.draft,
  });

  const warnings: string[] = [];
  const step = async (label: string, run: () => Promise<unknown>) => {
    try {
      await run();
    } catch (error) {
      warnings.push(`${label}: ${error instanceof Error ? error.message : String(error)}`);
    }
  };

  await Promise.all([
    step("Zuweisen", async () => {
      await restSend("POST", `/repos/${input.repo}/issues/${pr.number}/assignees`, { assignees: [viewer.login] });
      // Listed right away, before GitHub's search index has it.
      await rememberCreated(pr.node_id);
    }),
    input.reviewers.length > 0 &&
      step("Reviewer anfragen", () =>
        restSend("POST", `/repos/${input.repo}/pulls/${pr.number}/requested_reviewers`, { reviewers: input.reviewers }),
      ),
    input.projectId &&
      step("Projekt", () =>
        setProjectStatus({
          contentId: pr.node_id,
          projectId: input.projectId!,
          statusOptionId: input.statusOptionId,
          sprintId: input.sprintId,
          alsoSync: input.issueId && input.statusOptionId ? [input.issueId] : [],
        }),
      ),
  ]);

  await invalidateOverview();
  await refreshPushes();
  return { number: pr.number, url: pr.html_url, warnings };
}
