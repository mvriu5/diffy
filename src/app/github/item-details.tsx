import { Bone, buttonClass, EmptyState, Tip } from "@/components/ui";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { Avatar } from "@base-ui/react/avatar";
import { Tabs } from "@base-ui/react/tabs";
import type { Comment, Item, ItemAuthor } from "@/lib/github";
import { postComment } from "./actions";
import { CloseButton } from "./close-issue";
import { MergeButton } from "./merge-dialog";
import { PipelinePanel } from "./pipeline";
import { cachedFileCount, PrDiff } from "./pr-diff";
import { cachedComments, commentsFor, commentVersion, forgetComments, setCachedComments, subscribeCommentVersions } from "./prefetch";
import styles from "./github.module.css";

type CommentsState = { status: "loading" } | { status: "error"; message: string } | { status: "done"; comments: Comment[] };

/** Loaded comments survive collapsing and re-expanding an item. */

export function ItemDetails({ item, allowMerge = true }: { item: Item; allowMerge?: boolean }) {
  // A failed pipeline is what needs attention first.
  const [tab, setTab] = useState<"body" | "comments" | "files" | "pipeline">(() =>
    item.kind === "pr" && item.checks === "failure" ? "pipeline" : "body",
  );
  const [fileCount, setFileCount] = useState<number | null>(() => cachedFileCount(item.id));
  const [comments, setComments] = useState<CommentsState>(() => {
    const cached = cachedComments(item.id);
    return cached ? { status: "done", comments: cached } : { status: "loading" };
  });

  const version = useSyncExternalStore(subscribeCommentVersions, () => commentVersion(item.id), () => 0);

  // Usually already prefetched (row hovered or selected); also fills the tab counts.
  // Reloads when a review sent from the diff added comments.
  useEffect(() => {
    let active = true;
    commentsFor(item.id).then(
      (list) => active && setComments({ status: "done", comments: list }),
      (error: Error) => active && setComments({ status: "error", message: error.message }),
    );
    return () => {
      active = false;
    };
  }, [item.id, version]);

  function selectTab(value: typeof tab) {
    setTab(value);
  }

  const count = comments?.status === "done" ? comments.comments.length : null;
  const [draft, setDraft] = useState("");
  const [composing, setComposing] = useState(false);
  /** The comment being answered: shown read-only above the input, quoted when sending. */
  const [replyTo, setReplyTo] = useState<Comment | null>(null);
  const formRef = useRef<HTMLTextAreaElement>(null);

  function compose() {
    setComposing(true);
    requestAnimationFrame(() => {
      const area = formRef.current;
      if (!area) return;
      area.focus();
      area.setSelectionRange(area.value.length, area.value.length);
    });
  }

  function reply(comment: Comment) {
    setReplyTo(comment);
    compose();
  }

  function newComment() {
    setReplyTo(null);
    compose();
  }

  function added(comment: Comment) {
    const next = [...(comments.status === "done" ? comments.comments : []), comment];
    setCachedComments(item.id, next);
    setComments({ status: "done", comments: next });
    setDraft("");
    setReplyTo(null);
    setComposing(false);
  }

  return (
    <Tabs.Root value={tab} onValueChange={(value) => selectTab(value as typeof tab)}>
      <div className={styles.detailHead}>
        {item.author && <AuthorAvatar author={item.author} kind={item.kind} />}
        <Tabs.List className={styles.detailTabs}>
          <Tabs.Tab value="body" className={styles.detailTab}>
            Beschreibung
          </Tabs.Tab>
          <Tabs.Tab value="comments" className={styles.detailTab}>
            Kommentare
            {count !== null && <span className={styles.detailCount}>{count}</span>}
          </Tabs.Tab>
          {item.kind === "pr" && (
            <Tabs.Tab value="files" className={styles.detailTab}>
              Änderungen
              {fileCount !== null && <span className={styles.detailCount}>{fileCount}</span>}
            </Tabs.Tab>
          )}
          {item.kind === "pr" && item.checkRuns.length > 0 && (
            <Tabs.Tab value="pipeline" className={styles.detailTab}>
              Pipeline
              {item.checks && <span className={`${styles.checksDot} ${styles[`checks_${item.checks}`]} ${styles.tabDot}`} aria-hidden />}
            </Tabs.Tab>
          )}
          <Tabs.Indicator className={styles.detailIndicator} />
        </Tabs.List>
        {item.kind === "issue" && item.state === "OPEN" && <CloseButton item={item} />}
        {allowMerge && item.kind === "pr" && item.state === "OPEN" && (
          <span className={styles.headActions}>
            <CloseButton item={item} />
            <MergeButton item={item} />
          </span>
        )}
      </div>

      <Tabs.Panel value="body" className={styles.detailPanel}>
        {item.bodyHtml ? (
          <MarkdownBox html={item.bodyHtml} markdown={item.body} />
        ) : (
          <p className={styles.noBody}>Keine Beschreibung.</p>
        )}
      </Tabs.Panel>

      {item.kind === "pr" && (
        <Tabs.Panel value="files" className={styles.detailPanel}>
          <PrDiff item={item} onCount={setFileCount} />
        </Tabs.Panel>
      )}

      {item.kind === "pr" && item.checkRuns.length > 0 && (
        <Tabs.Panel value="pipeline" className={styles.detailPanel}>
          <PipelinePanel item={item} />
        </Tabs.Panel>
      )}

      <Tabs.Panel value="comments" className={styles.detailPanel}>
        {comments.status === "loading" && <CommentsSkeleton />}
        {comments.status === "error" && (
          <p className={styles.noBody}>
            Kommentare konnten nicht geladen werden: {comments.message}{" "}
            <button type="button" className={buttonClass({ variant: "ghost" })} onClick={() => forgetComments(item.id)}>
              Erneut versuchen
            </button>
          </p>
        )}
        {comments.status === "done" && (
          <>
            {comments.comments.length === 0 ? (
              <EmptyState compact icon="inbox" title="Noch keine Kommentare" />
            ) : (
              <ol className={styles.comments}>
                {comments.comments.map((c) => (
                  <CommentEntry key={c.id} comment={c} onReply={reply} />
                ))}
              </ol>
            )}
            <button type="button" className={`${buttonClass({ size: "md" })} ${styles.composeButton}`} onClick={newComment}>
              Kommentar schreiben
            </button>
            {composing &&
              createPortal(
                <CommentComposer
                  item={item}
                  replyTo={replyTo}
                  value={draft}
                  onChange={setDraft}
                  onAdded={added}
                  onClose={() => setComposing(false)}
                  textareaRef={formRef}
                />,
                document.body,
              )}
          </>
        )}
      </Tabs.Panel>
    </Tabs.Root>
  );
}

const ACTION: Record<NonNullable<Comment["reviewState"]>, string> = {
  APPROVED: "hat freigegeben",
  CHANGES_REQUESTED: "hat Änderungen angefragt",
  COMMENTED: "hat ein Review abgegeben",
  DISMISSED: "Review verworfen",
  PENDING: "Review ausstehend",
};

const dateFormat = new Intl.DateTimeFormat("de", { day: "numeric", month: "short", year: "numeric" });

function CommentEntry({ comment: c, onReply }: { comment: Comment; onReply: (comment: Comment) => void }) {
  const action = c.kind === "review" && c.reviewState ? ACTION[c.reviewState] : "hat kommentiert";
  const accent =
    c.reviewState === "APPROVED" ? styles.reviewApproved : c.reviewState === "CHANGES_REQUESTED" ? styles.reviewChanges : "";

  return (
    <li className={styles.comment}>
      <Avatar.Root className={styles.commentAvatar}>
        {c.avatarUrl && <Avatar.Image src={c.avatarUrl} alt="" width={28} height={28} />}
        <Avatar.Fallback className={styles.avatarFallback}>{c.author.slice(0, 1).toUpperCase()}</Avatar.Fallback>
      </Avatar.Root>
      <div className={styles.commentMain}>
        <div className={styles.commentHead}>
          {c.authorUrl ? (
            <a href={c.authorUrl} target="_blank" rel="noreferrer" className={styles.commentAuthor}>
              {c.author}
            </a>
          ) : (
            <span className={styles.commentAuthor}>{c.author}</span>
          )}
          <span className={accent}>{action}</span>
          {c.createdAt && (
            <a href={c.url} target="_blank" rel="noreferrer" className={styles.commentDate}>
              {dateFormat.format(new Date(c.createdAt))}
            </a>
          )}
          {c.body.trim() && (
            <button type="button" className={`${buttonClass({ variant: "ghost" })} ${styles.replyButton}`} onClick={() => onReply(c)}>
              Antworten
            </button>
          )}
        </div>
        {c.bodyHtml && <MarkdownBox html={c.bodyHtml} markdown={c.body} />}
        {c.codeComments.map((cc) => (
          <div key={cc.id} className={styles.codeComment}>
            {cc.path && (
              <a href={cc.url} target="_blank" rel="noreferrer" className={styles.codeCommentPath}>
                {cc.path}
              </a>
            )}
            <div className={styles.markdown} dangerouslySetInnerHTML={{ __html: cc.bodyHtml }} />
            <CopyButton text={cc.body} />
          </div>
        ))}
      </div>
    </li>
  );
}

const COMMENT_BODIES = [["92%", "74%"], ["86%", "90%", "48%"], ["64%"]];

/** Comments while they load: avatar, "author · action · date" and the text, like CommentEntry. */
function CommentsSkeleton() {
  return (
    <ol className={styles.comments} aria-busy="true" aria-label="Kommentare laden">
      {COMMENT_BODIES.map((lines, i) => (
        <li key={i} className={styles.comment}>
          <Bone width={28} circle />
          <div className={styles.commentMain}>
            <div className={`${styles.commentHead} ${styles.skeletonCommentHead}`}>
              <Bone width={84} height={11} />
              <Bone width={92} height={11} />
              <Bone width={64} height={11} />
            </div>
            <div className={styles.skeletonText}>
              {lines.map((width, j) => (
                <Bone key={j} width={width} height={10} />
              ))}
            </div>
          </div>
        </li>
      ))}
    </ol>
  );
}

function quoteReply(comment: Comment) {
  const quote = comment.body
    .replace(/<!--[\s\S]*?-->/g, "")
    .trim()
    .split(/\r?\n/)
    .map((line) => (line ? `> ${line}` : ">"))
    .join("\n");
  return `${quote}\n\n@${comment.author}`;
}

/** Docked at the bottom of the screen, above everything, until sent or closed. */
function CommentComposer({
  item,
  replyTo,
  value,
  onChange,
  onAdded,
  onClose,
  textareaRef,
}: {
  item: Item;
  replyTo: Comment | null;
  value: string;
  onChange: (value: string) => void;
  onAdded: (comment: Comment) => void;
  onClose: () => void;
  textareaRef: React.RefObject<HTMLTextAreaElement | null>;
}) {
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const formRef = useRef<HTMLFormElement>(null);

  useEffect(() => {
    const form = formRef.current;
    if (!form) return;
    const observer = new ResizeObserver(() => {
      document.body.style.paddingBottom = `${form.offsetHeight}px`;
    });
    observer.observe(form);
    return () => {
      observer.disconnect();
      document.body.style.paddingBottom = "";
    };
  }, []);

  async function submit() {
    if (!value.trim() || sending) return;
    setSending(true);
    setError(null);
    const result = await postComment(item.id, replyTo ? `${quoteReply(replyTo)}\n\n${value.trim()}` : value);
    setSending(false);
    if ("error" in result) setError(result.error);
    else onAdded(result.comment);
  }

  return (
    <form
      ref={formRef}
      className={styles.composer}
      role="dialog"
      aria-label={`Kommentar zu ${item.title}`}
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <div className={styles.composerInner}>
        <div className={styles.composerHead}>
          <span className={styles.composerTitle}>
            {replyTo ? "Antwort an" : "Kommentar zu"} <strong>{replyTo ? replyTo.author : item.title}</strong>
          </span>
          <button type="button" className={styles.composerClose} onClick={onClose} aria-label="Schließen" title="Schließen (Esc)">
            <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
              <path d="M4 4l8 8M12 4l-8 8" />
            </svg>
          </button>
        </div>
        {replyTo && (
          <div className={styles.replyPreview}>
            <div className={`${styles.markdown} ${styles.replyPreviewBody}`} dangerouslySetInnerHTML={{ __html: replyTo.bodyHtml }} />
          </div>
        )}
        <textarea
          ref={textareaRef}
          className={styles.commentInput}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
              event.preventDefault();
              submit();
            } else if (event.key === "Escape") {
              onClose();
            }
          }}
          placeholder={replyTo ? "Antwort schreiben (Markdown)…" : "Kommentar schreiben (Markdown)…"}
          rows={replyTo ? 3 : 5}
          disabled={sending}
          aria-label="Kommentar"
        />
        {error && <p className={styles.commentError}>{error}</p>}
        <div className={styles.commentFormActions}>
          <span className={styles.commentHint}>Strg + Enter zum Senden · Esc schließt, der Entwurf bleibt</span>
          <button type="submit" className={styles.commentSubmit} disabled={!value.trim() || sending}>
            {sending ? "Sende…" : "Senden"}
          </button>
        </div>
      </div>
    </form>
  );
}

function MarkdownBox({ html, markdown }: { html: string; markdown: string }) {
  return (
    <div className={styles.markdownBox}>
      <div className={styles.markdown} dangerouslySetInnerHTML={{ __html: html }} />
      <CopyButton text={markdown} />
    </div>
  );
}

function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);

  const label = copied ? "Kopiert" : "Markdown kopieren";

  return (
    <button
      type="button"
      className={`${styles.copy} ${copied ? styles.copied : ""}`}
      aria-label={label}
      title={label}
      onClick={() => copyText(text).then(setCopied)}
    >
      <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
        {copied ? (
          <path d="M3.5 8.5l3 3 6-7" />
        ) : (
          <>
            <rect x="5.25" y="5.25" width="8.5" height="8.5" rx="1.5" />
            <path d="M10.75 5.25V3.75a1.5 1.5 0 0 0-1.5-1.5h-5.5a1.5 1.5 0 0 0-1.5 1.5v5.5a1.5 1.5 0 0 0 1.5 1.5h1.5" />
          </>
        )}
      </svg>
    </button>
  );
}

/** Clipboard API with a fallback for contexts where it is not permitted. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  }
}

/** Who opened the issue or PR, left of the tabs; links to their GitHub profile. */
function AuthorAvatar({ author, kind }: { author: ItemAuthor; kind: Item["kind"] }) {
  const label = `${kind === "pr" ? "Pull Request" : "Issue"} erstellt von @${author.login}`;
  const avatar = (
    <Avatar.Root className={styles.authorAvatar}>
      {author.avatarUrl && <Avatar.Image src={author.avatarUrl} alt="" width={22} height={22} />}
      <Avatar.Fallback>{author.login.slice(0, 1).toUpperCase()}</Avatar.Fallback>
    </Avatar.Root>
  );
  // Own flex item: the header aligns its children to the bottom (the tab underline).
  return (
    <span className={styles.authorSlot}>
    <Tip content={label}>
      {author.url ? (
        <a href={author.url} target="_blank" rel="noreferrer" className={styles.authorLink} aria-label={label}>
          {avatar}
        </a>
      ) : (
        <span className={styles.authorLink} aria-label={label}>
          {avatar}
        </span>
      )}
    </Tip>
    </span>
  );
}
