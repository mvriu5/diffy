import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { randomBytes } from "node:crypto";
import { createServer } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const runtime = fileURLToPath(new URL("./target/release/runtime/", import.meta.url));
const socket = createServer().listen(0, "127.0.0.1");
await once(socket, "listening");
const port = socket.address().port;
socket.close();
await once(socket, "close");

const origin = "http://127.0.0.1:" + port;
const key = randomBytes(32).toString("hex");
const server = spawn(runtime + (process.platform === "win32" ? "node.exe" : "node"), ["start.cjs"], {
  cwd: runtime,
  env: { ...process.env, PORT: String(port), GITBOARD_WINDOW_KEY: key, GITBOARD_WINDOW_TOKEN: "test" },
  stdio: ["pipe", "ignore", "inherit"],
});
const exited = once(server, "exit");
const request = (path, headers) => fetch(origin + path, { redirect: "manual", headers, signal: AbortSignal.timeout(10000) });
try {
  for (let i = 0; i < 100; i++) {
    if (server.exitCode !== null) throw new Error("Runtime exited before startup");
    if (await request("/github").catch(() => null)) break;
    await sleep(100);
  }
  assert.equal((await request("/github")).status, 403);
  assert.equal((await request("/api/github/live")).status, 403);
  assert.equal((await request("/github", { cookie: "dashboard-session=legacy" })).status, 403);
  assert.equal((await request("/actions", { cookie: "gitboard-window=invalid" })).status, 403);
  assert.equal((await request("/auth/desktop", { "x-gitboard-window": "invalid" })).status, 404);
  const response = await request("/auth/desktop", { "x-gitboard-window": key });
  assert.equal(response.status, 303);
  assert.equal(response.headers.get("location"), origin + "/github");
  const cookie = response.headers.get("set-cookie");
  assert.match(cookie, /HttpOnly/i);
  const headers = { cookie: cookie.split(";")[0] };
  for (const path of ["/login", "/auth/login", "/auth/callback", "/auth/logout"]) {
    assert.equal((await request(path, headers)).status, 404, path);
  }
  assert.equal((await request("/github", { ...headers, origin: "https://example.org" })).status, 403);
  assert.equal((await request("/", headers)).status, 307);
  console.log("Desktop window authentication passed");
} finally {
  server.stdin.end();
  const timeout = setTimeout(() => server.kill(), 5000);
  const [code] = await exited;
  clearTimeout(timeout);
  assert.equal(code, 0);
}
