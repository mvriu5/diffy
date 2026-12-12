import { timingSafeEqual } from "node:crypto";
import { NextResponse, type NextRequest } from "next/server";
import { appOrigin, loginAllowed, safeReturnPath } from "@/lib/auth/config";
import { unseal } from "@/lib/auth/seal";
import {
  cookieOptions,
  encodeSession,
  exchangeCode,
  OAUTH_COOKIE,
  OAUTH_PURPOSE,
  revokeToken,
  SESSION_COOKIE,
  SignInError,
  sessionMaxAge,
} from "@/lib/auth/session";

interface OAuthState {
  state: string;
  verifier: string;
  next: string;
  at: number;
}

function sameState(a: string, b: string) {
  const x = Buffer.from(a);
  const y = Buffer.from(b);
  return x.length === y.length && timingSafeEqual(x, y);
}

/** GitHub sends the user back here with a code; it becomes the session cookie. */
export async function GET(request: NextRequest) {
  const origin = appOrigin(request);
  const fail = (reason: string, detail?: string) => {
    const query = detail ? `error=${reason}&detail=${encodeURIComponent(detail)}` : `error=${reason}`;
    const response = NextResponse.redirect(`${origin}/login?${query}`);
    response.cookies.set(OAUTH_COOKIE, "", cookieOptions(0));
    return response;
  };

  const params = request.nextUrl.searchParams;
  if (params.get("error")) return fail("denied");
  const code = params.get("code");
  const state = params.get("state");
  const saved = unseal<OAuthState>(request.cookies.get(OAUTH_COOKIE)?.value, OAUTH_PURPOSE);
  if (!code || !state || !saved || Date.now() - saved.at > 10 * 60_000 || !sameState(state, saved.state)) {
    return fail("state");
  }

  let session;
  try {
    session = await exchangeCode(code, `${origin}/auth/callback`, saved.verifier);
  } catch (error) {
    console.error("[auth] sign-in failed:", error instanceof Error ? error.message : error);
    return fail("exchange", error instanceof SignInError ? error.code : "unknown");
  }
  if (!loginAllowed(session.login)) {
    await revokeToken(session.at);
    return fail("forbidden");
  }

  const response = NextResponse.redirect(`${origin}${safeReturnPath(saved.next)}`);
  response.cookies.set(OAUTH_COOKIE, "", cookieOptions(0));
  response.cookies.set(SESSION_COOKIE, encodeSession(session), cookieOptions(sessionMaxAge(session)));
  response.headers.set("Cache-Control", "no-store");
  return response;
}
