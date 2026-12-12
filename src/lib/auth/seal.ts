import { createCipheriv, createDecipheriv, hkdfSync, randomBytes } from "node:crypto";
import { authConfig } from "./config";

/** AES-256-GCM with a key derived from SESSION_SECRET: the browser holds ciphertext only. */
function key(purpose: string) {
  if (authConfig.sessionSecret.length < 32) throw new Error("SESSION_SECRET fehlt oder ist kürzer als 32 Zeichen.");
  return Buffer.from(hkdfSync("sha256", authConfig.sessionSecret, "dashboard", purpose, 32));
}

export function seal(value: unknown, purpose: string): string {
  const iv = randomBytes(12);
  const cipher = createCipheriv("aes-256-gcm", key(purpose), iv);
  const data = Buffer.concat([cipher.update(JSON.stringify(value), "utf8"), cipher.final()]);
  return Buffer.concat([iv, cipher.getAuthTag(), data]).toString("base64url");
}

/** null when tampered with, sealed with another secret or for another purpose. */
export function unseal<T>(sealed: string | undefined, purpose: string): T | null {
  if (!sealed) return null;
  try {
    const raw = Buffer.from(sealed, "base64url");
    if (raw.length < 29) return null;
    const decipher = createDecipheriv("aes-256-gcm", key(purpose), raw.subarray(0, 12));
    decipher.setAuthTag(raw.subarray(12, 28));
    const text = Buffer.concat([decipher.update(raw.subarray(28)), decipher.final()]).toString("utf8");
    return JSON.parse(text) as T;
  } catch {
    return null;
  }
}
