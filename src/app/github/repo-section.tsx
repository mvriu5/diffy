import { isScrolling } from "@/lib/scroll-idle";
import { useViewport, VIRTUALIZE_AT } from "@/components/use-viewport";
import { Chip, chipClass } from "@/components/ui";
import { useRouter } from "@/lib/navigation";
import { Toast } from "@base-ui/react/toast";
import type { ToastData } from "@/components/toaster";
import {
  createContext,
  memo,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { Avatar } from "@base-ui/react/avatar";
import { Collapsible } from "@base-ui/react/collapsible";
import { Tooltip } from "@base-ui/react/tooltip";
import type {
  ChangeRequest,
  CheckRun,
  CheckState,
  Group,
  Item,
  RepoGroup,
  Reviewer,
} from "@/lib/github";
import { toPlainText } from "@/lib/plain-text";
import { ConflictDetails } from "./conflict-details";
import { ItemDetails } from "./item-details";
import { ListContext, useList, type ListFilter } from "./list-context";
import { useLiveStatus } from "./live";
import { CiProgress } from "./ci-progress";
import { BlockedByMenu } from "./blocked-by-editor";
import { prefetchItem } from "./prefetch";
import { setPrDraft } from "./actions";
import { StatusMenu } from "./project-status";
import styles from "./github.module.css";

const LEAVE_MS = 280;
/** Ids already shown once; a row with an unseen id after the first render is "new". */
const seenIds = new Set<string>();
let listMountedAt = 0;

function claimIsNew(id: string) {
  const fresh = listMountedAt > 0 && Date.now() - listMountedAt > 1500 && !seenIds.has(id);
  seenIds.add(id);
  return fresh;
}

/** What a live change looks like; a new value briefly highlights the row. */
function liveSignature(item: Item) {
  return [item.checks, item.reviewDecision, item.hasConflicts, item.changesRequestedBy.join(",")].join("|");
}

/** Hover or selection this long before the item's tabs are loaded in the background. */
const PREFETCH_DELAY_MS = 250;

/**
 * Shared list state plus keyboard control:
 * W / S move the selection, Enter expands or collapses it, O opens it on GitHub.
 */
export function ExpandProvider({ children, rowCount }: { children: ReactNode; rowCount: number }) {
  const [open, setOpen] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const [leaving, setLeaving] = useState<ReadonlySet<string>>(new Set());
  const [filter, setFilter] = useState<ListFilter>("all");
  // Fade out first, then drop the row.
  const hide = useCallback((id: string) => {
    setLeaving((prev) => new Set(prev).add(id));
    setTimeout(() => {
      setHidden((prev) => new Set(prev).add(id));
      setLeaving((prev) => {
        const next = new Set(prev);
        next.delete(id);
        return next;
      });
    }, LEAVE_MS);
  }, []);
  const show = useCallback((id: string) => {
    const without = (prev: ReadonlySet<string>) => {
      const next = new Set(prev);
      next.delete(id);
      return next;
    };
    // After the fade-out timer, in case the undo came very quickly.
    setTimeout(() => {
      setHidden(without);
      setLeaving(without);
    }, LEAVE_MS + 10);
  }, []);

  // Rows rendered after this moment are new arrivals (reload, live) and slide in.
  useEffect(() => {
    listMountedAt = Date.now();
  }, []);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest("input, textarea, select, [contenteditable='true']"))
        return;
      // No list shortcuts while a dialog (e.g. merge confirmation) is open.
      if (
        target?.closest(
          "[role='dialog'], [role='alertdialog'], [role='menu']",
        ) ||
        document.querySelector("[role='dialog'][data-open], [role='menu']")
      )
        return;

      const key = event.key.toLowerCase();
      if (key !== "w" && key !== "s" && key !== "o" && key !== "enter") return;

      const rows = [
        ...document.querySelectorAll<HTMLElement>("[data-row-key]"),
      ].filter((el) => el.getClientRects().length > 0);
      if (rows.length === 0) return;
      const index = rows.findIndex((el) => el.dataset.rowKey === selected);

      if (key === "w" || key === "s") {
        event.preventDefault();
        const next =
          index === -1
            ? key === "s"
              ? 0
              : rows.length - 1
            : Math.min(
                rows.length - 1,
                Math.max(0, index + (key === "s" ? 1 : -1)),
              );
        setSelected(rows[next].dataset.rowKey!);
        // Keep the selection centred; jump instead of easing while the key is held down.
        rows[next].scrollIntoView({
          block: "center",
          behavior: event.repeat ? "auto" : "smooth",
        });
        return;
      }

      if (index === -1) return;
      const row = rows[index];
      if (key === "enter") {
        // Let focused buttons and links handle Enter themselves.
        if (target?.closest("button, a")) return;
        event.preventDefault();
        setOpen(open === row.dataset.rowKey ? null : row.dataset.rowKey!);
      } else if (key === "o" && row.dataset.url) {
        event.preventDefault();
        window.open(row.dataset.url, "_blank", "noopener,noreferrer");
      }
    }

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, selected]);

  return (
    <ListContext.Provider
      value={{ virtualize: rowCount >= VIRTUALIZE_AT, filter, setFilter, open, setOpen, selected, setSelected, hidden, leaving, hide, show }}
    >
      <DraftNotifyProvider>{children}</DraftNotifyProvider>
    </ListContext.Provider>
  );
}

export function RepoSection({ repo }: { repo: RepoGroup }) {
  const { filter, hidden } = useList();
  if (filter === "reviews") return null;

  let rows: ReactNode;
  if (filter === "issues") {
    const issues = repo.groups.filter((g) => g.primary.kind === "issue" && !hidden.has(g.primary.id));
    if (issues.length === 0) return null;
    rows = issues.map((g) => (
      <li key={g.primary.id} className={styles.group}>
        <ItemRow item={g.primary} expandKey={g.primary.id} />
      </li>
    ));
  } else if (filter === "prs") {
    // Flat list: a PR linked to several issues appears once.
    const prs = new Map<string, Item>();
    for (const item of repo.groups.flatMap((g) => [g.primary, ...g.linked])) {
      if (item.kind === "pr" && !hidden.has(item.id)) prs.set(item.id, item);
    }
    if (prs.size === 0) return null;
    const [deps, rest] = splitDependencies([...prs.values()]);
    rows = [
      ...rest.map((item) => (
        <li key={item.id} className={styles.group}>
          <ItemRow item={item} expandKey={`pr/${item.id}`} />
        </li>
      )),
      deps.length > 0 && <DependencyGroup key="deps" items={deps} keyPrefix={`pr-deps/${repo.name}`} />,
    ];
  } else {
    // Bot PRs without a linked issue are bundled at the end of the repository.
    const [deps] = splitDependencies(repo.groups.filter((g) => g.linked.length === 0).map((g) => g.primary));
    const depIds = new Set(deps.map((d) => d.id));
    rows = [
      ...repo.groups
        .filter((g) => !depIds.has(g.primary.id))
        .map((group) => <GroupRow key={group.primary.id} group={group} />),
      deps.length > 0 && <DependencyGroup key="deps" items={deps} keyPrefix={`deps/${repo.name}`} />,
    ];
  }

  return (
    <Collapsible.Root defaultOpen className={styles.repo}>
      <Collapsible.Trigger className={styles.repoTrigger}>
        <Chevron />
        <span className={styles.repoName}>{repo.name}</span>
        <span className={styles.repoCounts}>
          {repo.issueCount > 0 && (
            <span>
              {repo.issueCount} {repo.issueCount === 1 ? "Issue" : "Issues"}
            </span>
          )}
          {repo.prCount > 0 && (
            <span>
              {repo.prCount} {repo.prCount === 1 ? "PR" : "PRs"}
            </span>
          )}
        </span>
      </Collapsible.Trigger>
      <Collapsible.Panel className={styles.panel}>
        <Tooltip.Provider delay={150}>
          <ul className={styles.groups}>{rows}</ul>
        </Tooltip.Provider>
      </Collapsible.Panel>
    </Collapsible.Root>
  );
}

/** PRs waiting for the user's review, across all repositories. */
export function ReviewSection({ items: all }: { items: Item[] }) {
  const { hidden, filter } = useList();
  const items = all.filter((i) => !hidden.has(i.id));
  if (items.length === 0 || (filter !== "all" && filter !== "reviews")) return null;
  const [reviewDeps, reviewRest] = splitDependencies(items);
  return (
    <Collapsible.Root defaultOpen className={styles.repo}>
      <Collapsible.Trigger className={styles.repoTrigger}>
        <Chevron />
        <span className={styles.repoName}>Review angefragt</span>
        <span className={styles.repoCounts}>
          <span>
            {items.length} {items.length === 1 ? "PR" : "PRs"}
          </span>
        </span>
      </Collapsible.Trigger>
      <Collapsible.Panel className={styles.panel}>
        <Tooltip.Provider delay={150}>
          <ul className={styles.groups}>
            {reviewRest.map((item) => (
              <li key={item.id} className={styles.group}>
                <ItemRow
                  item={item}
                  expandKey={`review/${item.id}`}
                  showRepo
                  allowMerge={false}
                  showStatus={false}
                />
              </li>
            ))}
            {reviewDeps.length > 0 && <DependencyGroup items={reviewDeps} keyPrefix="review-deps" review />}
          </ul>
        </Tooltip.Provider>
      </Collapsible.Panel>
    </Collapsible.Root>
  );
}

/** Below this many bot PRs they stay ordinary rows. */
const DEPENDENCY_GROUP_MIN = 2;

/** Dependency-bot PRs (Dependabot, Renovate) apart from the rest, if there are enough to bundle. */
function splitDependencies(items: Item[]): [Item[], Item[]] {
  const deps = items.filter((i) => i.isDependency);
  if (deps.length < DEPENDENCY_GROUP_MIN) return [[], items];
  return [deps, items.filter((i) => !i.isDependency)];
}

/** One collapsed row "Dependency Updates" holding all bot PRs; each opens like a normal row. */
function DependencyGroup({
  items: all,
  keyPrefix,
  review = false,
}: {
  items: Item[];
  keyPrefix: string;
  review?: boolean;
}) {
  const { hidden } = useList();
  const [open, setOpen] = useState(false);
  // Rows present when the group appears count as seen, so opening it plays no "new" animation.
  const [isNew] = useState(() => all.map((i) => claimIsNew(i.id)).some(Boolean));
  const items = all.filter((i) => !hidden.has(i.id));
  if (items.length === 0) return null;
  const failing = items.filter((i) => i.checks === "failure").length;
  const pending = items.filter((i) => i.checks === "pending").length;
  const conflicts = items.filter((i) => i.hasConflicts).length;
  return (
    <li className={styles.group}>
      <Collapsible.Root open={open} onOpenChange={setOpen} className={`${open ? styles.itemRootWithLinked : ""} ${isNew ? styles.rowNew : ""}`}>
        <Collapsible.Trigger className={`${styles.item} ${styles.depTrigger}`}>
          <PackageIcon />
          <span className={styles.itemTitleWrap}>
            <span className={styles.depTitle}>Dependency Updates</span>
          </span>
          <span className={styles.itemMeta}>
            {conflicts > 0 && <span className={styles.depConflicts}>{conflicts} mit Konflikt</span>}
            {failing > 0 && <span className={styles.depFailing}>{failing} fehlgeschlagen</span>}
            {pending > 0 && <span>{pending} laufen</span>}
            <span>{items.length} PRs</span>
            <span className={styles.depChevron}>
              <Chevron />
            </span>
          </span>
        </Collapsible.Trigger>
        <Collapsible.Panel className={styles.panel}>
          <ul className={styles.linked}>
            {items.map((item) => (
              <li key={item.id} className={styles.linkedItem}>
                <ItemRow
                  item={item}
                  expandKey={`${keyPrefix}/${item.id}`}
                  nested
                  showRepo={review}
                  allowMerge={!review}
                  showStatus={!review}
                />
              </li>
            ))}
          </ul>
        </Collapsible.Panel>
      </Collapsible.Root>
    </li>
  );
}

function GroupRow({ group }: { group: Group }) {
  const { hidden } = useList();
  if (hidden.has(group.primary.id)) return null;
  return (
    <li className={styles.group}>
      <ItemRow
        item={group.primary}
        expandKey={group.primary.id}
        hasLinked={group.linked.length > 0}
        fallbackProjectId={
          group.linked.find((i) => i.project)?.project?.projectId ?? null
        }
      />
      {group.linked.length > 0 && (
        <ul className={styles.linked}>
          {group.linked.map((item) => (
            <li key={item.id} className={styles.linkedItem}>
              <ItemRow
                item={item}
                expandKey={`${group.primary.id}/${item.id}`}
                nested
                parent={group.primary}
                fallbackProjectId={group.primary.project?.projectId ?? null}
              />
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

function ItemRow(props: Omit<Parameters<typeof ItemContent>[0], "live">) {
  const live = useLiveStatus(props.item.id);
  return <ItemContent {...props} live={live} />;
}

const ItemContent = memo(function ItemContent({
  live,
  item: baseItem,
  expandKey,
  nested = false,
  hasLinked = false,
  showRepo = false,
  allowMerge = true,
  showStatus = true,
  fallbackProjectId = null,
  parent = null,
}: {
  live: ReturnType<typeof useLiveStatus>;
  item: Item;
  /** Unique per row: the same PR can appear under several issues. */
  expandKey: string;
  nested?: boolean;
  hasLinked?: boolean;
  /** Prefix the title with the repository (for cross-repo lists). */
  showRepo?: boolean;
  /** Offer merging in the expanded view (not for PRs the user only reviews). */
  allowMerge?: boolean;
  /** Show and edit the project status (not for PRs the user only reviews). */
  showStatus?: boolean;
  /** Board for an item that is on none yet: its linked issue's/PR's. */
  fallbackProjectId?: string | null;
  /** Row this one is nested under (for the shared status chip). */
  parent?: Item | null;
}) {
  const { open, setOpen, selected, setSelected, hidden, leaving, virtualize } = useList();
  const merged = live ? { ...baseItem, ...live } : baseItem;
  const draftToggle = useDraftToggle(merged);
  const item = draftToggle.isDraft === merged.isDraft ? merged : { ...merged, isDraft: draftToggle.isDraft };
  // Own open PRs switch between draft and ready for review right in the row.
  const canToggleDraft = item.kind === "pr" && item.state === "OPEN" && allowMerge;
  const [isNew] = useState(() => claimIsNew(baseItem.id));
  const signature = liveSignature(item);
  const [firstSignature] = useState(signature);
  const rootClass = nested
    ? styles.itemRootNested
    : hasLinked
      ? styles.itemRootWithLinked
      : undefined;
  const isSelected = selected === expandKey;
  const hoverTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  // Selecting with W/S warms the caches too, after a short pause so fast scrolling stays cheap.
  useEffect(() => {
    if (!isSelected) return;
    const timer = setTimeout(() => prefetchItem(baseItem), PREFETCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [isSelected, baseItem]);
  useEffect(() => () => clearTimeout(hoverTimer.current), []);
  const row = useViewport<HTMLDivElement>(40, virtualize);
  if (hidden.has(item.id)) return null;
  if (!row.visible && !isSelected && open !== expandKey && !leaving.has(item.id)) {
    return (
      <div className={rootClass}>
        <div ref={row.ref} data-row-key={expandKey} data-url={item.url} style={{ height: row.height }} />
      </div>
    );
  }
  const firstFailure = item.checkRuns.find(
    (r) => r.state === "failure" && r.url,
  );

  return (
    <Collapsible.Root
      className={`${rootClass ?? ""} ${isNew ? styles.rowNew : ""} ${leaving.has(item.id) ? styles.rowLeaving : ""}`}
      open={open === expandKey}
      onOpenChange={(isOpen) => {
        setOpen(isOpen ? expandKey : null);
        setSelected(expandKey);
      }}
    >
      <div
        className={`${styles.item} ${nested ? styles.itemNested : ""}`}
        ref={row.ref}
        data-row-key={expandKey}
        data-url={item.url}
        data-selected={isSelected || undefined}
        onMouseDown={() => setSelected(expandKey)}
        onMouseEnter={() => {
          clearTimeout(hoverTimer.current);
          hoverTimer.current = setTimeout(() => {
            if (!isScrolling()) prefetchItem(baseItem);
          }, PREFETCH_DELAY_MS);
        }}
        onMouseLeave={() => clearTimeout(hoverTimer.current)}
        onClick={(event) => {
          // Only the title opens GitHub; anywhere else on the row (except links, buttons
          // and icons with their own action) expands or collapses it.
          const target = event.target as Element;
          // Popovers opened from the row are portaled elsewhere but still bubble here.
          if (!event.currentTarget.contains(target)) return;
          if (target.closest("a, button, input, textarea")) return;
          if (window.getSelection()?.toString()) return;
          setOpen(open === expandKey ? null : expandKey);
        }}
      >
        {signature !== firstSignature && <span key={signature} className={styles.rowFlash} aria-hidden />}
        {nested && <span className={styles.connector} aria-hidden />}
        {canToggleDraft ? (
          <Hint label={item.isDraft ? "Entwurf · klicken für „Bereit für Review“" : "Bereit für Review · klicken für „Entwurf“"}>
            <button
              type="button"
              className={styles.draftToggle}
              onClick={draftToggle.toggle}
              disabled={draftToggle.busy}
              aria-pressed={item.isDraft}
              aria-label={item.isDraft ? "Als bereit für Review markieren" : "In Entwurf umwandeln"}
            >
              <StateIcon item={item} />
            </button>
          </Hint>
        ) : (
          <StateIcon item={item} />
        )}
        {item.isDependency && (
          <Hint label="Dependency-Update">
            <PackageIcon />
          </Hint>
        )}
        <span className={styles.itemTitleWrap}>
          <a
            href={item.url}
            target="_blank"
            rel="noreferrer"
            className={styles.itemTitle}
          >
            {showRepo && <span className={styles.itemRepo}>{item.repo}</span>}
            <span className={styles.itemNumber}>#{item.number}</span>
            {item.title}
          </a>
        </span>
        {/* Fixed columns (tags · status · hints · CI · chevron) so icons line up across rows. */}
        <span className={styles.itemMeta}>
          <span className={styles.colTags}>
            {item.isDraft &&
              (canToggleDraft ? (
                <button
                  type="button"
                  className={`${chipClass()} ${styles.draftChip}`}
                  onClick={draftToggle.toggle}
                  disabled={draftToggle.busy}
                  title="Als bereit für Review markieren"
                >
                  Entwurf
                </button>
              ) : (
                <Chip>Entwurf</Chip>
              ))}
            {item.reviewDecision === "APPROVED" && (
              <Chip dot="var(--open)">Freigegeben</Chip>
            )}
            {nested && !item.assigned && <Chip>nicht zugewiesen</Chip>}
          </span>
          <span className={styles.colReviewers}>
            {item.reviewers.length > 0 && <Reviewers reviewers={item.reviewers} />}
          </span>
          <span className={styles.colStatus}>
            {showStatus && (
              <StatusMenu
                item={item}
                fallbackProjectId={fallbackProjectId}
                parent={parent}
              />
            )}
          </span>
          <span className={styles.colHints}>
            {item.kind === "issue" && item.state === "OPEN" ? (
              <BlockedByMenu item={item} icon={<BlockedIcon />} summary={<BlockedList item={item} />} />
            ) : (
              item.blockedBy.length > 0 && (
                <Hint label="Blockiert" content={<BlockedList item={item} />}>
                  <BlockedIcon />
                </Hint>
              )
            )}
            {item.changesRequestedBy.length > 0 && (
              <Hint
                label="Änderungen angefragt"
                content={
                  openRequests(item).length > 0 ? (
                    <ChangeRequestList reviews={openRequests(item)} />
                  ) : undefined
                }
              >
                <WarningIcon className={styles.warnDanger} />
              </Hint>
            )}
            {item.hasConflicts && (
              <Hint
                label="Merge-Konflikt"
                content={<ConflictDetails item={item} />}
              >
                <WarningIcon className={styles.warnPending} />
              </Hint>
            )}
          </span>
          <span className={styles.checks}>
            {item.checks && (
              <Hint
                label={CHECK_LABELS[item.checks]}
                content={
                  <CheckList state={item.checks} runs={item.checkRuns} />
                }
              >
                {firstFailure ? (
                  <a
                    href={firstFailure.url!}
                    target="_blank"
                    rel="noreferrer"
                    className={`${styles.checksDot} ${styles[`checks_${item.checks}`]}`}
                    aria-label={`Log von „${firstFailure.name}“ öffnen`}
                  />
                ) : item.checks === "pending" ? (
                  <CiProgress item={item} />
                ) : (
                  <span
                    className={`${styles.checksDot} ${styles[`checks_${item.checks}`]}`}
                  />
                )}
              </Hint>
            )}
          </span>
          <Collapsible.Trigger
            className={styles.expand}
            aria-label="Inhalt anzeigen"
          >
            <Chevron />
          </Collapsible.Trigger>
        </span>
      </div>
      <Collapsible.Panel className={styles.panel}>
        <div className={styles.itemBody}>
          <ItemDetails item={item} allowMerge={allowMerge} />
        </div>
      </Collapsible.Panel>
    </Collapsible.Root>
  );
});

type DraftNotify = (item: Item, result: { isDraft: boolean } | { error: string }) => void;

/**
 * Toasts and the reload after a draft switch. Kept out of the rows: the toast manager
 * re-renders on every toast, its value here stays the same.
 */
const DraftNotifyContext = createContext<DraftNotify>(() => {});

function DraftNotifyProvider({ children }: { children: ReactNode }) {
  const router = useRouter();
  const toasts = Toast.useToastManager();
  const latest = useRef({ router, toasts });
  useEffect(() => {
    latest.current = { router, toasts };
  });
  const notify = useCallback<DraftNotify>((item, result) => {
    const { router, toasts } = latest.current;
    if ("error" in result) {
      toasts.add({
        title: `Pull Request #${item.number} nicht geändert`,
        description: result.error,
        data: { tone: "failure", url: item.url } satisfies ToastData,
      });
      return;
    }
    toasts.add({
      timeout: 4000,
      title: result.isDraft ? `#${item.number} ist jetzt ein Entwurf` : `#${item.number} ist bereit für Review`,
      description: item.title,
      data: { tone: "success", url: item.url } satisfies ToastData,
    });
    void router.refresh();
  }, []);
  return <DraftNotifyContext.Provider value={notify}>{children}</DraftNotifyContext.Provider>;
}

/**
 * Draft ⇄ ready for review for one PR. The new state shows at once and holds until
 * the overview or the live poll reports a different value than before the click.
 */
function useDraftToggle(item: Item) {
  const notify = useContext(DraftNotifyContext);
  const [override, setOverride] = useState<{ value: boolean; from: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const isDraft = override && override.from === item.isDraft ? override.value : item.isDraft;

  async function toggle() {
    if (busy) return;
    const next = !isDraft;
    setBusy(true);
    setOverride({ value: next, from: item.isDraft });
    const result = await setPrDraft(item.id, next);
    setBusy(false);
    setOverride("error" in result ? null : { value: result.isDraft, from: item.isDraft });
    notify(item, result);
  }

  return { isDraft, busy, toggle };
}

/** Change requests of reviewers who still request changes (not re-requested since). */
function openRequests(item: Item) {
  return item.changeRequests.filter((r) =>
    item.changesRequestedBy.includes(r.author),
  );
}

/** Icon with a tooltip. `label` names the icon for screen readers; `content` defaults to it. */
const REVIEWER_LABEL: Record<Reviewer["state"], string> = {
  approved: "hat freigegeben",
  changes: "möchte Änderungen",
  commented: "hat kommentiert",
  pending: "Review ausstehend",
};

const MAX_AVATARS = 3;

/** Who reviews this PR and how: ring color per verdict, details in the tooltip. */
function Reviewers({ reviewers }: { reviewers: Reviewer[] }) {
  const shown = reviewers.slice(0, MAX_AVATARS);
  const more = reviewers.length - shown.length;
  return (
    <Hint
      label={reviewers.map((r) => `${r.login} ${REVIEWER_LABEL[r.state]}`).join(", ")}
      content={
        <ul className={styles.reviewerList}>
          {reviewers.map((r) => (
            <li key={r.login}>
              <span className={styles.reviewerDot} data-state={r.state} />
              <strong>{r.login}</strong> {REVIEWER_LABEL[r.state]}
            </li>
          ))}
        </ul>
      }
    >
      <span className={styles.reviewers}>
        {shown.map((r) => (
          <Avatar.Root key={r.login} className={styles.reviewer} data-state={r.state}>
            {r.avatarUrl && <Avatar.Image src={r.avatarUrl} alt="" width={16} height={16} />}
            <Avatar.Fallback>{r.login.slice(0, 1).toUpperCase()}</Avatar.Fallback>
          </Avatar.Root>
        ))}
        {more > 0 && <span className={styles.reviewerMore}>+{more}</span>}
      </span>
    </Hint>
  );
}

function Hint({
  label,
  content,
  children,
}: {
  label: string;
  content?: ReactNode;
  children: ReactElement;
}) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger
        render={<span />}
        className={styles.hintTrigger}
        aria-label={label}
      >
        {children}
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Positioner
          side="top"
          sideOffset={8}
          className={styles.tooltipPositioner}
        >
          <Tooltip.Popup className={styles.tooltip}>
            {content ?? label}
          </Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

const CHECK_LABELS: Record<CheckState, string> = {
  success: "Pipeline erfolgreich",
  failure: "Pipeline fehlgeschlagen",
  pending: "Pipeline läuft",
};

const RUN_ORDER: Record<CheckRun["state"], number> = {
  failure: 0,
  pending: 1,
  success: 2,
  skipped: 3,
};

function CheckList({ state, runs }: { state: CheckState; runs: CheckRun[] }) {
  const sorted = [...runs].sort(
    (a, b) =>
      RUN_ORDER[a.state] - RUN_ORDER[b.state] || a.name.localeCompare(b.name),
  );
  return (
    <>
      <div className={styles.tooltipTitle}>{CHECK_LABELS[state]}</div>
      <ul className={styles.tooltipList}>
        {sorted.map((run, i) => (
          <li
            key={`${run.name}-${i}`}
            className={run.state === "skipped" ? styles.runSkipped : undefined}
          >
            <span
              className={`${styles.checksDot} ${styles[`checks_${run.state}`]}`}
            />
            {run.url ? (
              <a
                href={run.url}
                target="_blank"
                rel="noreferrer"
                className={styles.runLink}
              >
                {run.name}
              </a>
            ) : (
              run.name
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

function ChangeRequestList({ reviews }: { reviews: ChangeRequest[] }) {
  return (
    <>
      <div className={styles.tooltipTitle}>Änderungen angefragt</div>
      <div className={styles.reviews}>
        {reviews.map((r) => (
          <div key={r.url} className={styles.review}>
            <div className={styles.reviewAuthor}>
              <Avatar.Root className={styles.avatar}>
                {r.avatarUrl && (
                  <Avatar.Image
                    src={r.avatarUrl}
                    alt=""
                    width={16}
                    height={16}
                  />
                )}
                <Avatar.Fallback className={styles.avatarFallback}>
                  {r.author.slice(0, 1).toUpperCase()}
                </Avatar.Fallback>
              </Avatar.Root>
              <span>{r.author}</span>
            </div>
            {r.body && (
              <p className={styles.reviewBody}>{toPlainText(r.body)}</p>
            )}
            {r.comments.map((c, i) => (
              <div key={i} className={styles.reviewComment}>
                {c.path && (
                  <span className={styles.tooltipMuted}>
                    {c.path.split("/").pop()}
                  </span>
                )}
                <p className={styles.reviewCommentBody}>
                  {toPlainText(c.body)}
                </p>
              </div>
            ))}
            {r.commentCount > r.comments.length && (
              <span className={styles.tooltipMuted}>
                +{r.commentCount - r.comments.length} weitere{" "}
                {r.commentCount - r.comments.length === 1
                  ? "Kommentar"
                  : "Kommentare"}
              </span>
            )}
            {!r.body && r.commentCount === 0 && (
              <span className={styles.tooltipMuted}>
                Keine Details angegeben
              </span>
            )}
          </div>
        ))}
      </div>
    </>
  );
}

function BlockedList({ item }: { item: Item }) {
  return (
    <>
      <div className={styles.tooltipTitle}>Blockiert durch</div>
      <ul className={styles.tooltipList}>
        {item.blockedBy.map((b) => (
          <li key={`${b.repo}#${b.number}`}>
            <span className={styles.tooltipMuted}>
              {b.repo === item.repo ? `#${b.number}` : `${b.repo}#${b.number}`}
            </span>
            {b.title}
          </li>
        ))}
      </ul>
    </>
  );
}

function StateIcon({ item }: { item: Item }) {
  const color =
    item.state !== "OPEN"
      ? "var(--closed)"
      : item.isDraft
        ? "var(--draft)"
        : "var(--open)";
  const label = item.kind === "issue" ? "Issue" : "Pull Request";

  return (
    <svg
      className={styles.icon}
      viewBox="0 0 16 16"
      width="16"
      height="16"
      fill="none"
      stroke={color}
      strokeWidth="1.5"
      role="img"
      aria-label={label}
    >
      {item.kind === "issue" ? (
        <>
          <circle cx="8" cy="8" r="6.25" />
          <circle cx="8" cy="8" r="1.25" fill={color} stroke="none" />
        </>
      ) : (
        <>
          <circle cx="4" cy="3.5" r="1.75" />
          <circle cx="4" cy="12.5" r="1.75" />
          <circle cx="12" cy="12.5" r="1.75" />
          <path
            d="M4 5.25v5.5M12 10.75V6.5a2 2 0 0 0-2-2H7.5M9 3l-1.5 1.5L9 6"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </>
      )}
    </svg>
  );
}

function Chevron() {
  return (
    <svg
      className={styles.chevron}
      viewBox="0 0 16 16"
      width="12"
      height="12"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      aria-hidden
    >
      <path d="M6 4l4 4-4 4" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

function WarningIcon({ className }: { className: string }) {
  return (
    <svg
      className={`${styles.warn} ${className}`}
      viewBox="0 0 16 16"
      width="14"
      height="14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d="M8 2.25 14.25 13.5H1.75L8 2.25Z" />
      <path d="M8 6.5v3" />
      <circle cx="8" cy="11.5" r="0.4" fill="currentColor" />
    </svg>
  );
}

function BlockedIcon() {
  return (
    <svg
      className={`${styles.warn} ${styles.warnDanger}`}
      viewBox="0 0 16 16"
      width="14"
      height="14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      aria-hidden
    >
      <circle cx="8" cy="8" r="6" />
      <path d="M3.75 12.25l8.5-8.5" />
    </svg>
  );
}

function PackageIcon() {
  return (
    <svg
      className={styles.packageIcon}
      viewBox="0 0 16 16"
      width="14"
      height="14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d="M8 1.75 13.75 4.75v6.5L8 14.25 2.25 11.25v-6.5L8 1.75Z" />
      <path d="M2.25 4.75 8 7.75l5.75-3M8 7.75v6.5" />
    </svg>
  );
}
