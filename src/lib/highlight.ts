import "server-only";
// Shiki is imported lazily: as an async (top-level-await) module it would otherwise make
// every importer async, which breaks server-action exports in the Turbopack dev server.
import type { BundledLanguage, HighlighterGeneric } from "shiki";

/**
 * A highlighted run of text: [text] in the default color, or [text, lightColor, darkColor]
 * for GitHub's light and dark themes. Compact because whole diffs are sent to the browser.
 */
export type Token = [string] | [string, string, string];

const THEMES = { light: "github-light", dark: "github-dark" } as const;
/** Default text colors of the two themes; runs in these colors are sent without color. */
const DEFAULT_FG = { light: "#24292E", dark: "#E1E4E8" };

const store = globalThis as unknown as {
  __shiki?: Promise<HighlighterGeneric<BundledLanguage, "github-light" | "github-dark">>;
};

function highlighter() {
  // The JavaScript regex engine avoids loading WebAssembly in the server bundle.
  store.__shiki ??= Promise.all([import("shiki"), import("shiki/engine/javascript")]).then(([shiki, engine]) =>
    shiki.createHighlighter({
      themes: [THEMES.light, THEMES.dark],
      langs: [],
      engine: engine.createJavaScriptRegexEngine(),
    }),
  );
  return store.__shiki;
}

const BY_FILENAME: Record<string, BundledLanguage> = {
  dockerfile: "docker",
  makefile: "make",
  "cmakelists.txt": "cmake",
  gemfile: "ruby",
  rakefile: "ruby",
  ".gitignore": "ini",
  ".npmrc": "ini",
  ".env": "dotenv",
  ".env.example": "dotenv",
};

const BY_EXTENSION: Record<string, BundledLanguage> = {
  mjs: "js",
  cjs: "js",
  mts: "ts",
  cts: "ts",
  yml: "yaml",
  lock: "json",
  txt: "txt" as BundledLanguage,
};

/** Shiki language for a path, or null for plain text and unknown types. */
async function languageFor(path: string): Promise<BundledLanguage | null> {
  const { bundledLanguages } = await import("shiki");
  const name = path.split("/").pop()!.toLowerCase();
  if (BY_FILENAME[name]) return BY_FILENAME[name];
  if (name.startsWith("dockerfile")) return "docker";
  const ext = name.includes(".") ? name.split(".").pop()! : "";
  const lang = BY_EXTENSION[ext] ?? ext;
  return lang in bundledLanguages ? (lang as BundledLanguage) : null;
}

async function tokenize(code: string, lang: BundledLanguage): Promise<Token[][]> {
  const shiki = await highlighter();
  if (!shiki.getLoadedLanguages().includes(lang)) await shiki.loadLanguage(lang);
  const lines = shiki.codeToTokensWithThemes(code, { lang, themes: THEMES });
  return lines.map((line) => {
    const runs: Token[] = [];
    for (const token of line) {
      const light = token.variants.light?.color?.toUpperCase() ?? DEFAULT_FG.light;
      const dark = token.variants.dark?.color?.toUpperCase() ?? DEFAULT_FG.dark;
      const plain = light === DEFAULT_FG.light && dark === DEFAULT_FG.dark;
      const last = runs[runs.length - 1];
      // Merge neighbours with the same colors to keep the payload small.
      if (last && (plain ? last.length === 1 : last[1] === light && last[2] === dark)) {
        last[0] += token.content;
      } else {
        runs.push(plain ? [token.content] : [token.content, light, dark]);
      }
    }
    return runs;
  });
}

/**
 * Highlights the code lines of a unified diff patch. Like GitHub, the old side
 * (context + deletions) and new side (context + additions) are each tokenized as one
 * piece so multi-line constructs keep their colors. Returns one entry per patch line;
 * hunk headers and "\ No newline" markers get an empty array.
 */
export async function highlightPatch(patch: string, path: string): Promise<Token[][] | null> {
  const lang = await languageFor(path);
  if (!lang) return null;

  const lines = patch.split("\n");
  const oldSide: number[] = [];
  const newSide: number[] = [];
  lines.forEach((line, i) => {
    if (line.startsWith("@@") || line.startsWith("\\")) return;
    if (!line.startsWith("+")) oldSide.push(i);
    if (!line.startsWith("-")) newSide.push(i);
  });

  const [oldTokens, newTokens] = await Promise.all([
    tokenize(oldSide.map((i) => lines[i].slice(1)).join("\n"), lang),
    tokenize(newSide.map((i) => lines[i].slice(1)).join("\n"), lang),
  ]);

  const result: Token[][] = lines.map(() => []);
  oldSide.forEach((lineIndex, k) => (result[lineIndex] = oldTokens[k] ?? []));
  // Context lines appear on both sides; the new side wins, as on GitHub.
  newSide.forEach((lineIndex, k) => (result[lineIndex] = newTokens[k] ?? []));
  return result;
}
