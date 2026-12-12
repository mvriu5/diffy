"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { Avatar } from "@base-ui/react/avatar";
import { Popover } from "@base-ui/react/popover";
import { Radio } from "@base-ui/react/radio";
import { RadioGroup } from "@base-ui/react/radio-group";
import { Toast } from "@base-ui/react/toast";
import { Button, buttonClass } from "@/components/ui";
import type { Item } from "@/lib/github";
import type { DiffSide, ReviewData, ReviewEvent, ReviewThread, ThreadComment } from "@/lib/reviews";
import { loadReviewData, replyToThreadAction, resolveThreadAction, submitReviewAction } from "./actions";
import { withTimeout } from "@/lib/timeout";
import { forgetComments } from "./prefetch";
import gh from "./github.module.css";
import merge from "./merge.module.css";
import styles from "./review.module.css";

/**
 * Code review inside the diff: comment on lines, collect the comments as drafts and
 * submit them as one review (comment, approve or request changes), like GitHub.
 * Existing threads show under their line, with reply and resolve.
 */

export interface Draft {
  id: string;
  path: string;
  line: number;
  /** First line of a multi-line comment (same side). */
  startLine?: number | null;
  side: DiffSide;
  body: string;
}

/** The open comment box: one line, or a range picked with Shift+click. */
export interface Composing {
  path: string;
  side: DiffSide;
  line: number;
  startLine: number | null;
}

/** Where a comment sits: the diff side and that side's line number. */
export const anchorKey = (side: DiffSide, line: number) => `${side}:${line}`;

interface FileAnchors {
  threads: Map<string, ReviewThread[]>;
  drafts: Map<string, Draft[]>;
  /** Threads whose code changed since; shown above the file's diff. */
  outdated: ReviewThread[];
  count: number;
}

interface ReviewContextValue {
  item: Item;
  data: ReviewData | null;
  error: string | null;
  retry: () => void;
  drafts: Draft[];
  anchorsFor: (path: string) => FileAnchors;
  composing: Composing | null;
  setComposing: (composing: Composing | null) => void;
  /** Text typed in the open box; survives the box moving when the range grows. */
  readComposeText: () => string;
  saveComposeText: (text: string) => void;
  addDraft: (draft: Omit<Draft, "id">) => void;
  updateDraft: (id: string, body: string) => void;
  removeDraft: (id: string) => void;
  postSingle: (draft: Omit<Draft, "id">) => Promise<string | null>;
  submit: (event: ReviewEvent, body: string) => Promise<string | null>;
  replied: (threadId: string, comment: ThreadComment) => void;
  resolved: (threadId: string, value: boolean) => void;
  form: { event: ReviewEvent; body: string };
  setForm: (form: { event: ReviewEvent; body: string }) => void;
}

const ReviewContext = createContext<ReviewContextValue | null>(null);

export function useReview() {
  return useContext(ReviewContext);
}

/** Review data survives collapsing the item; drafts survive a reload. */
const dataCache = new Map<string, ReviewData>();
/** When each PR's threads were loaded; reopening the diff within this time costs nothing. */
const loadedAt = new Map<string, number>();
const REVIEW_CACHE_MS = 60_000;
const draftKey = (prId: string) => `dashboard:review-drafts:${prId}`;

const draftListeners = new Set<() => void>();

function subscribeDrafts(listener: () => void) {
  draftListeners.add(listener);
  return () => draftListeners.delete(listener);
}

function readDraftsRaw(prId: string): string {
  return localStorage.getItem(draftKey(prId)) ?? "[]";
}

function parseDrafts(raw: string): Draft[] {
  try {
    return JSON.parse(raw) as Draft[];
  } catch {
    return [];
  }
}

function writeDrafts(prId: string, drafts: Draft[]) {
  if (drafts.length === 0) localStorage.removeItem(draftKey(prId));
  else localStorage.setItem(draftKey(prId), JSON.stringify(drafts));
  draftListeners.forEach((l) => l());
}

const EMPTY_ANCHORS: FileAnchors = { threads: new Map(), drafts: new Map(), outdated: [], count: 0 };

export function ReviewProvider({ item, children }: { item: Item; children: ReactNode }) {
  const toasts = Toast.useToastManager();
  const [data, setData] = useState<ReviewData | null>(() => dataCache.get(item.id) ?? null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const draftsRaw = useSyncExternalStore(subscribeDrafts, () => readDraftsRaw(item.id), () => "[]");
  const drafts = useMemo(() => parseDrafts(draftsRaw), [draftsRaw]);
  const [composing, setComposingState] = useState<Composing | null>(null);
  const composeText = useRef("");
  const setComposing = useCallback((next: Composing | null) => {
    if (!next) composeText.current = "";
    setComposingState(next);
  }, []);
  const [form, setForm] = useState<{ event: ReviewEvent; body: string }>({ event: "COMMENT", body: "" });

  const reload = useCallback(async () => {
    const result = await loadReviewData(item.id);
    if ("error" in result) {
      setError(result.error);
      return;
    }
    dataCache.set(item.id, result.review);
    loadedAt.set(item.id, Date.now());
    setData(result.review);
    setError(null);
  }, [item.id]);

  useEffect(() => {
    // Opened again within a minute: the cached threads are recent enough (own actions update them directly).
    if (attempt === 0 && Date.now() - (loadedAt.get(item.id) ?? 0) < REVIEW_CACHE_MS) return;
    let active = true;
    withTimeout(loadReviewData(item.id)).then((result) => {
      if (!active) return;
      if ("error" in result) {
        setError(result.error);
        return;
      }
      dataCache.set(item.id, result.review);
      loadedAt.set(item.id, Date.now());
      setData(result.review);
      setError(null);
    }, (e: Error) => active && setError(e.message));
    return () => {
      active = false;
    };
  }, [item.id, attempt]);

  const changeDrafts = useCallback(
    (update: (list: Draft[]) => Draft[]) => writeDrafts(item.id, update(parseDrafts(readDraftsRaw(item.id)))),
    [item.id],
  );

  const patchData = useCallback(
    (update: (threads: ReviewThread[]) => ReviewThread[]) =>
      setData((current) => {
        if (!current) return current;
        const next = { ...current, threads: update(current.threads) };
        dataCache.set(item.id, next);
        return next;
      }),
    [item.id],
  );

  const anchors = useMemo(() => {
    const byPath = new Map<string, FileAnchors>();
    const get = (path: string) => {
      let entry = byPath.get(path);
      if (!entry) byPath.set(path, (entry = { threads: new Map(), drafts: new Map(), outdated: [], count: 0 }));
      return entry;
    };
    for (const thread of data?.threads ?? []) {
      const entry = get(thread.path);
      entry.count += 1;
      if (thread.line === null) {
        entry.outdated.push(thread);
      } else {
        const key = anchorKey(thread.side, thread.line);
        entry.threads.set(key, [...(entry.threads.get(key) ?? []), thread]);
      }
    }
    for (const draft of drafts) {
      const entry = get(draft.path);
      entry.count += 1;
      const key = anchorKey(draft.side, draft.line);
      entry.drafts.set(key, [...(entry.drafts.get(key) ?? []), draft]);
    }
    return byPath;
  }, [data, drafts]);

  const value: ReviewContextValue = {
    item,
    data,
    error,
    retry: () => {
      setError(null);
      setAttempt((n) => n + 1);
    },
    drafts,
    anchorsFor: (path) => anchors.get(path) ?? EMPTY_ANCHORS,
    composing,
    setComposing,
    readComposeText: () => composeText.current,
    saveComposeText: (text) => {
      composeText.current = text;
    },
    addDraft: (draft) => changeDrafts((list) => [...list, { ...draft, id: crypto.randomUUID() }]),
    updateDraft: (id, body) => changeDrafts((list) => list.map((d) => (d.id === id ? { ...d, body } : d))),
    removeDraft: (id) => changeDrafts((list) => list.filter((d) => d.id !== id)),
    async postSingle(draft) {
      const { path, line, startLine, side, body } = draft;
      const result = await submitReviewAction({
        prId: item.id,
        event: "COMMENT",
        body: "",
        comments: [{ path, line, startLine: startLine ?? null, side, body }],
      });
      if ("error" in result) return result.error;
      forgetComments(item.id);
      await reload();
      return null;
    },
    async submit(event, body) {
      const comments = drafts.map(({ path, line, startLine, side, body }) => ({
        path,
        line,
        startLine: startLine ?? null,
        side,
        body,
      }));
      const result = await submitReviewAction({ prId: item.id, event, body, comments });
      if ("error" in result) return result.error;
      changeDrafts(() => []);
      setForm({ event: "COMMENT", body: "" });
      forgetComments(item.id);
      await reload();
      toasts.add({
        title: event === "APPROVE" ? "Freigegeben" : event === "REQUEST_CHANGES" ? "Änderungen angefragt" : "Review abgeschickt",
        description: `${item.repo}#${item.number}`,
      });
      return null;
    },
    replied: (threadId, comment) =>
      patchData((threads) => threads.map((t) => (t.id === threadId ? { ...t, comments: [...t.comments, comment] } : t))),
    resolved: (threadId, isResolved) =>
      patchData((threads) => threads.map((t) => (t.id === threadId ? { ...t, isResolved } : t))),
    form,
    setForm,
  };

  return <ReviewContext.Provider value={value}>{children}</ReviewContext.Provider>;
}

/* ───────────────────────── Line level ───────────────────────── */

/** The selected lines of the open box in this file, for highlighting. */
export function useSelectedLines(path: string): { side: DiffSide; from: number; to: number } | null {
  const c = useReview()?.composing;
  if (!c || c.path !== path) return null;
  return { side: c.side, from: c.startLine ?? c.line, to: c.line };
}

/**
 * "+" in the line's gutter that opens a comment box under it. With a box open in the
 * same file and side, Shift+click extends it to a range of lines.
 */
export function CommentLineButton({ path, side, line }: { path: string; side: DiffSide; line: number }) {
  const review = useReview();
  if (!review) return null;

  function onClick(event: React.MouseEvent) {
    const c = review!.composing;
    if (event.shiftKey && c && c.path === path && c.side === side) {
      const start = Math.min(c.startLine ?? c.line, line);
      const end = Math.max(c.line, line);
      review!.setComposing({ path, side, line: end, startLine: start === end ? null : start });
      return;
    }
    const same = c && c.path === path && c.side === side && c.line === line && c.startLine === null;
    review!.setComposing(same ? null : { path, side, line, startLine: null });
  }

  return (
    <button
      type="button"
      className={styles.lineButton}
      onClick={onClick}
      aria-label="Zeile kommentieren"
      title="Zeile kommentieren · Umschalt+Klick wählt einen Bereich"
    >
      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden>
        <path d="M8 3v10M3 8h10" />
      </svg>
    </button>
  );
}

/** Threads, drafts and the open comment box of one diff line, as table rows. */
export function LineExtras({
  path,
  side,
  line,
  colSpan,
  codeFor,
}: {
  path: string;
  side: DiffSide;
  line: number;
  colSpan: number;
  /** Code of new-side lines from..to, for suggestions. */
  codeFor: (from: number, to: number) => string;
}) {
  const review = useReview();
  if (!review) return null;
  const key = anchorKey(side, line);
  const anchors = review.anchorsFor(path);
  const threads = anchors.threads.get(key);
  const drafts = anchors.drafts.get(key);
  const c = review.composing;
  const composing = c !== null && c.path === path && c.side === side && c.line === line ? c : null;
  if (!threads && !drafts && !composing) return null;

  return (
    <tr className={styles.extraRow}>
      <td colSpan={colSpan} className={styles.extraCell}>
        <div className={styles.inline}>
          {threads?.map((t) => <Thread key={t.id} thread={t} />)}
          {drafts?.map((d) => <DraftEntry key={d.id} draft={d} />)}
          {composing && (
            <NewComment
              key={`${composing.startLine}-${composing.line}`}
              composing={composing}
              code={side === "RIGHT" ? codeFor(composing.startLine ?? line, line) : null}
            />
          )}
        </div>
      </td>
    </tr>
  );
}

/** Outdated threads of a file: their code changed, so they no longer have a line. */
export function OutdatedThreads({ path }: { path: string }) {
  const review = useReview();
  const [open, setOpen] = useState(false);
  const outdated = review?.anchorsFor(path).outdated ?? [];
  if (outdated.length === 0) return null;
  const unresolved = outdated.filter((t) => !t.isResolved).length;
  return (
    <div className={styles.outdated}>
      <button type="button" className={styles.outdatedToggle} onClick={() => setOpen(!open)} aria-expanded={open}>
        {outdated.length === 1 ? "1 veralteter Kommentar" : `${outdated.length} veraltete Kommentare`}
        {unresolved > 0 && <span className={styles.openCount}>{unresolved} offen</span>}
        <span className={styles.outdatedHint}>{open ? "Ausblenden" : "Anzeigen"}</span>
      </button>
      {open && (
        <div className={styles.outdatedList}>
          {outdated.map((t) => (
            <Thread key={t.id} thread={t} showLine />
          ))}
        </div>
      )}
    </div>
  );
}

/** Comment count for the file header. */
export function useFileCommentCount(path: string) {
  return useReview()?.anchorsFor(path).count ?? 0;
}

function submitOnModEnter(event: React.KeyboardEvent, submit: () => void) {
  if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
    event.preventDefault();
    submit();
  }
}

function lineLabel(line: number, startLine: number | null | undefined, side: DiffSide) {
  const range = startLine ? `Zeilen ${startLine}–${line}` : `Zeile ${line}`;
  return side === "LEFT" ? `${range} (alt)` : range;
}

function NewComment({ composing, code }: { composing: Composing; code: string | null }) {
  const review = useReview()!;
  const { path, side, line, startLine } = composing;
  const [body, setBodyState] = useState(review.readComposeText);
  const setBody = (value: string) => {
    review.saveComposeText(value);
    setBodyState(value);
  };
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ref = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const area = ref.current;
    if (!area) return;
    area.focus();
    area.setSelectionRange(area.value.length, area.value.length);
  }, []);

  function addToReview() {
    if (!body.trim()) return;
    review.addDraft({ path, side, line, startLine, body: body.trim() });
    review.setComposing(null);
  }

  /** GitHub suggestion block with the selected code, ready to edit. */
  function suggest() {
    if (code === null) return;
    const area = ref.current;
    const block = `\`\`\`suggestion\n${code}\n\`\`\``;
    const at = area?.selectionStart ?? body.length;
    const before = body.slice(0, at);
    const prefix = before && !before.endsWith("\n") ? "\n" : "";
    const next = before + prefix + block + body.slice(at);
    setBody(next);
    requestAnimationFrame(() => {
      if (!area) return;
      area.focus();
      // Cursor inside the block, at the end of the code.
      const pos = (before + prefix).length + "```suggestion\n".length + code.length;
      area.setSelectionRange(pos, pos);
    });
  }

  async function single() {
    if (!body.trim() || busy) return;
    setBusy(true);
    setError(null);
    const message = await review.postSingle({ path, side, line, startLine, body: body.trim() });
    setBusy(false);
    if (message) setError(message);
    else review.setComposing(null);
  }

  return (
    <div className={styles.box}>
      <textarea
        ref={ref}
        className={styles.textarea}
        value={body}
        onChange={(e) => setBody(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            review.setComposing(null);
          }
          submitOnModEnter(e, addToReview);
        }}
        placeholder={`Kommentar zu ${lineLabel(line, startLine, side)} · Markdown`}
        rows={3}
      />
      {error && <p className={styles.error}>{error}</p>}
      <div className={styles.boxActions}>
        {code !== null && (
          <Button variant="ghost" onClick={suggest} title="Codeänderung vorschlagen, die der Autor mit einem Klick übernimmt">
            <SuggestIcon />
            Vorschlag
          </Button>
        )}
        <span className={styles.hint}>
          {startLine ? lineLabel(line, startLine, side) : "Umschalt+Klick: Bereich"}
        </span>
        <Button variant="ghost" onClick={() => review.setComposing(null)}>
          Abbrechen
        </Button>
        <Button onClick={single} disabled={!body.trim() || busy}>
          {busy ? "Sende…" : "Einzeln senden"}
        </Button>
        <Button variant="primary" onClick={addToReview} disabled={!body.trim() || busy}>
          Zum Review hinzufügen
        </Button>
      </div>
    </div>
  );
}

function DraftEntry({ draft }: { draft: Draft }) {
  const review = useReview()!;
  const [editing, setEditing] = useState(false);
  const [body, setBody] = useState(draft.body);

  function save() {
    if (!body.trim()) return;
    review.updateDraft(draft.id, body.trim());
    setEditing(false);
  }

  return (
    <div className={`${styles.box} ${styles.draft}`}>
      <div className={styles.head}>
        <span className={styles.pending}>Ausstehend</span>
        <span className={styles.headText}>
          {draft.startLine ? `${lineLabel(draft.line, draft.startLine, draft.side)} · ` : ""}wird mit dem Review abgeschickt
        </span>
        {!editing && (
          <span className={styles.headActions}>
            <Button variant="ghost" onClick={() => setEditing(true)}>
              Bearbeiten
            </Button>
            <Button variant="ghost" onClick={() => review.removeDraft(draft.id)}>
              Löschen
            </Button>
          </span>
        )}
      </div>
      {editing ? (
        <>
          <textarea
            className={styles.textarea}
            value={body}
            autoFocus
            onChange={(e) => setBody(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.stopPropagation();
                setEditing(false);
                setBody(draft.body);
              }
              submitOnModEnter(e, save);
            }}
            rows={3}
          />
          <div className={styles.boxActions}>
            <Button
              variant="ghost"
              onClick={() => {
                setEditing(false);
                setBody(draft.body);
              }}
            >
              Abbrechen
            </Button>
            <Button variant="primary" onClick={save} disabled={!body.trim()}>
              Speichern
            </Button>
          </div>
        </>
      ) : (
        <p className={styles.draftBody}>{draft.body}</p>
      )}
    </div>
  );
}

const dateFormat = new Intl.DateTimeFormat("de", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

function Thread({ thread, showLine = false }: { thread: ReviewThread; showLine?: boolean }) {
  const review = useReview()!;
  // Resolved threads start folded, like on GitHub.
  const [open, setOpen] = useState(!thread.isResolved);
  const [replying, setReplying] = useState(false);
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const first = thread.comments[0];

  async function reply() {
    if (!body.trim() || busy) return;
    setBusy(true);
    setError(null);
    const result = await replyToThreadAction(thread.id, body);
    setBusy(false);
    if ("error" in result) {
      setError(result.error);
      return;
    }
    review.replied(thread.id, result.comment);
    setBody("");
    setReplying(false);
  }

  async function toggleResolved() {
    setBusy(true);
    setError(null);
    const next = !thread.isResolved;
    const result = await resolveThreadAction(thread.id, next);
    setBusy(false);
    if ("error" in result) {
      setError(result.error);
      return;
    }
    review.resolved(thread.id, next);
    setOpen(!next);
  }

  if (!open) {
    return (
      <button type="button" className={`${styles.box} ${styles.folded}`} onClick={() => setOpen(true)}>
        <span className={styles.resolvedTag}>Erledigt</span>
        <span className={styles.foldedText}>
          <strong>{first?.author}</strong> {first?.body.replace(/\s+/g, " ").slice(0, 140)}
        </span>
        {thread.comments.length > 1 && <span className={styles.headText}>+{thread.comments.length - 1}</span>}
      </button>
    );
  }

  return (
    <div className={`${styles.box} ${thread.isResolved ? styles.resolved : ""}`}>
      {(showLine || thread.isResolved) && (
        <div className={styles.threadHead}>
          {showLine && thread.originalLine !== null && <span className={styles.headText}>ursprünglich Zeile {thread.originalLine}</span>}
          {thread.isResolved && (
            <button type="button" className={styles.foldButton} onClick={() => setOpen(false)}>
              Erledigt · zuklappen
            </button>
          )}
        </div>
      )}
      <ol className={styles.thread}>
        {thread.comments.map((c) => (
          <li key={c.id} className={styles.threadComment}>
            <Avatar.Root className={styles.avatar}>
              {c.avatarUrl && <Avatar.Image src={c.avatarUrl} alt="" width={20} height={20} />}
              <Avatar.Fallback className={gh.avatarFallback}>{c.author.slice(0, 1).toUpperCase()}</Avatar.Fallback>
            </Avatar.Root>
            <div className={styles.commentMain}>
              <div className={styles.head}>
                <strong className={styles.author}>{c.author}</strong>
                <a href={c.url} target="_blank" rel="noreferrer" className={styles.date}>
                  {dateFormat.format(new Date(c.createdAt))}
                </a>
              </div>
              <div className={gh.markdown} dangerouslySetInnerHTML={{ __html: c.bodyHtml }} />
            </div>
          </li>
        ))}
      </ol>
      {error && <p className={styles.error}>{error}</p>}
      {replying ? (
        <div className={styles.replyBox}>
          <textarea
            className={styles.textarea}
            value={body}
            autoFocus
            onChange={(e) => setBody(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.stopPropagation();
                setReplying(false);
              }
              submitOnModEnter(e, reply);
            }}
            placeholder="Antworten · Markdown"
            rows={2}
          />
          <div className={styles.boxActions}>
            <Button variant="ghost" onClick={() => setReplying(false)}>
              Abbrechen
            </Button>
            <Button variant="primary" onClick={reply} disabled={!body.trim() || busy}>
              {busy ? "Sende…" : "Antworten"}
            </Button>
          </div>
        </div>
      ) : (
        <div className={styles.threadActions}>
          {thread.canReply && (
            <button type="button" className={styles.replyField} onClick={() => setReplying(true)}>
              Antworten…
            </button>
          )}
          {thread.canResolve && (
            <Button onClick={toggleResolved} disabled={busy}>
              {thread.isResolved ? "Wieder öffnen" : "Als erledigt markieren"}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

/** Shown in the diff summary when the threads could not be loaded: the diff alone would look uncommented. */
export function ReviewLoadError() {
  const review = useReview();
  if (!review?.error) return null;
  return (
    <span className={styles.loadError}>
      Review-Kommentare nicht geladen: {review.error}
      <button type="button" className={styles.retry} onClick={review.retry}>
        Erneut versuchen
      </button>
    </span>
  );
}

/* ───────────────────────── Submitting ───────────────────────── */

const EVENTS: { value: ReviewEvent; title: string; hint: string }[] = [
  { value: "COMMENT", title: "Kommentar", hint: "Feedback ohne ausdrückliche Freigabe." },
  { value: "APPROVE", title: "Freigeben", hint: "Die Änderungen können gemergt werden." },
  { value: "REQUEST_CHANGES", title: "Änderungen anfragen", hint: "Vor dem Merge muss etwas angepasst werden." },
];

/** "Review abschicken" with a popover for summary and verdict, like GitHub's "Finish your review". */
export function ReviewSubmit({ floating = false }: { floating?: boolean }) {
  const review = useReview();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (!review) return null;
  const { form, setForm, drafts, data } = review;
  const isAuthor = data?.isAuthor ?? false;
  const event = isAuthor ? "COMMENT" : form.event;
  const empty = event !== "APPROVE" && !form.body.trim() && drafts.length === 0;

  async function send() {
    if (busy || empty) return;
    setBusy(true);
    setError(null);
    const message = await review!.submit(event, form.body);
    setBusy(false);
    if (message) setError(message);
    else setOpen(false);
  }

  const count = drafts.length;
  if (floating && count === 0) return null;
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
        className={
          floating ? styles.floating : `${buttonClass({ variant: count > 0 ? "primary" : "default" })} ${styles.submitTrigger}`
        }
      >
        {floating ? (
          <>
            <span className={styles.floatingCount}>{count}</span>
            {count === 1 ? "ausstehender Kommentar" : "ausstehende Kommentare"}
            <span className={styles.floatingAction}>Review abschicken</span>
          </>
        ) : (
          <>
            Review abschicken
            {count > 0 && <span className={styles.triggerCount}>{count}</span>}
          </>
        )}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side={floating ? "top" : "bottom"} align="end" sideOffset={8} className={styles.positioner}>
          <Popover.Popup className={styles.popup}>
            <Popover.Title className={styles.popupTitle}>Review abschließen</Popover.Title>
            <textarea
              className={styles.textarea}
              value={form.body}
              autoFocus
              onChange={(e) => setForm({ ...form, body: e.target.value })}
              onKeyDown={(e) => submitOnModEnter(e, send)}
              placeholder="Zusammenfassung (optional) · Markdown"
              rows={4}
            />
            <RadioGroup
              value={event}
              onValueChange={(value) => setForm({ ...form, event: value as ReviewEvent })}
              className={merge.methods}
              aria-label="Art des Reviews"
            >
              {EVENTS.map((e) => {
                const disabled = isAuthor && e.value !== "COMMENT";
                return (
                  <label key={e.value} className={`${merge.method} ${disabled ? styles.disabled : ""}`}>
                    <Radio.Root value={e.value} className={merge.radio} disabled={disabled}>
                      <Radio.Indicator className={merge.radioIndicator} />
                    </Radio.Root>
                    <span>
                      <span className={merge.methodTitle}>{e.title}</span>
                      <span className={merge.methodHint}>
                        {disabled ? "Nicht möglich bei deinem eigenen Pull Request." : e.hint}
                      </span>
                    </span>
                  </label>
                );
              })}
            </RadioGroup>
            {data?.hasPendingReview && (
              <p className={styles.warning}>
                Du hast auf GitHub ein angefangenes Review. Schließe es dort ab oder verwirf es, sonst lehnt GitHub dieses ab.
              </p>
            )}
            {error && <p className={styles.error}>{error}</p>}
            <div className={styles.boxActions}>
              <span className={styles.hint}>
                {count === 0 ? "Keine Zeilenkommentare" : count === 1 ? "1 Zeilenkommentar" : `${count} Zeilenkommentare`}
              </span>
              <Popover.Close className={buttonClass({ variant: "ghost" })}>Abbrechen</Popover.Close>
              <Button variant="primary" onClick={send} disabled={busy || empty}>
                {busy ? "Sende…" : "Abschicken"}
              </Button>
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

function SuggestIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M2.5 13.5h3l7-7-3-3-7 7zM8.5 4.5l3 3" />
    </svg>
  );
}
