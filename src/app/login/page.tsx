import type { Metadata } from "next";
import { Suspense } from "react";
import { buttonClass } from "@/components/ui";
import styles from "./login.module.css";

export const metadata: Metadata = { title: "Anmelden · Dashboard" };

const ERRORS: Record<string, string> = {
  config: "Die Anmeldung ist auf dem Server noch nicht eingerichtet (GITHUB_CLIENT_ID, GITHUB_CLIENT_SECRET, SESSION_SECRET).",
  denied: "Die Anmeldung wurde auf GitHub abgebrochen.",
  state: "Die Anmeldung ist abgelaufen oder ungültig. Bitte erneut versuchen.",
  exchange: "GitHub hat die Anmeldung nicht bestätigt. Bitte erneut versuchen.",
  forbidden: "Dieser GitHub-Account ist für dieses Dashboard nicht freigeschaltet.",
};

/** What a failed code exchange means and what to check (codes from GitHub or our own). */
const DETAILS: Record<string, string> = {
  incorrect_client_credentials:
    "GitHub kennt diese Kombination aus Client ID und Client Secret nicht. Prüfe GITHUB_CLIENT_SECRET (neu erzeugt? ohne Leerzeichen oder Anführungszeichen?) und starte den Server neu.",
  redirect_uri_mismatch:
    "Die Callback-URL passt nicht. In der OAuth App muss genau https://<deine-domain>/auth/callback eingetragen sein; hinter einem Proxy APP_URL setzen.",
  bad_verification_code:
    "Der Code von GitHub war abgelaufen oder schon benutzt (z. B. Seite neu geladen). Bitte einfach erneut anmelden.",
  unverified_user_email: "Bestätige zuerst die E-Mail-Adresse deines GitHub-Accounts.",
  http_404: "GitHub kennt diese Client ID nicht. Prüfe GITHUB_CLIENT_ID (Wert aus der OAuth App, nicht der Variablenname) und starte den Server neu.",
  network: "Der Server erreicht github.com nicht. Prüfe ausgehende Verbindungen, DNS und Proxy des Hosts.",
  no_token: "GitHub hat keinen Token geschickt.",
};

/** Full-screen sign-in, above the app header. */
export default function LoginPage({ searchParams }: PageProps<"/login">) {
  return (
    <div className={styles.screen}>
      <div className={styles.card}>
        <GitHubMark />
        <h1 className={styles.title}>Dashboard</h1>
        <p className={styles.text}>Deine Issues, Pull Requests und Pipelines auf einen Blick. Melde dich mit GitHub an.</p>
        <Suspense fallback={<LoginButton next={null} />}>
          <LoginForm searchParams={searchParams} />
        </Suspense>
        <p className={styles.note}>
          Das Dashboard liest und ändert Daten nur mit deinen GitHub-Rechten. Dein Token liegt verschlüsselt in einem
          Cookie und wird beim Abmelden bei GitHub widerrufen.
        </p>
      </div>
    </div>
  );
}

async function LoginForm({ searchParams }: { searchParams: PageProps<"/login">["searchParams"] }) {
  const params = await searchParams;
  const one = (v: string | string[] | undefined) => (Array.isArray(v) ? v[0] : v) ?? null;
  const error = one(params.error);
  const detail = one(params.detail);
  const safeDetail = detail && /^[a-z0-9_]{1,60}$/.test(detail) ? detail : null;
  return (
    <>
      {error && (
        <p className={styles.error}>
          {ERRORS[error] ?? "Anmeldung fehlgeschlagen."}
          {safeDetail && (
            <>
              <br />
              <span className={styles.detail}>
                {DETAILS[safeDetail] ?? "Antwort von GitHub:"} <code>{safeDetail}</code>
              </span>
            </>
          )}
        </p>
      )}
      {one(params.signedOut) && !error && <p className={styles.info}>Du bist abgemeldet.</p>}
      <LoginButton next={one(params.next)} />
    </>
  );
}

function LoginButton({ next }: { next: string | null }) {
  const href = next ? `/auth/login?next=${encodeURIComponent(next)}` : "/auth/login";
  return (
    <a href={href} className={`${buttonClass({ variant: "primary", size: "md" })} ${styles.button}`}>
      <GitHubMark small />
      Mit GitHub anmelden
    </a>
  );
}

function GitHubMark({ small }: { small?: boolean }) {
  const size = small ? 16 : 36;
  return (
    <svg viewBox="0 0 16 16" width={size} height={size} fill="currentColor" aria-hidden className={small ? undefined : styles.mark}>
      <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z" />
    </svg>
  );
}
