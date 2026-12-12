import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const root = new URL("./target/release/ui/", import.meta.url);
const html = readFileSync(new URL("index.html", root), "utf8");
assert.match(html, /type="module"/);
for (const [, path] of html.matchAll(/(?:src|href)="([^"]+)"/g)) {
  assert.ok(path.startsWith("./"));
  assert.ok(readFileSync(new URL(path, root)).length);
}
const files = readdirSync(root, { recursive: true });
assert.ok(files.every((path) => !/(^|[\\/])(?:\.env|node_modules|node\.exe|server\.js)/.test(path)));
assert.ok(!files.includes("gitboard.png"), "keep the window icon out of the webview");
console.log("Verified local Vite assets");

const worker = files.find(path => /highlight\.worker-.*\.js$/.test(path));
assert.ok(worker, "load syntax colors separately");
// Run the emitted worker entry and its dynamically imported grammars.
let reply;
globalThis.self = { postMessage: (data) => { reply = data; } };
await import(new URL(worker, root).href);
const patch = "@@ -1 +1 @@\n-const n = 1;\n+const n = 2;";
await self.onmessage({ data: { id: 1, source: patch, path: "index.ts" } });
assert.equal(reply.id, 1);
const { tokens } = reply;
assert.deepEqual(tokens[0], []);
assert.equal(tokens[1].map(t => t[0]).join(""), "const n = 1;");
assert.equal(tokens[2].map(t => t[0]).join(""), "const n = 2;");
assert.ok(tokens[2].some(t => t.length === 3));
await self.onmessage({ data: { id: 2, source: patch, path: "unknown.xyz123" } });
assert.deepEqual(reply, { id: 2, tokens: null });
delete globalThis.self;
console.log("Verified lazy syntax highlighting");

globalThis.window = new EventTarget();
const { isScrolling, waitForScrollEnd } = await import("../src/lib/scroll-idle.ts");
assert.equal(isScrolling(), false);
window.dispatchEvent(new Event("scroll"));
const pending = waitForScrollEnd();
assert.ok(pending instanceof Promise);
window.dispatchEvent(new Event("scroll"));
assert.equal(waitForScrollEnd(), pending);
assert.equal(isScrolling(), true);
await pending;
assert.equal(isScrolling(), false);
delete globalThis.window;
console.log("Verified background work resumes after scrolling");
