import { NotSignedInError } from "./auth/context";
import { github } from "./native";

export class RestError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

export interface RestResult<T> {
  data: T;
  /** Seconds GitHub asks clients to wait between polls (events API), if given. */
  pollInterval: number | null;
}

/** GET with ETag caching; uses the REST ("core") rate limit, separate from GraphQL. */
export async function restGet<T>(path: string): Promise<RestResult<T>> {
  const res = await github(path);
  const pollHeader = Number(res.headers.get("x-poll-interval"));
  const pollInterval = Number.isFinite(pollHeader) && pollHeader > 0 ? pollHeader : null;

  // Token revoked or expired: the user has to sign in again.
  if (res.status === 401) throw new NotSignedInError();
  if (!res.ok) throw new RestError(res.status, await errorText(res));

  const data = (await res.json()) as T;
  return { data, pollInterval };
}

/** POST/PATCH/DELETE with a JSON body. */
export async function restSend<T>(method: "POST" | "PATCH" | "PUT" | "DELETE", path: string, body: unknown): Promise<T> {
  const res = await github(path, method, body);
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
