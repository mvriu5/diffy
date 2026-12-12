import { authConfig } from "./config";
import { seal, unseal } from "./seal";

/** What the session cookie carries, encrypted. */
export interface Session {
  v: 1;
  /** GitHub's numeric user id: stable, unlike the login. */
  uid: string;
  login: string;
  /** Access token. */
  at: string;
  /** Access token expiry (ms since epoch), null for tokens that do not expire (OAuth App). */
  atExp: number | null;
  /** Refresh token and its expiry, only for expiring tokens (GitHub App). */
  rt: string | null;
  rtExp: number | null;
  /** When the user signed in; sessions end after MAX_SESSION_MS regardless. */
  since: number;
}

export const SESSION_COOKIE = authConfig.production ? "__Host-dashboard-session" : "dashboard-session";
export const OAUTH_COOKIE = authConfig.production ? "__Host-dashboard-oauth" : "dashboard-oauth";
const SESSION_PURPOSE = "session";
export const OAUTH_PURPOSE = "oauth-state";

/** Sign in again after 30 days at the latest. */
export const MAX_SESSION_MS = 30 * 86_400_000;
/** Expiring tokens are renewed this long before they run out. */
const REFRESH_BEFORE_MS = 30 * 60_000;

export const cookieOptions = (maxAgeSeconds: number) => ({
  httpOnly: true,
  secure: authConfig.production,
  sameSite: "lax" as const,
  path: "/",
  maxAge: maxAgeSeconds,
});

export function sessionMaxAge(session: Session) {
  return Math.max(0, Math.floor((session.since + MAX_SESSION_MS - Date.now()) / 1000));
}

export function encodeSession(session: Session) {
  return seal(session, SESSION_PURPOSE);
}

/** The session if the cookie is genuine and still usable, else null. */
export function decodeSession(cookie: string | undefined): Session | null {
  const session = unseal<Session>(cookie, SESSION_PURPOSE);
  if (!session || session.v !== 1 || !session.uid || !session.at) return null;
  if (Date.now() - session.since > MAX_SESSION_MS) return null;
  const now = Date.now();
  const accessValid = session.atExp === null || session.atExp > now;
  const canRefresh = !!session.rt && (session.rtExp === null || session.rtExp > now);
  return accessValid || canRefresh ? session : null;
}

export function needsRefresh(session: Session) {
  return session.atExp !== null && session.atExp - Date.now() < REFRESH_BEFORE_MS && !!session.rt;
}

export function accessTokenValid(session: Session) {
  return session.atExp === null || session.atExp > Date.now() + 10_000;
}

/** Why a sign-in failed, as a short code that is safe to show (never contains secrets). */
export class SignInError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

interface TokenResponse {
  access_token?: string;
  expires_in?: number;
  refresh_token?: string;
  refresh_token_expires_in?: number;
  error?: string;
  error_description?: string;
}

async function tokenRequest(params: Record<string, string>): Promise<TokenResponse> {
  let res: Response;
  try {
    res = await fetch(`${authConfig.webUrl}/login/oauth/access_token`, {
      method: "POST",
      headers: { Accept: "application/json", "Content-Type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ client_id: authConfig.clientId, client_secret: authConfig.clientSecret, ...params }),
      cache: "no-store",
    });
  } catch (error) {
    const cause = (error as { cause?: { code?: string } }).cause?.code;
    throw new SignInError("network", `GitHub nicht erreichbar${cause ? ` (${cause})` : ""}.`);
  }
  if (!res.ok) throw new SignInError(`http_${res.status}`, `GitHub-Anmeldung fehlgeschlagen (${res.status}).`);
  const json = (await res.json()) as TokenResponse;
  if (json.error || !json.access_token) {
    const code = /^[a-z_]{1,60}$/.test(json.error ?? "") ? json.error! : "no_token";
    throw new SignInError(code, json.error_description ?? json.error ?? "Kein Token erhalten.");
  }
  return json;
}

function tokenFields(json: TokenResponse, now = Date.now()) {
  return {
    at: json.access_token!,
    atExp: json.expires_in ? now + json.expires_in * 1000 : null,
    rt: json.refresh_token ?? null,
    rtExp: json.refresh_token ? (json.refresh_token_expires_in ? now + json.refresh_token_expires_in * 1000 : null) : null,
  };
}

/** Code from the OAuth callback → signed-in session (after checking who it is). */
export async function exchangeCode(code: string, redirectUri: string, verifier: string): Promise<Session> {
  const json = await tokenRequest({ code, redirect_uri: redirectUri, code_verifier: verifier });
  const tokens = tokenFields(json);
  const res = await fetch(`${authConfig.restUrl}/user`, {
    headers: { Authorization: `Bearer ${tokens.at}`, Accept: "application/vnd.github+json" },
    cache: "no-store",
  });
  if (!res.ok) throw new SignInError(`profile_${res.status}`, `GitHub-Profil nicht ladbar (${res.status}).`);
  const user = (await res.json()) as { id: number; login: string };
  return { v: 1, uid: String(user.id), login: user.login, ...tokens, since: Date.now() };
}

// Refresh tokens are single-use: parallel requests share one refresh (same process).
const pending = ((globalThis as { __authRefresh?: Map<string, { at: number; value: Promise<Session> }> }).__authRefresh ??=
  new Map());

/** A session with a renewed access token (GitHub App tokens expire after 8 hours). */
export function refreshSession(session: Session): Promise<Session> {
  const key = session.rt!;
  const hit = pending.get(key);
  if (hit && Date.now() - hit.at < 60_000) return hit.value;
  for (const [k, v] of pending) if (Date.now() - v.at > 60_000) pending.delete(k);
  const value = tokenRequest({ grant_type: "refresh_token", refresh_token: key }).then((json) => ({
    ...session,
    ...tokenFields(json),
  }));
  pending.set(key, { at: Date.now(), value });
  return value;
}

/** Withdraws the token at GitHub on sign-out (best effort). */
export async function revokeToken(token: string) {
  const basic = Buffer.from(`${authConfig.clientId}:${authConfig.clientSecret}`).toString("base64");
  await fetch(`${authConfig.restUrl}/applications/${authConfig.clientId}/token`, {
    method: "DELETE",
    headers: { Authorization: `Basic ${basic}`, Accept: "application/vnd.github+json", "Content-Type": "application/json" },
    body: JSON.stringify({ access_token: token }),
    cache: "no-store",
  }).catch(() => undefined);
}
