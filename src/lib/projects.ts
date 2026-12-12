import "server-only";
import { userState } from "./auth/state";
import { gql, invalidateOverview, type ProjectState } from "./github";

/** GitHub Projects (v2): the Status and Sprint fields of a project board. */

export type ProjectColor = "GRAY" | "BLUE" | "GREEN" | "YELLOW" | "ORANGE" | "RED" | "PINK" | "PURPLE";

export interface StatusOption {
  id: string;
  name: string;
  color: ProjectColor;
}

export interface SprintOption {
  id: string;
  title: string;
  startDate: string;
  duration: number;
  current: boolean;
}

export interface ProjectFields {
  projectId: string;
  title: string;
  statusFieldId: string | null;
  statuses: StatusOption[];
  sprintFieldId: string | null;
  /** Current and upcoming iterations, current first. */
  sprints: SprintOption[];
}

/** Field names looked up case-insensitively; the first match wins. */
const STATUS_NAMES = ["status"];
const SPRINT_NAMES = ["sprint", "iteration"];

const FIELDS_QUERY = /* GraphQL */ `
  query ProjectFields($id: ID!) {
    node(id: $id) {
      ... on ProjectV2 {
        id
        title
        fields(first: 50) {
          nodes {
            __typename
            ... on ProjectV2FieldCommon { id name dataType }
            ... on ProjectV2SingleSelectField { options { id name color } }
            ... on ProjectV2IterationField { configuration { iterations { id title startDate duration } } }
          }
        }
      }
    }
  }
`;

interface RawField {
  id: string;
  name: string;
  dataType: string;
  options?: StatusOption[];
  configuration?: { iterations: { id: string; title: string; startDate: string; duration: number }[] };
}

const CACHE_MS = 10 * 60_000;
export async function getProjectFields(projectId: string): Promise<ProjectFields> {
  // Per user: someone without access to the project must not get its fields from the cache.
  const fieldCache = await userState<Map<string, { at: number; value: ProjectFields }>>("project-fields", () => new Map());
  const cached = fieldCache.get(projectId);
  if (cached && Date.now() - cached.at < CACHE_MS) return cached.value;

  const { node } = await gql<{ node: { id: string; title: string; fields: { nodes: RawField[] } } | null }>(FIELDS_QUERY, {
    id: projectId,
  });
  if (!node) throw new Error("Projekt nicht gefunden.");

  const fields = node.fields.nodes.filter((f) => f?.id);
  const find = (type: string, names: string[]) =>
    fields.find((f) => f.dataType === type && names.includes(f.name.toLowerCase()));
  const status = find("SINGLE_SELECT", STATUS_NAMES);
  const sprint = find("ITERATION", SPRINT_NAMES) ?? fields.find((f) => f.dataType === "ITERATION");

  const today = new Date().toISOString().slice(0, 10);
  const sprints = (sprint?.configuration?.iterations ?? []).map((it) => {
    const end = new Date(Date.parse(it.startDate) + it.duration * 86_400_000).toISOString().slice(0, 10);
    return { ...it, current: it.startDate <= today && today < end };
  });

  const value: ProjectFields = {
    projectId: node.id,
    title: node.title,
    statusFieldId: status?.id ?? null,
    statuses: status?.options ?? [],
    sprintFieldId: sprint?.id ?? null,
    sprints: sprints.sort((a, b) => Number(b.current) - Number(a.current) || a.startDate.localeCompare(b.startDate)),
  };
  fieldCache.set(projectId, { at: Date.now(), value });
  return value;
}

/** Adds the issue/PR to the project (no-op if it is already there) and returns its item id. */
async function ensureItem(projectId: string, contentId: string): Promise<string> {
  const data = await gql<{ addProjectV2ItemById: { item: { id: string } } }>(
    `mutation Ensure($input: AddProjectV2ItemByIdInput!) { addProjectV2ItemById(input: $input) { item { id } } }`,
    { input: { projectId, contentId } },
  );
  return data.addProjectV2ItemById.item.id;
}

async function setField(
  projectId: string,
  itemId: string,
  fieldId: string,
  value: { singleSelectOptionId: string } | { iterationId: string } | null,
) {
  if (value === null) {
    await gql(
      `mutation Clear($input: ClearProjectV2ItemFieldValueInput!) { clearProjectV2ItemFieldValue(input: $input) { projectV2Item { id } } }`,
      { input: { projectId, itemId, fieldId } },
    );
    return;
  }
  await gql(
    `mutation Set($input: UpdateProjectV2ItemFieldValueInput!) { updateProjectV2ItemFieldValue(input: $input) { projectV2Item { id } } }`,
    { input: { projectId, itemId, fieldId, value } },
  );
}

/** Open PRs that close an issue, or the issues a PR closes. */
async function linkedContent(contentId: string): Promise<string[]> {
  const { node } = await gql<{
    node:
      | { __typename: "Issue"; closedByPullRequestsReferences: { nodes: { id: string; state: string }[] } }
      | { __typename: "PullRequest"; closingIssuesReferences: { nodes: { id: string; state: string }[] } }
      | null;
  }>(
    `query Linked($id: ID!) {
      node(id: $id) {
        __typename
        ... on Issue { closedByPullRequestsReferences(first: 10, includeClosedPrs: false) { nodes { id state } } }
        ... on PullRequest { closingIssuesReferences(first: 10) { nodes { id state } } }
      }
    }`,
    { id: contentId },
  );
  if (!node) return [];
  const list = node.__typename === "Issue" ? node.closedByPullRequestsReferences.nodes : node.closingIssuesReferences.nodes;
  return list.filter((n) => n.state === "OPEN").map((n) => n.id);
}

/**
 * Sets Status (and optionally Sprint) of an issue or PR in a project, and the same
 * Status on its linked counterparts (the PRs closing an issue / the issues a PR closes),
 * adding them to the project where needed. Returns the ids of all updated issues/PRs.
 */
export async function setProjectStatus(input: {
  contentId: string;
  projectId: string;
  statusOptionId: string | null;
  /** undefined: leave the sprint alone; null: clear it. */
  sprintId?: string | null;
  /** Extra issues/PRs to sync, e.g. the issue a just-created PR will close. */
  alsoSync?: string[];
}): Promise<string[]> {
  const fields = await getProjectFields(input.projectId);
  if (input.statusOptionId && !fields.statuses.some((s) => s.id === input.statusOptionId)) {
    throw new Error("Unbekannter Status.");
  }

  const linked = await linkedContent(input.contentId).catch(() => []);
  const targets = [...new Set([input.contentId, ...linked, ...(input.alsoSync ?? [])])];

  await Promise.all(
    targets.map(async (contentId) => {
      const itemId = await ensureItem(input.projectId, contentId);
      const isMain = contentId === input.contentId;
      if (fields.statusFieldId && input.statusOptionId !== undefined) {
        await setField(
          input.projectId,
          itemId,
          fields.statusFieldId,
          input.statusOptionId ? { singleSelectOptionId: input.statusOptionId } : null,
        );
      }
      // The sprint is only set on the item it was chosen for.
      if (isMain && fields.sprintFieldId && input.sprintId !== undefined) {
        await setField(input.projectId, itemId, fields.sprintFieldId, input.sprintId ? { iterationId: input.sprintId } : null);
      }
    }),
  );

  await invalidateOverview();
  return targets;
}

/** The project an item without one should go to: the first open project of the repository's owner. */
export async function defaultProjectFor(repo: string): Promise<{ id: string; title: string } | null> {
  const [owner, name] = repo.split("/");
  const data = await gql<{
    repository: {
      projectsV2: { nodes: { id: string; title: string; closed: boolean }[] };
      owner: { projectsV2?: { nodes: { id: string; title: string; closed: boolean }[] } };
    } | null;
  }>(
    `query DefaultProject($owner: String!, $name: String!) {
      repository(owner: $owner, name: $name) {
        projectsV2(first: 5, orderBy: { field: UPDATED_AT, direction: DESC }) { nodes { id title closed } }
        owner { ... on Organization { projectsV2(first: 10, orderBy: { field: UPDATED_AT, direction: DESC }) { nodes { id title closed } } } }
      }
    }`,
    { owner, name },
  );
  const candidates = [...(data.repository?.projectsV2.nodes ?? []), ...(data.repository?.owner.projectsV2?.nodes ?? [])];
  const project = candidates.find((p) => !p.closed);
  return project ? { id: project.id, title: project.title } : null;
}

const STATE_QUERY = /* GraphQL */ `
  query ProjectState($id: ID!) {
    node(id: $id) {
      ... on Issue { projectItems(first: 3, includeArchived: false) { nodes { ...State } } }
      ... on PullRequest { projectItems(first: 3, includeArchived: false) { nodes { ...State } } }
    }
  }
  fragment State on ProjectV2Item {
    project { id title closed }
    status: fieldValueByName(name: "Status") { ... on ProjectV2ItemFieldSingleSelectValue { name optionId color } }
    sprint: fieldValueByName(name: "Sprint") { ... on ProjectV2ItemFieldIterationValue { title iterationId } }
  }
`;

export interface ContentProjectState extends ProjectState {
  sprintId: string | null;
}

/** Where an issue or PR currently sits on its first open project board. */
export async function getProjectState(contentId: string): Promise<ContentProjectState | null> {
  const { node } = await gql<{
    node: {
      projectItems?: {
        nodes: {
          project: { id: string; title: string; closed: boolean };
          status: { name?: string; optionId?: string; color?: ProjectColor } | null;
          sprint: { title?: string; iterationId?: string } | null;
        }[];
      };
    } | null;
  }>(STATE_QUERY, { id: contentId });
  const item = node?.projectItems?.nodes.find((n) => !n.project.closed);
  if (!item) return null;
  return {
    projectId: item.project.id,
    projectTitle: item.project.title,
    status: item.status?.optionId
      ? { name: item.status.name!, optionId: item.status.optionId, color: item.status.color ?? "GRAY" }
      : null,
    sprint: item.sprint?.title ?? null,
    sprintId: item.sprint?.iterationId ?? null,
  };
}
