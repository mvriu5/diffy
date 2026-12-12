import "server-only";
import { gql, invalidateOverview } from "./github";

/** Code review on a PR: inline threads, replies, and submitting a review. */

export type DiffSide = "LEFT" | "RIGHT";
export type ReviewEvent = "COMMENT" | "APPROVE" | "REQUEST_CHANGES";

export interface ThreadComment {
  id: string;
  author: string;
  avatarUrl: string | null;
  createdAt: string;
  url: string;
  body: string;
  bodyHtml: string;
}

export interface ReviewThread {
  id: string;
  path: string;
  /** Line in the current diff; null once the code changed under the thread (outdated). */
  line: number | null;
  originalLine: number | null;
  side: DiffSide;
  isResolved: boolean;
  isOutdated: boolean;
  canReply: boolean;
  canResolve: boolean;
  comments: ThreadComment[];
}

export interface ReviewData {
  threads: ReviewThread[];
  /** GitHub does not let authors approve or request changes on their own PR. */
  isAuthor: boolean;
  /** Pending review of the viewer started on GitHub; it blocks submitting a new one here. */
  hasPendingReview: boolean;
}

export interface DraftComment {
  path: string;
  /** Last line of the comment; with startLine a range on the same side. */
  line: number;
  startLine?: number | null;
  side: DiffSide;
  body: string;
}

const COMMENT_FIELDS = `id author { login avatarUrl(size: 32) } createdAt url body bodyHTML`;

const THREADS_QUERY = `
query ($id: ID!) {
  viewer { login }
  node(id: $id) {
    ... on PullRequest {
      author { login }
      reviews(states: PENDING, first: 5) { nodes { author { login } } }
      reviewThreads(first: 100) {
        nodes {
          id path line originalLine diffSide isResolved isOutdated viewerCanReply viewerCanResolve viewerCanUnresolve
          comments(first: 50) { nodes { ${COMMENT_FIELDS} } }
        }
      }
    }
  }
}`;

interface RawComment {
  id: string;
  author: { login: string; avatarUrl: string } | null;
  createdAt: string;
  url: string;
  body: string;
  bodyHTML: string;
}

interface RawThread {
  id: string;
  path: string;
  line: number | null;
  originalLine: number | null;
  diffSide: DiffSide;
  isResolved: boolean;
  isOutdated: boolean;
  viewerCanReply: boolean;
  viewerCanResolve: boolean;
  viewerCanUnresolve: boolean;
  comments: { nodes: RawComment[] };
}

function toComment(c: RawComment): ThreadComment {
  return {
    id: c.id,
    author: c.author?.login ?? "ghost",
    avatarUrl: c.author?.avatarUrl ?? null,
    createdAt: c.createdAt,
    url: c.url,
    body: c.body,
    bodyHtml: c.bodyHTML,
  };
}

export async function getReviewData(prId: string): Promise<ReviewData> {
  const data = await gql<{
    viewer: { login: string };
    node: {
      author: { login: string } | null;
      reviews: { nodes: { author: { login: string } | null }[] };
      reviewThreads: { nodes: RawThread[] };
    } | null;
  }>(THREADS_QUERY, { id: prId });
  if (!data.node) throw new Error("Pull Request nicht gefunden.");
  const login = data.viewer.login;
  return {
    isAuthor: data.node.author?.login === login,
    hasPendingReview: data.node.reviews.nodes.some((r) => r.author?.login === login),
    threads: data.node.reviewThreads.nodes.map((t) => ({
      id: t.id,
      path: t.path,
      line: t.line,
      originalLine: t.originalLine,
      side: t.diffSide,
      isResolved: t.isResolved,
      isOutdated: t.isOutdated,
      canReply: t.viewerCanReply,
      canResolve: t.isResolved ? t.viewerCanUnresolve : t.viewerCanResolve,
      comments: t.comments.nodes.map(toComment),
    })),
  };
}

export async function submitReview(input: {
  prId: string;
  event: ReviewEvent;
  body: string;
  comments: DraftComment[];
}): Promise<{ url: string }> {
  const data = await gql<{ addPullRequestReview: { pullRequestReview: { url: string } } }>(
    `mutation ($input: AddPullRequestReviewInput!) {
      addPullRequestReview(input: $input) { pullRequestReview { url } }
    }`,
    {
      input: {
        pullRequestId: input.prId,
        event: input.event,
        body: input.body || null,
        threads: input.comments.map((c) => ({
          path: c.path,
          line: c.line,
          side: c.side,
          body: c.body,
          ...(c.startLine ? { startLine: c.startLine, startSide: c.side } : {}),
        })),
      },
    },
  );
  // Review decision and change requests show in the list.
  await invalidateOverview();
  return { url: data.addPullRequestReview.pullRequestReview.url };
}

export async function replyToThread(threadId: string, body: string): Promise<ThreadComment> {
  const data = await gql<{ addPullRequestReviewThreadReply: { comment: RawComment } }>(
    `mutation ($id: ID!, $body: String!) {
      addPullRequestReviewThreadReply(input: { pullRequestReviewThreadId: $id, body: $body }) {
        comment { ${COMMENT_FIELDS} }
      }
    }`,
    { id: threadId, body },
  );
  return toComment(data.addPullRequestReviewThreadReply.comment);
}

export async function setThreadResolved(threadId: string, resolved: boolean): Promise<void> {
  const mutation = resolved ? "resolveReviewThread" : "unresolveReviewThread";
  await gql(`mutation ($id: ID!) { ${mutation}(input: { threadId: $id }) { thread { id } } }`, { id: threadId });
}
