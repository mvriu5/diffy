/**
 * Sign-in configuration from the environment. Works with a GitHub OAuth App (recommended:
 * notifications work and no installation per organization is needed) or a GitHub App
 * (expiring tokens, refreshed automatically; GitHub gives its tokens no notification access).
 */
/** Env value without surrounding spaces or quotes (a common copy-paste slip in hosting panels). */
function env(name: string) {
  return (process.env[name] ?? "").trim().replace(/^(["'])(.*)\1$/, "$2");
}

export const authConfig = {
  clientId: env("GITHUB_CLIENT_ID"),
  clientSecret: env("GITHUB_CLIENT_SECRET"),
  /** OAuth App scopes; a GitHub App ignores them and uses its configured permissions. */
  scopes: process.env.GITHUB_OAUTH_SCOPES ?? "repo read:org project notifications",
  /** Web host for the sign-in pages, e.g. https://github.example.com for GitHub Enterprise. */
  webUrl: (process.env.GITHUB_WEB_URL ?? "https://github.com").replace(/\/$/, ""),
  restUrl: process.env.GITHUB_REST_URL ?? "https://api.github.com",
  /** Optional: only these GitHub logins may sign in (comma separated, case-insensitive). */
  allowedLogins: (process.env.ALLOWED_LOGINS ?? "")
    .split(",")
    .map((l) => l.trim().toLowerCase())
    .filter(Boolean),
  sessionSecret: env("SESSION_SECRET"),
  production: process.env.NODE_ENV === "production",
};

/** Sign-in is set up: client id, secret and a long enough session secret. */
export function oauthConfigured() {
  return !!authConfig.clientId && !!authConfig.clientSecret && authConfig.sessionSecret.length >= 32;
}

/**
 * Local development without an OAuth app: the personal token from .env stands in for a
 * signed-in user. Never in production, where every visitor would act as that token.
 */
export function localTokenMode() {
  return !authConfig.production && !oauthConfigured() && !!process.env.GITHUB_TOKEN;
}

export function loginAllowed(login: string) {
  return authConfig.allowedLogins.length === 0 || authConfig.allowedLogins.includes(login.toLowerCase());
}

/** Public address of the dashboard (set APP_URL behind a reverse proxy). */
export function appOrigin(request: Request) {
  return (process.env.APP_URL ?? new URL(request.url).origin).replace(/\/$/, "");
}

/** Only same-site paths after sign-in (no "//evil.com" or absolute URLs). */
export function safeReturnPath(value: string | null | undefined) {
  if (!value || !value.startsWith("/") || value.startsWith("//") || value.startsWith("/\\")) return "/github";
  if (value.startsWith("/auth/") || value.startsWith("/login")) return "/github";
  return value;
}
