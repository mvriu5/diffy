import "server-only";
import { gql, invalidateOverview, rememberCreated } from "./github";

export type CloseReason = "COMPLETED" | "NOT_PLANNED";
export type ClosableKind = "issue" | "pr";

/** Closes an issue (as done or not planned) or a pull request (without merging). */
export async function closeItem(id: string, kind: ClosableKind, reason: CloseReason = "COMPLETED"): Promise<void> {
  if (kind === "issue") {
    await gql(
      `mutation ($id: ID!, $reason: IssueClosedStateReason!) {
        closeIssue(input: { issueId: $id, stateReason: $reason }) { clientMutationId }
      }`,
      { id, reason },
    );
  } else {
    await gql(
      `mutation ($id: ID!) {
        closePullRequest(input: { pullRequestId: $id }) { clientMutationId }
      }`,
      { id },
    );
  }
  await invalidateOverview();
}

/** Opens a closed issue or pull request again (undo of a close). */
export async function reopenItem(id: string, kind: ClosableKind): Promise<void> {
  await gql(
    kind === "issue"
      ? `mutation ($id: ID!) { reopenIssue(input: { issueId: $id }) { clientMutationId } }`
      : `mutation ($id: ID!) { reopenPullRequest(input: { pullRequestId: $id }) { clientMutationId } }`,
    { id },
  );
  // Listed again right away, before the search index catches up.
  await rememberCreated(id);
  await invalidateOverview();
}
