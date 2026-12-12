import { execFileSync } from "node:child_process";
import { cpSync, copyFileSync, mkdirSync, rmSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const runtime = join(root, "desktop/target/release/runtime");
execFileSync(process.execPath, ["node_modules/next/dist/bin/next", "build"], {
  cwd: root,
  env: { ...process.env, GITBOARD_BUILD_DESKTOP: "1" },
  stdio: "inherit",
});

rmSync(runtime, { force: true, recursive: true });
mkdirSync(runtime, { recursive: true });
// Standalone output can include the developer's dotenv files.
const options = {
  recursive: true,
  dereference: true,
  filter: (file) => !basename(file).startsWith(".env"),
};
cpSync(join(root, ".next/standalone"), runtime, options);
cpSync(join(root, ".next/static"), join(runtime, ".next/static"), options);
cpSync(join(root, "public"), join(runtime, "public"), options);
copyFileSync(process.execPath, join(runtime, process.platform === "win32" ? "node.exe" : "node"));
copyFileSync(join(root, "desktop/start.cjs"), join(runtime, "start.cjs"));
