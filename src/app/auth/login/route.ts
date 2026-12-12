import { createHash, randomBytes } from "node:crypto";
import { NextResponse } from "next/server";
import { appOrigin, authConfig, oauthConfigured, safeReturnPath } from "@/lib/auth/config";
import { seal } from "@/lib/auth/seal";
import { cookieOptions, OAUTH_COOKIE, OAUTH_PURPOSE } from "@/lib/auth/session";

/** Starts the GitHub sign-in: state against CSRF, PKCE against intercepted codes. */
export async function GET(request: Request) {
  const origin = appOrigin(request);
  if (!oauthConfigured()) {
    return NextResponse.redirect(`${origin}/login?error=config`);
  }
  const state = randomBytes(24).toString("base64url");
  const verifier = randomBytes(48).toString("base64url");
  const challenge = createHash("sha256").update(verifier).digest("base64url");
  const next = safeReturnPath(new URL(request.url).searchParams.get("next"));

  const url = new URL(`${authConfig.webUrl}/login/oauth/authorize`);
  url.searchParams.set("client_id", authConfig.clientId);
  url.searchParams.set("redirect_uri", `${origin}/auth/callback`);
  url.searchParams.set("scope", authConfig.scopes);
  url.searchParams.set("state", state);
  url.searchParams.set("code_challenge", challenge);
  url.searchParams.set("code_challenge_method", "S256");
  url.searchParams.set("allow_signup", "false");

  const response = NextResponse.redirect(url);
  response.cookies.set(OAUTH_COOKIE, seal({ state, verifier, next, at: Date.now() }, OAUTH_PURPOSE), cookieOptions(600));
  response.headers.set("Cache-Control", "no-store");
  return response;
}
