"use client";

import { buttonClass, Tip } from "@/components/ui";
import { useState } from "react";
import { useRouter } from "next/navigation";
import { Dialog } from "@base-ui/react/dialog";
import { Input } from "@base-ui/react/input";
import { Radio } from "@base-ui/react/radio";
import { RadioGroup } from "@base-ui/react/radio-group";
import type { Item, MergeInfo, MergeMethod } from "@/lib/github";
import { mergeBlockedReason } from "@/lib/merge-rules";
import { loadMergeInfo, mergePr } from "./actions";
import { useList } from "./list-context";
import styles from "./merge.module.css";

const METHOD_LABELS: Record<MergeMethod, { title: string; hint: string }> = {
  MERGE: { title: "Merge-Commit erstellen", hint: "Alle Commits werden über einen Merge-Commit übernommen." },
  SQUASH: { title: "Squash and merge", hint: "Alle Commits werden zu einem Commit zusammengefasst." },
  REBASE: { title: "Rebase and merge", hint: "Die Commits werden einzeln auf den Ziel-Branch gesetzt." },
};

type LoadState = { status: "loading" } | { status: "error"; message: string } | { status: "ready"; info: MergeInfo };

export function MergeButton({ item }: { item: Item }) {
  const router = useRouter();
  const { hide } = useList();
  const [open, setOpen] = useState(false);
  const [load, setLoad] = useState<LoadState>({ status: "loading" });
  const [method, setMethod] = useState<MergeMethod>("MERGE");
  const [headline, setHeadline] = useState("");
  const [body, setBody] = useState("");
  const [merging, setMerging] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [merged, setMerged] = useState(false);

  // Quick check from the (live) list data; the dialog re-checks with fresh data from GitHub.
  const reason = mergeBlockedReason(item);

  function applyMethod(info: MergeInfo, next: MergeMethod) {
    setMethod(next);
    setHeadline(info.messages[next].headline);
    setBody(info.messages[next].body);
  }

  function onOpenChange(next: boolean) {
    if (merging) return;
    setOpen(next);
    if (!next) return;
    setError(null);
    setLoad({ status: "loading" });
    loadMergeInfo(item.id).then((result) => {
      if ("error" in result) {
        setLoad({ status: "error", message: result.error });
      } else {
        setLoad({ status: "ready", info: result.info });
        applyMethod(result.info, result.info.defaultMethod);
      }
    });
  }

  async function confirm(info: MergeInfo) {
    setMerging(true);
    setError(null);
    const result = await mergePr({ id: item.id, method, headline, body, expectedHeadOid: info.headRefOid });
    setMerging(false);
    if ("error" in result) {
      setError(result.error);
      return;
    }
    setMerged(true);
    setOpen(false);
    // Drop it from the list right away; the reload then also removes issues it closed.
    hide(item.id);
    router.refresh();
  }

  if (merged) {
    return <span className={styles.mergedBadge}>Gemergt</span>;
  }

  const info = load.status === "ready" ? load.info : null;
  const blocked = info?.blockedReason ?? null;

  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <span className={styles.mergeTrigger}>
        <Tip content={reason && <>Mergen nicht möglich: {reason}</>} side="left">
          <Dialog.Trigger className={buttonClass({ variant: "primary" })} disabled={reason !== null}>
            {reason ? <LockIcon /> : <MergeIcon />}
            Mergen
          </Dialog.Trigger>
        </Tip>
      </span>
      <Dialog.Portal>
        <Dialog.Backdrop className={styles.backdrop} />
        <Dialog.Popup className={styles.popup}>
          <Dialog.Title className={styles.title}>Pull Request mergen</Dialog.Title>
          <Dialog.Description className={styles.description}>
            <span className={styles.prTitle}>{item.title}</span>
            <span className={styles.prRef}>
              {item.repo}#{item.number}
            </span>
          </Dialog.Description>

          {load.status === "loading" && <p className={styles.muted}>Prüfe Merge-Status…</p>}
          {load.status === "error" && <p className={styles.error}>{load.message}</p>}

          {info && (
            <>
              <p className={styles.branches}>
                <code>{info.headRefName}</code>
                <span aria-hidden>→</span>
                <code>{info.baseRefName}</code>
              </p>

              {blocked ? (
                <p className={styles.error}>{blocked}</p>
              ) : (
                <>
                  <p className={styles.ok}>
                    <span className={styles.okDot} />
                    Alle Checks sind grün, keine Konflikte.
                  </p>

                  {info.methods.length > 1 && (
                    <RadioGroup
                      value={method}
                      onValueChange={(value) => applyMethod(info, value as MergeMethod)}
                      className={styles.methods}
                      aria-label="Merge-Methode"
                    >
                      {info.methods.map((m) => (
                        <label key={m} className={styles.method}>
                          <Radio.Root value={m} className={styles.radio}>
                            <Radio.Indicator className={styles.radioIndicator} />
                          </Radio.Root>
                          <span>
                            <span className={styles.methodTitle}>{METHOD_LABELS[m].title}</span>
                            <span className={styles.methodHint}>{METHOD_LABELS[m].hint}</span>
                          </span>
                        </label>
                      ))}
                    </RadioGroup>
                  )}

                  {method === "REBASE" ? (
                    <p className={styles.muted}>{METHOD_LABELS.REBASE.hint}</p>
                  ) : (
                    <div className={styles.fields}>
                      <label className={styles.field}>
                        <span>Commit-Titel</span>
                        <Input
                          className={styles.input}
                          value={headline}
                          onValueChange={setHeadline}
                          disabled={merging}
                        />
                      </label>
                      <label className={styles.field}>
                        <span>Beschreibung</span>
                        <textarea
                          className={styles.textarea}
                          value={body}
                          onChange={(e) => setBody(e.target.value)}
                          rows={4}
                          disabled={merging}
                        />
                      </label>
                    </div>
                  )}
                </>
              )}
            </>
          )}

          {error && <p className={styles.error}>{error}</p>}

          <div className={styles.actions}>
            <Dialog.Close className={buttonClass({ size: "md" })} disabled={merging}>
              Abbrechen
            </Dialog.Close>
            <button
              type="button"
              className={buttonClass({ variant: "primary", size: "md" })}
              disabled={!info || blocked !== null || merging || (method !== "REBASE" && !headline.trim())}
              onClick={() => info && confirm(info)}
            >
              {merging ? "Merge läuft…" : "Merge bestätigen"}
            </button>
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function MergeIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <circle cx="4.5" cy="3.5" r="1.75" />
      <circle cx="4.5" cy="12.5" r="1.75" />
      <circle cx="11.5" cy="8" r="1.75" />
      <path d="M4.5 5.25v5.5M4.5 5.25c0 2 2 2.75 5.25 2.75" />
    </svg>
  );
}

function LockIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <rect x="3.5" y="7" width="9" height="6.5" rx="1.5" />
      <path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" />
    </svg>
  );
}
