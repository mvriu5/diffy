// A WebView is tied to one CLI account for its entire lifetime.
export const account = { userId: "desktop" } as const;
export type Auth = typeof account;

export class NotSignedInError extends Error {
  constructor() {
    super("GitHub-Anmeldung ungültig. Bitte GitHub CLI prüfen und Gitboard neu starten.");
  }
}

export async function getAuth() {
  return account;
}

export function runAs<T>(_auth: Auth, fn: () => T): T {
  return fn();
}
