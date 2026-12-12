import { buttonClass, FieldSkeleton, SkeletonField } from "@/components/ui";
import { useEffect, useRef, useState } from "react";
import { useRouter } from "@/lib/navigation";
import { Avatar } from "@base-ui/react/avatar";
import { Toggle } from "@base-ui/react/toggle";
import { ToggleGroup } from "@base-ui/react/toggle-group";
import { Combobox } from "@base-ui/react/combobox";
import { Dialog } from "@base-ui/react/dialog";
import { Input } from "@base-ui/react/input";
import { Toast } from "@base-ui/react/toast";
import type { ToastData } from "@/components/toaster";
import type { PrDraft, ReviewerOption } from "@/lib/create-pr";
import type { RecentPush } from "@/lib/pushes";
import { createPr, loadPrDraft } from "./actions";
import { Check, ProjectPicker, type ProjectChoice } from "./project-picker";
import merge from "./merge.module.css";
import styles from "./create-pr.module.css";

type LoadState = { status: "loading" } | { status: "error"; message: string } | { status: "ready"; draft: PrDraft };

/** GitHub's "Open a pull request" form: title, description, project, reviewers. You are always the assignee. */
export function CreatePrDialog({
  push,
  onClose,
  onCreated,
}: {
  push: RecentPush | null;
  onClose: () => void;
  onCreated: (push: RecentPush) => void;
}) {
  const router = useRouter();
  const toasts = Toast.useToastManager();
  const [load, setLoad] = useState<LoadState>({ status: "loading" });
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [project, setProject] = useState<ProjectChoice>({ projectId: null, statusOptionId: null, sprintId: null });
  const [reviewers, setReviewers] = useState<ReviewerOption[]>([]);
  const [draftPr, setDraftPr] = useState(false);
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const titleRef = useRef<HTMLInputElement>(null);

  // Mounted once per push (keyed by the parent), so this loads the defaults exactly once.
  useEffect(() => {
    if (!push) return;
    let active = true;
    loadPrDraft(push.repo, push.branch).then((result) => {
      if (!active) return;
      if ("error" in result) {
        setLoad({ status: "error", message: result.error });
        return;
      }
      setLoad({ status: "ready", draft: result.draft });
      setTitle(result.draft.title);
      setBody(result.draft.body);
      // Start on the linked issue's board, else the first one offered.
      const { projects, issueProject } = result.draft;
      const start = projects.find((p) => p.id === issueProject?.projectId) ?? projects[0];
      setProject({ projectId: start?.id ?? null, statusOptionId: null, sprintId: null });
      // The title was locked while loading; it gets the focus now.
      requestAnimationFrame(() => titleRef.current?.focus());
    });
    return () => {
      active = false;
    };
  }, [push]);

  const draft = load.status === "ready" ? load.draft : null;
  const loading = load.status === "loading";
  const loadError = load.status === "error" ? load.message : null;

  async function submit() {
    if (!push || !draft || !title.trim() || creating) return;
    setCreating(true);
    setError(null);
    const result = await createPr({
      repo: draft.repo,
      head: draft.head,
      base: draft.base,
      title,
      body,
      draft: draftPr,
      reviewers: reviewers.map((r) => r.login),
      ...project,
      issueId: draft.issue?.id ?? null,
    });
    setCreating(false);
    if ("error" in result) {
      setError(result.error);
      return;
    }
    toasts.add({
      // Success fades out on its own; warnings stay until dismissed.
      timeout: result.pr.warnings.length > 0 ? 0 : 5000,
      title: `Pull Request #${result.pr.number} erstellt`,
      description: `${draft.repo} · ${title.trim()}`,
      data: {
        tone: result.pr.warnings.length > 0 ? "warning" : "success",
        detail: result.pr.warnings.length > 0 ? result.pr.warnings.join(" · ") : undefined,
        url: result.pr.url,
      } satisfies ToastData,
    });
    onCreated(push);
    router.refresh();
  }

  return (
    <Dialog.Root
      open={push !== null}
      onOpenChange={(open) => {
        if (!open && !creating) onClose();
      }}
    >
      <Dialog.Portal>
        <Dialog.Backdrop className={merge.backdrop} />
        <Dialog.Popup className={`${merge.popup} ${styles.popup}`}>
          <Dialog.Title className={merge.title}>Pull Request erstellen</Dialog.Title>
          {push && (
            <Dialog.Description className={styles.meta}>
              <span>{push.repo}</span>
              <span className={styles.branches}>
                <code>{push.branch}</code>
                <span aria-hidden>→</span>
                <code>{draft?.base ?? push.defaultBranch}</code>
              </span>
              <span className={styles.commitCount}>
                {draft ? (
                  draft.commitCount === 1 ? "1 Commit" : `${draft.commitCount} Commits`
                ) : (
                  <FieldSkeleton width="100%" />
                )}
              </span>
            </Dialog.Description>
          )}

          {/* Same form while loading: only the contents wait, nothing moves when they arrive. */}
          <form
            className={styles.form}
            onSubmit={(event) => {
              event.preventDefault();
              submit();
            }}
          >
            <label className={merge.field}>
              <span>
                Titel
                {draft?.issue && (
                  <span className={styles.fieldHint}>
                    {" "}
                    · aus Issue{" "}
                    <a href={draft.issue.url} target="_blank" rel="noreferrer" className={styles.hintLink}>
                      #{draft.issue.number}
                    </a>
                    {project.statusOptionId && " · Status wird übernommen"}
                  </span>
                )}
              </span>
              <SkeletonField loading={loading} width="60%">
                <Input ref={titleRef} className={merge.input} value={title} onValueChange={setTitle} disabled={creating || loading} autoFocus />
              </SkeletonField>
            </label>

            <label className={merge.field}>
              <span>
                Beschreibung{draft?.fromTemplate && <span className={styles.fieldHint}> · aus der PR-Vorlage</span>}
              </span>
              <SkeletonField loading={loading} lines={3}>
                <textarea
                  className={`${merge.textarea} ${styles.body}`}
                  value={body}
                  onChange={(event) => setBody(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
                      event.preventDefault();
                      submit();
                    }
                  }}
                  rows={8}
                  disabled={creating || loading}
                  placeholder={loading ? "" : "Beschreibung (Markdown)…"}
                />
              </SkeletonField>
            </label>

            <ProjectPicker
              repo={push?.repo ?? ""}
              projects={draft?.projects ?? []}
              projectsError={draft?.projectsError ?? null}
              value={project}
              onChange={setProject}
              preferStatus={["In review", "Review"]}
              preferSprintId={draft?.issueProject?.sprintId ?? null}
              disabled={creating}
              loading={loading}
              aside={
                <div className={merge.field}>
                  <span>Assignee</span>
                  <span className={styles.assignee}>
                    {draft ? `@${draft.viewer} (du)` : <FieldSkeleton width="50%" />}
                  </span>
                </div>
              }
            />

            <div className={merge.field}>
              <span id="pr-reviewers-label">Reviewer</span>
              <Combobox.Root
                items={draft?.reviewers ?? []}
                multiple
                value={reviewers}
                onValueChange={(value) => setReviewers(value as ReviewerOption[])}
                itemToStringLabel={(r: ReviewerOption) => r.login}
                isItemEqualToValue={(a: ReviewerOption, b: ReviewerOption) => a.login === b.login}
                disabled={creating || loading}
              >
                <SkeletonField loading={loading} width="35%">
                  <Combobox.InputGroup className={styles.chipsGroup}>
                    <Combobox.Chips className={styles.chips}>
                      {reviewers.map((r) => (
                        <Combobox.Chip key={r.login} className={styles.chip} aria-label={r.login}>
                          <ReviewerAvatar reviewer={r} />
                          {r.login}
                          <Combobox.ChipRemove className={styles.chipRemove} aria-label={`${r.login} entfernen`}>
                            <Close />
                          </Combobox.ChipRemove>
                        </Combobox.Chip>
                      ))}
                      <Combobox.Input
                        className={styles.chipsInput}
                        placeholder={loading || reviewers.length > 0 ? "" : "Reviewer suchen…"}
                        aria-labelledby="pr-reviewers-label"
                      />
                    </Combobox.Chips>
                  </Combobox.InputGroup>
                </SkeletonField>
                <Combobox.Portal>
                  <Combobox.Positioner className={styles.positioner} sideOffset={4}>
                    <Combobox.Popup className={styles.listPopup}>
                      <Combobox.Empty className={styles.empty}>Niemand gefunden.</Combobox.Empty>
                      <Combobox.List>
                        {(r: ReviewerOption) => (
                          <Combobox.Item key={r.login} value={r} className={styles.option}>
                            <ReviewerAvatar reviewer={r} />
                            <span className={styles.optionText}>{r.login}</span>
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
            </div>

            <div className={merge.field}>
              <span id="pr-kind-label">Art</span>
              <ToggleGroup
                className={styles.segmented}
                value={[draftPr ? "draft" : "ready"]}
                onValueChange={(value) => {
                  // A segmented control: clicking the pressed option keeps it.
                  if (value.length > 0) setDraftPr(value[0] === "draft");
                }}
                disabled={creating || loading}
                aria-labelledby="pr-kind-label"
              >
                <Toggle value="ready" className={styles.segment}>
                  <PrIcon color="var(--open)" />
                  Bereit für Review
                </Toggle>
                <Toggle value="draft" className={styles.segment}>
                  <PrIcon color="var(--draft)" />
                  Entwurf
                </Toggle>
              </ToggleGroup>
              <span className={styles.fieldHint}>
                {draftPr
                  ? "Reviewer werden erst benachrichtigt, wenn der Entwurf bereit für Review ist; mergen ist bis dahin gesperrt."
                  : "Angefragte Reviewer werden sofort benachrichtigt."}
              </span>
            </div>

            {(error ?? loadError) && <p className={merge.error}>{error ?? loadError}</p>}

            <div className={merge.actions}>
              <Dialog.Close className={buttonClass({ size: "md" })} disabled={creating}>
                Abbrechen
              </Dialog.Close>
              <button
                type="submit"
                className={buttonClass({ variant: "primary", size: "md" })}
                disabled={!draft || !title.trim() || creating}
              >
                {creating ? "Wird erstellt…" : draftPr ? "Entwurf erstellen" : "Pull Request erstellen"}
              </button>
            </div>
          </form>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function ReviewerAvatar({ reviewer }: { reviewer: ReviewerOption }) {
  return (
    <Avatar.Root className={styles.avatar}>
      <Avatar.Image src={reviewer.avatarUrl} alt="" width={18} height={18} />
      <Avatar.Fallback>{reviewer.login.slice(0, 1).toUpperCase()}</Avatar.Fallback>
    </Avatar.Root>
  );
}

function PrIcon({ color }: { color: string }) {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke={color} strokeWidth="1.5" aria-hidden>
      <circle cx="4" cy="3.5" r="1.75" />
      <circle cx="4" cy="12.5" r="1.75" />
      <circle cx="12" cy="12.5" r="1.75" />
      <path d="M4 5.25v5.5M12 10.75V6.5a2 2 0 0 0-2-2H7.5M9 3l-1.5 1.5L9 6" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

function Close() {
  return (
    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
      <path d="M4 4l8 8M12 4l-8 8" />
    </svg>
  );
}

