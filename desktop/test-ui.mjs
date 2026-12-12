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

assert.ok(files.some(path => /highlight-.*\.js$/.test(path)), "load syntax colors separately");
const { highlightPatch } = await import("../src/lib/highlight.ts");
const patch = "@@ -1 +1 @@\n-const n = 1;\n+const n = 2;";
const tokens = await highlightPatch(patch, "index.ts");
assert.deepEqual(tokens[0], []);
assert.equal(tokens[1].map(t => t[0]).join(""), "const n = 1;");
assert.equal(tokens[2].map(t => t[0]).join(""), "const n = 2;");
assert.ok(tokens[2].some(t => t.length === 3));
assert.equal(await highlightPatch(patch, "unknown.xyz123"), null);
console.log("Verified lazy syntax highlighting");
