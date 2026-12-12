import "server-only";
import { timingSafeEqual } from "node:crypto";

// Each desktop window owns a separate loopback server and a private WebView.
// The GitHub token stays in the server process. Only the random window key
// crosses the loopback connection.
export const desktopCookie = "gitboard-window";

export function desktopAccess(key: string | undefined) {
  const expected = process.env.GITBOARD_WINDOW_KEY;
  if (!expected || expected.length !== 64 || !key || !process.env.GITBOARD_WINDOW_TOKEN) return false;
  const provided = Buffer.from(key);
  const secret = Buffer.from(expected);
  return provided.length === secret.length && timingSafeEqual(provided, secret);
}
