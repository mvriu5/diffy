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
assert.ok(files.includes("gitboard.png"));
console.log("Verified local Vite assets");
