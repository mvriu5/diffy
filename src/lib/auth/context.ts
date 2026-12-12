import "server-only";
import { AsyncLocalStorage } from "node:async_hooks";
import { cookies } from "next/headers";
import { localTokenMode } from "./config";
import { desktopAccess, desktopCookie } from "./desktop";
import { accessTokenValid, decodeSession, SESSION_COOKIE } from "./session";
import { touchUser } from "./user-state";

/** Who a GitHub call is made for. */
export interface Auth {
  /** GitHub user id ("local" with the development token). */
  userId: string;
  login: string | null;
  token: string;
}

export class NotSignedInError extends Error {
  constructor() {
    super("Nicht angemeldet.");
  }
}

// Background work (live polling) runs outside a request: it carries its user here.
const background = new AsyncLocalStorage<Auth>();

/** Runs `fn` (and everything it starts) as the given user. */
export function runAs<T>(auth: Auth, fn: () => T): T {
  return background.run(auth, fn);
}

/**
 * The current user's GitHub token: from the background context if set, else from the
 * request's session cookie (renewed by the proxy before it expires). Every GitHub call
 * goes through here, so nothing reaches GitHub without a signed-in user.
 */
export async function getAuth(): Promise<Auth> {
  const bound = background.getStore();
  if (bound) return bound;

  if (localTokenMode()) {
    return { userId: "local", login: null, token: process.env.GITHUB_TOKEN! };
  }
  let cookie: string | undefined;
  try {
    const jar = await cookies();
    if (desktopAccess(jar.get(desktopCookie)?.value)) {
      return { userId: "desktop", login: null, token: process.env.GITBOARD_WINDOW_TOKEN! };
    }
    cookie = jar.get(SESSION_COOKIE)?.value;
  } catch {
    // Outside a request (and outside runAs): nobody to act for.
    throw new NotSignedInError();
  }
  const session = decodeSession(cookie);
  if (!session || !accessTokenValid(session)) throw new NotSignedInError();
  const auth = { userId: session.uid, login: session.login, token: session.at };
  touchUser(auth);
  return auth;
}

/** Like getAuth, but null instead of an error. */
export async function getAuthOrNull(): Promise<Auth | null> {
  try {
    return await getAuth();
  } catch (error) {
    if (error instanceof NotSignedInError) return null;
    throw error;
  }
}
