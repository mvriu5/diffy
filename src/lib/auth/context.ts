import "server-only";
import { AsyncLocalStorage } from "node:async_hooks";
import { cookies } from "next/headers";
import { desktopAccess, desktopCookie } from "./desktop";

/** Who a GitHub call is made for. */
export interface Auth {
  /** One account per desktop runtime. */
  userId: "desktop";
  token: string;
}

export class NotSignedInError extends Error {
  constructor() {
    super("GitHub-Anmeldung ungültig. Bitte GitHub CLI prüfen und Gitboard neu starten.");
  }
}

// Background work (live polling) runs outside a request: it carries its user here.
const background = new AsyncLocalStorage<Auth>();

/** Runs `fn` (and everything it starts) as the given user. */
export function runAs<T>(auth: Auth, fn: () => T): T {
  return background.run(auth, fn);
}

/** Only this window and its background tasks can use the native client's token. */
export async function getAuth(): Promise<Auth> {
  const bound = background.getStore();
  if (bound) return bound;

  let key: string | undefined;
  try {
    key = (await cookies()).get(desktopCookie)?.value;
  } catch {
    // Outside a request (and outside runAs): nobody to act for.
    throw new NotSignedInError();
  }
  const token = process.env.GITBOARD_WINDOW_TOKEN;
  if (!token || !desktopAccess(key)) throw new NotSignedInError();
  return { userId: "desktop", token };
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
