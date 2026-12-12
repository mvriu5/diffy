import { Bone, buttonClass } from "@/components/ui";
import { useEffect, useState } from "react";
import type { ConflictInfo, Item } from "@/lib/github";
import { loadConflicts } from "./actions";
import { copyText } from "./item-details";
import styles from "./github.module.css";

type State = { status: "loading" } | { status: "error"; message: string } | { status: "done"; info: ConflictInfo };

/** Survives closing and reopening the tooltip; cleared on a full page load. */
const cache = new Map<string, ConflictInfo>();

/** Tooltip content for a merge conflict: affected files and a prompt for a coding agent. */
export function ConflictDetails({ item }: { item: Item }) {
  const [state, setState] = useState<State>(() => {
    const cached = cache.get(item.id);
    return cached ? { status: "done", info: cached } : { status: "loading" };
  });
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (cache.has(item.id)) return;
    let active = true;
    loadConflicts(item.repo, item.number).then((result) => {
      if (!active) return;
      if ("error" in result) {
        setState({ status: "error", message: result.error });
      } else {
        cache.set(item.id, result.info);
        setState({ status: "done", info: result.info });
      }
    });
    return () => {
      active = false;
    };
  }, [item.id, item.repo, item.number]);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);

  const info = state.status === "done" ? state.info : null;

  return (
    <div className={styles.conflict}>
      <div className={styles.conflictHead}>
        <span className={styles.tooltipTitle}>
          Merge-Konflikt{info && <> mit <code>{info.baseRef}</code></>}
        </span>
        <button
          type="button"
          className={buttonClass()}
          disabled={!info}
          onClick={() => info && copyText(agentPrompt(info)).then(setCopied)}
          title="Prompt für einen Coding-Agent kopieren, der die Konflikte auflöst"
        >
          {copied ? "Kopiert" : "Agent-Prompt kopieren"}
        </button>
      </div>
      {state.status === "loading" && (
        <ul className={styles.conflictFiles} aria-busy="true" aria-label="Betroffene Dateien laden">
          {["70%", "52%", "61%"].map((width, i) => (
            <li key={i} className={styles.skeletonFile}>
              <Bone width={width} height={8} />
            </li>
          ))}
        </ul>
      )}
      {state.status === "error" && <p className={styles.conflictMuted}>{state.message}</p>}
      {info &&
        (info.files.length > 0 ? (
          <ul className={styles.conflictFiles}>
            {info.files.map((file) => (
              <li key={file}>{file}</li>
            ))}
          </ul>
        ) : (
          <p className={styles.conflictMuted}>Keine gemeinsam geänderten Dateien gefunden.</p>
        ))}
    </div>
  );
}

function agentPrompt(info: ConflictInfo): string {
  const remote = info.headRepo
    ? `Der Branch liegt im Fork ${info.headRepo}; richte dafür ein Remote ein und pushe dorthin.\n\n`
    : "";
  const files =
    info.files.length > 0
      ? `Wahrscheinlich betroffene Dateien (auf beiden Seiten geändert):\n${info.files.map((f) => `- ${f}`).join("\n")}\n\n`
      : "";

  return `Löse die Merge-Konflikte im Pull Request ${info.repo}#${info.number} „${info.title}“:
${info.url}

Der Branch \`${info.headRef}\` lässt sich nicht konfliktfrei in \`${info.baseRef}\` mergen.
${remote}${files}Vorgehen:
1. \`git fetch origin\` ausführen und den Branch \`${info.headRef}\` auschecken.
2. \`origin/${info.baseRef}\` in \`${info.headRef}\` mergen. Kein Rebase und kein Force-Push.
3. Jeden Konflikt so auflösen, dass die Absicht beider Seiten erhalten bleibt. Lies dafür die Änderungen beider Seiten. Wenn eine Auflösung unklar ist, frag nach, statt zu raten.
4. Build, Lint und Tests ausführen und alles beheben, was durch den Merge kaputtgegangen ist.
5. Den Merge-Commit erstellen und \`${info.headRef}\` pushen.
6. Kurz zusammenfassen, welche Konflikte es gab und wie du sie gelöst hast.
`;
}
