import { useEffect, useMemo, useRef, useState } from "react";
import { Combobox } from "@base-ui/react/combobox";
import type { IssueOption } from "@/lib/issue-links";
import { searchIssuesAction } from "./actions";
import { Check } from "./project-picker";
import styles from "./create-pr.module.css";

const SEARCH_DELAY_MS = 250;

/** Open issues per repository, the picker's first suggestions; kept while the page is open. */
const suggestions = new Map<string, Promise<IssueOption[]>>();

function suggestionsFor(repo: string) {
  let promise = suggestions.get(repo);
  if (!promise) {
    promise = searchIssuesAction(repo, "").then((r) => ("error" in r ? Promise.reject(new Error(r.error)) : r.issues));
    promise.catch(() => suggestions.delete(repo));
    suggestions.set(repo, promise);
  }
  return promise;
}

export function issueLabel(issue: IssueOption, repo: string | null) {
  return issue.repo === repo ? `#${issue.number}` : `${issue.repo}#${issue.number}`;
}

/**
 * Picks issues from any repository: shows the open issues of `repo` first, then
 * searches as you type (text, "#12", "owner/name#12" or an issue URL).
 */
export function IssuePicker({
  repo,
  value,
  onChange,
  excludeId,
  disabled,
  labelledBy,
  placeholder = "Issue suchen oder owner/repo#123…",
  openOnMount = false,
}: {
  /** Repository the issue belongs to: suggestions and short "#12" labels. */
  repo: string | null;
  value: IssueOption[];
  onChange: (value: IssueOption[]) => void;
  /** The issue itself, which cannot block itself. */
  excludeId?: string;
  disabled?: boolean;
  labelledBy: string;
  placeholder?: string;
  /** Show the suggestions right away (e.g. inside a popover opened for this). */
  openOnMount?: boolean;
}) {
  const [results, setResults] = useState<IssueOption[]>([]);
  const [status, setStatus] = useState<"idle" | "loading" | "error">("idle");
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const request = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);

  function run(text: string) {
    if (!repo) return;
    const id = ++request.current;
    clearTimeout(timer.current);
    setStatus("loading");
    const load = () =>
      (text.trim() ? searchIssuesAction(repo, text).then((r) => ("error" in r ? Promise.reject(new Error(r.error)) : r.issues)) : suggestionsFor(repo)).then(
        (issues) => {
          if (id !== request.current) return;
          setResults(issues);
          setStatus("idle");
        },
        (e: Error) => {
          if (id !== request.current) return;
          setError(e.message);
          setStatus("error");
        },
      );
    if (text.trim()) timer.current = setTimeout(load, SEARCH_DELAY_MS);
    else load();
  }

  useEffect(() => {
    if (openOnMount) run("");
    return () => clearTimeout(timer.current);
    // Once, when the picker appears.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Chosen issues stay known to the combobox even when the current results lack them.
  const items = useMemo(() => {
    const merged = results.filter((i) => i.id !== excludeId);
    for (const chosen of value) if (!merged.some((i) => i.id === chosen.id)) merged.push(chosen);
    return merged;
  }, [results, value, excludeId]);

  const empty =
    status === "loading"
      ? "Sucht…"
      : status === "error"
        ? (error ?? "Suche fehlgeschlagen.")
        : query.trim()
          ? "Kein offenes Issue gefunden."
          : "Keine offenen Issues in diesem Repository.";

  return (
    <Combobox.Root
      items={items}
      filteredItems={results.filter((i) => i.id !== excludeId)}
      multiple
      filter={null}
      defaultOpen={openOnMount}
      value={value}
      onValueChange={(next) => onChange(next as IssueOption[])}
      itemToStringLabel={(i: IssueOption) => `${issueLabel(i, repo)} ${i.title}`}
      isItemEqualToValue={(a: IssueOption, b: IssueOption) => a.id === b.id}
      onOpenChange={(open) => {
        if (open) run(query);
      }}
      onInputValueChange={(text, { reason }) => {
        setQuery(text);
        if (reason !== "item-press") run(text);
      }}
      disabled={disabled || !repo}
    >
      <Combobox.InputGroup className={styles.chipsGroup}>
        <Combobox.Chips className={styles.chips}>
          {value.map((issue) => (
            <Combobox.Chip key={issue.id} className={styles.chip} aria-label={`${issueLabel(issue, repo)} ${issue.title}`} title={issue.title}>
              {issueLabel(issue, repo)}
              <Combobox.ChipRemove className={styles.chipRemove} aria-label={`${issueLabel(issue, repo)} entfernen`}>
                <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
                  <path d="M4 4l8 8M12 4l-8 8" />
                </svg>
              </Combobox.ChipRemove>
            </Combobox.Chip>
          ))}
          <Combobox.Input className={styles.chipsInput} placeholder={value.length > 0 ? "" : placeholder} aria-labelledby={labelledBy} />
        </Combobox.Chips>
      </Combobox.InputGroup>
      <Combobox.Portal>
        <Combobox.Positioner className={styles.positioner} sideOffset={4} align="start">
          <Combobox.Popup className={`${styles.listPopup} ${styles.issueList}`}>
            <Combobox.Empty className={styles.empty}>{empty}</Combobox.Empty>
            <Combobox.List>
              {(issue: IssueOption) => (
                <Combobox.Item key={issue.id} value={issue} className={styles.option}>
                  <span className={styles.optionText}>
                    <span className={styles.issueNumber}>{issueLabel(issue, repo)}</span> {issue.title}
                  </span>
                  <Combobox.ItemIndicator className={styles.optionCheck}>
                    <Check />
                  </Combobox.ItemIndicator>
                </Combobox.Item>
              )}
            </Combobox.List>
          </Combobox.Popup>
        </Combobox.Positioner>
      </Combobox.Portal>
    </Combobox.Root>
  );
}
