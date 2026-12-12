import "server-only";
import { getAuth, NotSignedInError } from "./auth/context";
import { stateFor } from "./auth/user-state";

/** Override for GitHub Enterprise, e.g. https://github.example.com/api/v3 */
const REST_ENDPOINT = process.env.GITHUB_REST_URL ?? "https://api.github.com";

export class RestError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

// ETag cache, per user (a 304 must never hand out another user's data); a conditional
// request answered with 304 does not count against the rate limit.
type EtagCache = Map<string, { etag: string; data: unknown; pollInterval: number | null }>;
const MAX_ETAGS = 300;

export interface RestResult<T> {
  data: T;
  /** Seconds GitHub asks clients to wait between polls (events API), if given. */
  pollInterval: number | null;
}

/** GET with ETag caching; uses the REST ("core") rate limit, separate from GraphQL. */
export async function restGet<T>(path: string): Promise<RestResult<T>> {
  const auth = await getAuth();
  const etags = stateFor<EtagCache>(auth, "etags", () => new Map());
  const cached = etags.get(path);
  const res = await fetch(`${REST_ENDPOINT}${path}`, {
    headers: {
      Authorization: `Bearer ${auth.token}`,
      Accept: "application/vnd.github+json",
      ...(cached ? { "If-None-Match": cached.etag } : {}),
    },
    cache: "no-store",
  });
  const pollHeader = Number(res.headers.get("x-poll-interval"));
  const pollInterval = Number.isFinite(pollHeader) && pollHeader > 0 ? pollHeader : null;

  if (res.status === 304 && cached) return { data: cached.data as T, pollInterval: pollInterval ?? cached.pollInterval };
  // Token revoked or expired: the user has to sign in again.
  if (res.status === 401) throw new NotSignedInError();
  if (!res.ok) throw new RestError(res.status, await errorText(res));

  const data = (await res.json()) as T;
  const etag = res.headers.get("etag");
  if (etag) {
    etags.delete(path);
    etags.set(path, { etag, data, pollInterval });
    if (etags.size > MAX_ETAGS) etags.delete(etags.keys().next().value!);
  }
  return { data, pollInterval };
}

/** POST/PATCH/DELETE with a JSON body. */
export async function restSend<T>(method: "POST" | "PATCH" | "PUT" | "DELETE", path: string, body: unknown): Promise<T> {
  const { token } = await getAuth();
  const res = await fetch(`${REST_ENDPOINT}${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${token}`,
      Accept: "application/vnd.github+json",
      "Content-Type": "application/json",
    },
    body: body === undefined ? undefined : JSON.stringify(body),
    cache: "no-store",
  });
  if (res.status === 401) throw new NotSignedInError();
  if (!res.ok) throw new RestError(res.status, await errorText(res));
  // 202/204/205 and others may come without a body.
  const text = await res.text();
  return (text ? JSON.parse(text) : null) as T;
}

async function errorText(res: Response) {
  try {
    const json = (await res.json()) as { message?: string; errors?: { message?: string; code?: string }[] };
    const details = json.errors?.map((e) => e.message ?? e.code).filter(Boolean).join("; ");
    return `GitHub: ${json.message ?? res.statusText}${details ? ` (${details})` : ""}`;
  } catch {
    return `GitHub API antwortete mit ${res.status} ${res.statusText}`;
  }
}
