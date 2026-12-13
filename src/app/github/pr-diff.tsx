import { requestHighlight } from "@/lib/highlight-client";
import { useViewport } from "@/components/use-viewport";
import { Fragment, memo, startTransition, useMemo, useEffect, useState } from "react";
import { Collapsible } from "@base-ui/react/collapsible";
import type { Item } from "@/lib/github";
import type { Token } from "@/lib/highlight";
import type { PrFile } from "@/lib/pr-files";
import type { DiffSide } from "@/lib/reviews";
import { Bone } from "@/components/ui";
import { cachedFiles, filesFor } from "./prefetch";
import { CommentLineButton, LineExtras, OutdatedThreads, ReviewLoadError, ReviewProvider, ReviewSubmit, useFileCommentCount, useSelectedLines } from "./review";
import styles from "./diff.module.css";

type State =
  | { status: "loading" }
  | { status: "error"; message: string }
  | { status: "done"; files: PrFile[]; truncated: boolean };

/** Files with more diff lines than this start collapsed, like GitHub's "Load diff". */
const LARGE_DIFF_LINES = 400;
/** With this many files, all start collapsed so the list stays scannable. */
const MANY_FILES = 25;

/** File count of an already loaded diff, for the tab label. */
export function cachedFileCount(id: string): number | null {
  return cachedFiles(id)?.files.length ?? null;
}

/** The diff plus review: comment on lines and submit a review. */
export function PrDiff(props: { item: Item; onCount?: (files: number) => void }) {
  return (
    <ReviewProvider item={props.item}>
      <DiffView {...props} />
    </ReviewProvider>
  );
}

function DiffView({ item, onCount }: { item: Item; onCount?: (files: number) => void }) {
  const [state, setState] = useState<State>(() => {
    const cached = cachedFiles(item.id);
    return cached ? { status: "done", ...cached } : { status: "loading" };
  });

  useEffect(() => {
    let active = true;
    filesFor({ id: item.id, repo: item.repo, number: item.number }).then(
      (result) => {
        if (!active) return;
        setState({ status: "done", ...result });
        onCount?.(result.files.length);
      },
      (error: Error) => active && setState({ status: "error", message: error.message }),
    );
    return () => {
      active = false;
    };
  }, [item.id, item.repo, item.number, onCount]);

  if (state.status === "loading") return <DiffSkeleton />;
  if (state.status === "error") return <p className={styles.muted}>Änderungen konnten nicht geladen werden: {state.message}</p>;
  if (state.files.length === 0) return <p className={styles.muted}>Keine Änderungen.</p>;

  const additions = state.files.reduce((n, f) => n + f.additions, 0);
  const deletions = state.files.reduce((n, f) => n + f.deletions, 0);
  const collapseAll = state.files.length >= MANY_FILES;

  return (
    <div className={styles.diff}>
      <p className={styles.summary}>
        {state.files.length === 1 ? "1 Datei" : `${state.files.length} Dateien`} geändert
        <span className={styles.add}>+{additions}</span>
        <span className={styles.del}>−{deletions}</span>
        {state.truncated && <span className={styles.muted}> · nur die ersten {state.files.length} Dateien</span>}
        <ReviewLoadError />
        <ReviewSubmit />
      </p>
      <ReviewSubmit floating />
      {state.files.map((file) => (
        <FileDiff key={file.filename} file={file} defaultOpen={!collapseAll && file.additions + file.deletions <= LARGE_DIFF_LINES} />
      ))}
    </div>
  );
}

const SKELETON_FILES = [
  { name: "42%", lines: ["38%", "62%", "54%", "70%", "30%", "58%"] },
  { name: "30%", lines: ["46%", "66%", "40%"] },
];

/** Changes while they load: summary line and file cards (header + diff lines), like FileDiff. */
function DiffSkeleton() {
  return (
    <div className={styles.diff} aria-busy="true" aria-label="Änderungen laden">
      <p className={`${styles.summary} ${styles.skeletonRow}`}>
        <Bone width={120} height={11} />
        <Bone width={28} height={11} />
        <Bone width={28} height={11} />
      </p>
      {SKELETON_FILES.map((file, i) => (
        <div key={i} className={styles.file}>
          <div className={styles.fileHead}>
            <span className={`${styles.fileToggle} ${styles.skeletonRow}`}>
              <Bone width={12} height={12} radius={3} />
              <Bone width={file.name} height={11} />
            </span>
            <span className={styles.fileStats}>
              <Bone width={24} height={10} />
              <Bone width={24} height={10} />
            </span>
            <Bone width={46} height={10} />
          </div>
          <div className={styles.skeletonPatch}>
            {file.lines.map((width, j) => (
              <div key={j} className={styles.skeletonPatchLine}>
                <span className={styles.skeletonNum}>
                  <Bone width={14} height={8} />
                </span>
                <span className={styles.skeletonNum}>
                  <Bone width={14} height={8} />
                </span>
                <Bone width={width} height={8} />
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}

type FileKind = "added" | "removed" | "modified" | "renamed";

const FILE_KIND: Record<PrFile["status"], FileKind> = {
  added: "added",
  removed: "removed",
  modified: "modified",
  changed: "modified",
  unchanged: "modified",
  renamed: "renamed",
  copied: "renamed",
};

const FILE_KIND_LABEL: Record<FileKind, string> = {
  added: "Neue Datei",
  removed: "Gelöschte Datei",
  modified: "Geänderte Datei",
  renamed: "Umbenannte Datei",
};

/** Leading file icon like GitHub's review file tree: green plus, yellow dot, red minus, gray arrow. */
function FileStatusIcon({ status }: { status: PrFile["status"] }) {
  const kind = FILE_KIND[status];
  return (
    <span className={`${styles.fileIcon} ${styles[`file_${kind}`]}`} title={FILE_KIND_LABEL[kind]} role="img" aria-label={FILE_KIND_LABEL[kind]}>
      <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
        <rect x="2.25" y="2.25" width="11.5" height="11.5" rx="2.5" />
        {kind === "added" && <path d="M8 5.25v5.5M5.25 8h5.5" />}
        {kind === "removed" && <path d="M5.25 8h5.5" />}
        {kind === "modified" && <circle cx="8" cy="8" r="1.75" fill="currentColor" stroke="none" />}
        {kind === "renamed" && <path d="M5.25 8h5.5M8.5 5.75 10.75 8 8.5 10.25" />}
      </svg>
    </span>
  );
}

function FileDiff({ file, defaultOpen }: { file: PrFile; defaultOpen: boolean }) {
  const [open, setOpen] = useState(defaultOpen);
  const comments = useFileCommentCount(file.filename);

  return (
    <Collapsible.Root open={open} onOpenChange={setOpen} className={styles.file}>
      <div className={styles.fileHead}>
        <Collapsible.Trigger className={styles.fileToggle} aria-label={open ? "Datei zuklappen" : "Datei aufklappen"}>
          <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M6 4l4 4-4 4" />
          </svg>
          <FileStatusIcon status={file.status} />
          <span className={styles.fileName}>
            {file.previousFilename && file.previousFilename !== file.filename && (
              <span className={styles.previousName}>{file.previousFilename} → </span>
            )}
            {file.filename}
          </span>
        </Collapsible.Trigger>
        {comments > 0 && (
          <span className={styles.fileComments} title={`${comments} Kommentare`}>
            <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" aria-hidden>
              <path d="M2.5 3.5h11v7h-6l-3 2.5v-2.5h-2z" />
            </svg>
            {comments}
          </span>
        )}
        <span className={styles.fileStats}>
          <span className={styles.add}>+{file.additions}</span>
          <span className={styles.del}>−{file.deletions}</span>
        </span>
        <a href={file.url} target="_blank" rel="noreferrer" className={styles.fileLink} title="Datei auf GitHub öffnen">
          Ansehen
        </a>
      </div>
      <Collapsible.Panel className={styles.filePanel}>
        <OutdatedThreads path={file.filename} />
        {file.patch ? (
          <Patch path={file.filename} patch={file.patch} />
        ) : (
          <p className={styles.noPatch}>
            {file.status === "renamed" && file.additions + file.deletions === 0
              ? "Nur umbenannt, Inhalt unverändert."
              : "Kein Diff verfügbar (Binärdatei oder zu groß)."}
          </p>
        )}
      </Collapsible.Panel>
    </Collapsible.Root>
  );
}

type Line =
  | { kind: "hunk"; text: string }
  | { kind: "add" | "del" | "ctx"; text: string; oldNo: number | null; newNo: number | null }
  | { kind: "meta"; text: string };

/** Parses GitHub's unified diff hunks into rows with old/new line numbers. */
function parsePatch(patch: string): Line[] {
  const lines: Line[] = [];
  let oldNo = 0;
  let newNo = 0;
  for (const raw of patch.split("\n")) {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/.exec(raw);
    if (hunk) {
      oldNo = Number(hunk[1]);
      newNo = Number(hunk[2]);
      lines.push({ kind: "hunk", text: raw });
    } else if (raw.startsWith("+")) {
      lines.push({ kind: "add", text: raw.slice(1), oldNo: null, newNo: newNo++ });
    } else if (raw.startsWith("-")) {
      lines.push({ kind: "del", text: raw.slice(1), oldNo: oldNo++, newNo: null });
    } else if (raw.startsWith("\\")) {
      lines.push({ kind: "meta", text: raw }); // "\ No newline at end of file"
    } else {
      lines.push({ kind: "ctx", text: raw.slice(1), oldNo: oldNo++, newNo: newNo++ });
    }
  }
  return lines;
}

type CodeLine = Extract<Line, { kind: "add" | "del" | "ctx" }>;

/** Removed lines are commented on the old side, everything else on the new side (GitHub's LEFT/RIGHT). */
function sideOf(line: CodeLine): { side: DiffSide; line: number } {
  return line.kind === "del" ? { side: "LEFT", line: line.oldNo! } : { side: "RIGHT", line: line.newNo! };
}


/** Syntax-colored line: each run carries its GitHub light and dark theme color. */
function Code({ text, tokens }: { text: string; tokens: Token[] | undefined }) {
  if (!tokens || tokens.length === 0) return <>{text}</>;
  return (
    <>
      {tokens.map((t, i) =>
        t.length === 1 ? (
          <span key={i}>{t[0]}</span>
        ) : (
          <span key={i} className={styles.tok} style={{ "--l": t[1], "--d": t[2] } as React.CSSProperties}>
            {t[0]}
          </span>
        ),
      )}
    </>
  );
}

const BLOCK_SIZE = 64;

function Patch({ path, patch }: { path: string; patch: string }) {
  const lines = useMemo(() => parsePatch(patch), [patch]);
  const raw = useMemo(() => patch.split("\n"), [patch]);
  return (
    <div className={styles.patch}>
      <table className={styles.table}>
        {Array.from({ length: Math.ceil(lines.length / BLOCK_SIZE) }, (_, index) => (
          <PatchBlock key={index} path={path} lines={lines} raw={raw} start={index * BLOCK_SIZE} />
        ))}
      </table>
    </div>
  );
}

type BlockProps = { path: string; lines: Line[]; raw: string[]; start: number };

const PatchBlock = memo(function PatchBlock(props: BlockProps) {
  const block = useViewport<HTMLTableSectionElement>(20 * Math.min(BLOCK_SIZE, props.lines.length - props.start));
  return (
    <tbody ref={block.ref}>
      {block.visible ? <VisibleLines {...props} /> : (
        <tr aria-hidden><td colSpan={3} style={{ height: block.height, padding: 0 }} /></tr>
      )}
    </tbody>
  );
});

function VisibleLines({ path, lines, raw, start }: BlockProps) {
  const [highlight, setHighlight] = useState<Token[][] | null>(null);
  useEffect(() => {
    // Include preceding context for multiline strings and comments.
    const from = Math.max(0, start - 32);
    const source = raw.slice(from, start + BLOCK_SIZE).join("\n");
    if (source.length > 64 * 1024) return;
    return requestHighlight(source, path, (tokens) => {
      startTransition(() => setHighlight(tokens.slice(start - from)));
    });
  }, [path, raw, start]);
  const selected = useSelectedLines(path);
  const isSelected = (line: CodeLine) => {
    if (!selected) return false;
    const { side, line: n } = sideOf(line);
    return side === selected.side && n >= selected.from && n <= selected.to;
  };
  // New-side code by line number, for suggestion blocks.
  const codeFor = (from: number, to: number) =>
    lines
      .filter((l): l is CodeLine => (l.kind === "add" || l.kind === "ctx") && l.newNo! >= from && l.newNo! <= to)
      .map((l) => l.text)
      .join("\n");
  return lines.slice(start, start + BLOCK_SIZE).map((line, i) =>
    line.kind === "hunk" || line.kind === "meta" ? (
      <tr key={i} className={line.kind === "hunk" ? styles.hunkRow : styles.metaRow}>
        <td colSpan={2} className={styles.num} />
        <td className={styles.code}>{line.text}</td>
      </tr>
    ) : (
      <Fragment key={i}>
        <tr className={`${styles[`${line.kind}Row`]} ${isSelected(line) ? styles.selectedRow : ""}`}>
          <td className={styles.num}>{line.oldNo ?? ""}</td>
          <td className={styles.num}>{line.newNo ?? ""}</td>
          <td className={styles.code}>
            <CommentLineButton path={path} {...sideOf(line)} />
            <span className={styles.sign} aria-hidden>
              {line.kind === "add" ? "+" : line.kind === "del" ? "−" : " "}
            </span>
            <Code text={line.text} tokens={highlight?.[i]} />
          </td>
        </tr>
        <LineExtras path={path} {...sideOf(line)} colSpan={3} codeFor={codeFor} />
      </Fragment>
    ),
  );
}
