import { NextResponse, type NextRequest } from "next/server";
import { localTokenMode } from "@/lib/auth/config";
import { desktopAccess, desktopCookie } from "@/lib/auth/desktop";
import {
  accessTokenValid,
  cookieOptions,
  decodeSession,
  encodeSession,
  needsRefresh,
  refreshSession,
  SESSION_COOKIE,
  sessionMaxAge,
} from "@/lib/auth/session";

/** Reachable without signing in. */
const PUBLIC = [/^\/login(\/|$)/, /^\/auth\//];

/**
 * Sign-in gate in front of every page, API route and server action, and the place where
 * expiring GitHub tokens are renewed. Each GitHub call checks the session again
 * (lib/auth/context.ts), so a path missed here still gets no data.
 */
export async function proxy(request: NextRequest) {
  const { pathname, search } = request.nextUrl;
  if (process.env.GITBOARD_WINDOW_KEY) {
    const origin = process.env.APP_URL;
    const from = request.headers.get("origin");
    if (origin && request.headers.get("host") === new URL(origin).host &&
        (!from || from === origin) &&
        (pathname === "/auth/desktop" || desktopAccess(request.cookies.get(desktopCookie)?.value))) {
      return NextResponse.next();
    }
    return new NextResponse(null, { status: 403 });
  }
  if (PUBLIC.some((p) => p.test(pathname)) || localTokenMode()) return NextResponse.next();

  const deny = () => {
    if (pathname.startsWith("/api/") || request.method !== "GET") {
      return NextResponse.json({ error: "Nicht angemeldet." }, { status: 401 });
    }
    const login = new URL("/login", request.url);
    if (pathname !== "/") login.searchParams.set("next", `${pathname}${search}`);
    const response = NextResponse.redirect(login);
    if (request.cookies.has(SESSION_COOKIE)) response.cookies.set(SESSION_COOKIE, "", cookieOptions(0));
    return response;
  };

  let session = decodeSession(request.cookies.get(SESSION_COOKIE)?.value);
  if (!session) return deny();

  let renewed: string | null = null;
  if (needsRefresh(session)) {
    try {
      session = await refreshSession(session);
      renewed = encodeSession(session);
    } catch (error) {
      console.error("[auth] token refresh failed:", error instanceof Error ? error.message : error);
    }
  }
  if (!accessTokenValid(session)) return deny();

  if (!renewed) return NextResponse.next();
  // The page rendering this request already sees the new token; the browser stores it.
  request.cookies.set(SESSION_COOKIE, renewed);
  const response = NextResponse.next({ request: { headers: request.headers } });
  response.cookies.set(SESSION_COOKIE, renewed, cookieOptions(sessionMaxAge(session)));
  return response;
}

export const config = {
  matcher: ["/((?!_next/static|_next/image|favicon\\.ico|.*\\.(?:png|jpg|jpeg|svg|ico|webp|woff2?)$).*)"],
};
