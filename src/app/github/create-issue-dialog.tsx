"use client";

import { buttonClass, SkeletonField } from "@/components/ui";
import { useEffect, useRef, useState } from "react";
import { useRouter } from "next/navigation";
import { Button } from "@base-ui/react/button";
import { Combobox } from "@base-ui/react/combobox";
import { Switch } from "@base-ui/react/switch";
import { Dialog } from "@base-ui/react/dialog";
import { Input } from "@base-ui/react/input";
import { Toast } from "@base-ui/react/toast";
import type { ToastData } from "@/components/toaster";
import type { IssueOption } from "@/lib/issue-links";
import { IssuePicker } from "./issue-picker";
import type {
  IssueRepoDetails,
  IssueRepoOption,
  PersonOption,
} from "@/lib/create-issue";
import { Avatar } from "@base-ui/react/avatar";
import { ChipSelect } from "./chip-select";
import {
  createIssueAction,
  loadIssueRepoDetails,
  loadIssueRepos,
} from "./actions";
import { Check, ProjectPicker, type ProjectChoice } from "./project-picker";
import merge from "./merge.module.css";
import styles from "./create-pr.module.css";

/** "+" in the header (shortcut N): opens the new-issue dialog. */
export function NewIssueButton() {
  const [open, setOpen] = useState(false);
  const [session, setSession] = useState(0);

  // Repository list ready before the first click.
  useEffect(() => {
    const id = setTimeout(prefetchRepos, 2000);
    return () => clearTimeout(id);
  }, []);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (
        event.key.toLowerCase() !== "n" ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey
      )
        return;
      const target = event.target instanceof Element ? event.target : null;
      if (
        target?.closest(
          "input, textarea, select, [contenteditable='true'], [role='dialog'], [role='menu']",
        )
      )
        return;
      if (document.querySelector("[role='dialog'][data-open]")) return;
      event.preventDefault();
      setSession((s) => s + 1);
      setOpen(true);
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  return (
    <>
      <Button
        className={buttonClass({ variant: "icon" })}
        aria-label="Issue erstellen (N)"
        title="Issue erstellen (N)"
        onPointerEnter={prefetchRepos}
        onFocus={prefetchRepos}
        onClick={() => {
          setSession((s) => s + 1);
          setOpen(true);
        }}
      >
        <svg
          viewBox="0 0 16 16"
          width="14"
          height="14"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          aria-hidden
        >
          <path d="M8 3v10M3 8h10" />
        </svg>
      </Button>
      {/* Fresh state per opening. */}
      <CreateIssueDialog
        key={session}
        open={open}
        onClose={() => setOpen(false)}
      />
    </>
  );
}

type Repos =
  | { status: "loading" }
  | { status: "error"; message: string }
  | { status: "ready"; viewer: string; repos: IssueRepoOption[] };

const EMPTY_CHOICE: ProjectChoice = {
  projectId: null,
  statusOptionId: null,
  sprintId: null,
};

const EMPTY_DETAILS: IssueRepoDetails = {
  projects: [],
  projectsError: null,
  assignees: [],
  template: null,
};

type ReadyRepos = Extract<Repos, { status: "ready" }>;

/** Repositories the user can open issues in: kept in memory and in the browser, so the list is there on open. */
const REPOS_STORAGE_KEY = "dashboard:issue-repos";
let cachedRepos: ReadyRepos | null = null;
let reposRequest: Promise<Repos> | null = null;
let reposLoadedAt = 0;

function getCachedRepos(): ReadyRepos | null {
  if (cachedRepos || typeof window === "undefined") return cachedRepos;
  try {
    const stored = JSON.parse(
      localStorage.getItem(REPOS_STORAGE_KEY) ?? "null",
    );
    if (typeof stored?.viewer === "string" && Array.isArray(stored.repos)) {
      cachedRepos = {
        status: "ready",
        viewer: stored.viewer,
        repos: stored.repos,
      };
    }
  } catch {
    // Unreadable entry: load fresh.
  }
  return cachedRepos;
}

/** Loads the list (one request at a time) and remembers it. */
function refreshRepos(): Promise<Repos> {
  reposRequest ??= loadIssueRepos()
    .then((result): Repos => {
      if ("error" in result) return { status: "error", message: result.error };
      cachedRepos = { status: "ready", ...result };
      reposLoadedAt = Date.now();
      try {
        localStorage.setItem(REPOS_STORAGE_KEY, JSON.stringify(result));
      } catch {
        // Storage full or blocked: the memory copy still works.
      }
      return cachedRepos;
    })
    .finally(() => {
      reposRequest = null;
    });
  return reposRequest;
}

/** Warms the list ahead of the dialog (hover, page load); skipped when fresh. */
function prefetchRepos() {
  if (Date.now() - reposLoadedAt > 60_000) refreshRepos().catch(() => {});
}

/** Remembered while the page is open: "create more" stays on for the next dialog. */
let createMoreDefault = false;
/** How long the "issue created" toast stays (warnings stay until dismissed). */
const CREATED_TOAST_MS = 5000;

function CreateIssueDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const router = useRouter();
  const toasts = Toast.useToastManager();
  // Last list loaded on this page: the dialog opens with it right away and refreshes it.
  const [repos, setRepos] = useState<Repos>(
    () => getCachedRepos() ?? { status: "loading" },
  );
  const readyViewer = useRef<string | null>(getCachedRepos()?.viewer ?? null);
  const [repo, setRepo] = useState<string | null>(null);
  const [details, setDetails] = useState<{
    repo: string;
    value: IssueRepoDetails | null;
    error?: string;
  } | null>(null);
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [bodyTouched, setBodyTouched] = useState(false);
  const bodyTouchedRef = useRef(false);
  const [assignees, setAssignees] = useState<PersonOption[]>([]);
  const [blockedBy, setBlockedBy] = useState<IssueOption[]>([]);
  const [createMore, setCreateMore] = useState(createMoreDefault);
  const titleRef = useRef<HTMLInputElement>(null);
  const [project, setProject] = useState<ProjectChoice>(EMPTY_CHOICE);
  const [creating, setCreating] = useState(false);
  const [repoListOpen, setRepoListOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let active = true;
    // Shown from the cache right away; this only brings it up to date.
    refreshRepos().then((result) => {
      if (!active) return;
      // A cached list stays usable if refreshing fails.
      if (result.status === "error" && getCachedRepos()) return;
      if (result.status === "ready") readyViewer.current = result.viewer;
      // No repository preselected: picking it is the first step.
      setRepos(result);
    });
    return () => {
      active = false;
    };
  }, [open]);

  // Projects and issue template of the chosen repository.
  useEffect(() => {
    if (!repo) return;
    let active = true;
    loadIssueRepoDetails(repo).then((result) => {
      if (!active) return;
      if ("error" in result)
        return setDetails({ repo, value: null, error: result.error });
      setDetails({ repo, value: result });
      setProject({
        ...EMPTY_CHOICE,
        projectId: result.projects[0]?.id ?? null,
      });
      // The user is preselected; other repositories have other people.
      // Blockers stay: they may come from any repository.
      const viewer = readyViewer.current;
      const me = result.assignees.find((a) => a.login === viewer);
      setAssignees(me ? [me] : []);
      // The template fills the description until the user writes their own.
      if (!bodyTouchedRef.current) setBody(result.template ?? "");
    });
    return () => {
      active = false;
    };
  }, [repo]);

  const ready = repos.status === "ready" ? repos : null;
  const repoDetails = details && details.repo === repo ? details : null;
  const canWrite = ready?.repos.find((r) => r.name === repo)?.canWrite ?? false;
  // Same fields before and after a repository is chosen or switched, so nothing jumps.
  const fields = repoDetails?.value ?? EMPTY_DETAILS;
  const fieldsReady = !!repoDetails?.value;
  // Skeletons in the fields while their contents load; the layout stays as it is.
  const reposLoading = repos.status === "loading";
  const detailsLoading = !!repo && !repoDetails;

  async function submit() {
    if (!repo || !title.trim() || creating) return;
    setCreating(true);
    setError(null);
    const result = await createIssueAction({
      repo,
      title,
      body,
      assignees: canWrite ? assignees.map((a) => a.login) : [],
      blockedBy: blockedBy.map((i) => i.id),
      ...project,
    });
    setCreating(false);
    if ("error" in result) return setError(result.error);
    const hasWarnings = result.issue.warnings.length > 0;
    toasts.add({
      timeout: hasWarnings ? 0 : CREATED_TOAST_MS,
      title: `Issue #${result.issue.number} erstellt`,
      description: `${repo} · ${title.trim()}`,
      data: {
        tone: hasWarnings ? "warning" : "success",
        detail: result.issue.warnings.join(" · ") || undefined,
        url: result.issue.url,
      } satisfies ToastData,
    });
    router.refresh();
    if (!createMore) {
      onClose();
      return;
    }
    // Next issue in the same repository, project and assignees: only title, text and blockers reset.
    setTitle("");
    setBody(repoDetails?.value?.template ?? "");
    setBodyTouched(false);
    bodyTouchedRef.current = false;
    setBlockedBy([]);
    requestAnimationFrame(() => titleRef.current?.focus());
  }

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(next) => {
        if (!next && !creating) onClose();
      }}
    >
      <Dialog.Portal>
        <Dialog.Backdrop className={merge.backdrop} />
        <Dialog.Popup className={`${merge.popup} ${styles.popup}`}>
          <Dialog.Title className={merge.title}>Issue erstellen</Dialog.Title>

          {repos.status === "error" && (
            <p className={merge.error}>{repos.message}</p>
          )}

          {
            <form
              className={styles.form}
              onSubmit={(event) => {
                event.preventDefault();
                submit();
              }}
            >
              <div className={merge.field}>
                <span id="issue-repo-label">Repository</span>
                <Combobox.Root
                  items={ready?.repos.map((r) => r.name) ?? []}
                  value={repo}
                  onOpenChange={setRepoListOpen}
                  onValueChange={(value) => {
                    if (typeof value !== "string") return;
                    setRepo(value);
                    setProject(EMPTY_CHOICE);
                    // Title next, once the repository is chosen.
                    if (!title)
                      requestAnimationFrame(() => titleRef.current?.focus());
                  }}
                  disabled={creating}
                >
                  <SkeletonField loading={reposLoading} width="45%">
                    <Combobox.Input
                      className={merge.input}
                      placeholder={reposLoading ? "" : "Repository wählen…"}
                      aria-labelledby="issue-repo-label"
                      autoFocus
                      onKeyDown={(event) => {
                        // Escape with the list closed would clear the repository; close the dialog instead.
                        if (event.key === "Escape" && !repoListOpen) {
                          event.preventBaseUIHandler();
                          if (!creating) onClose();
                        }
                      }}
                    />
                  </SkeletonField>
                  <Combobox.Portal>
                    <Combobox.Positioner
                      className={styles.positioner}
                      sideOffset={4}
                    >
                      <Combobox.Popup className={styles.listPopup}>
                        <Combobox.Empty className={styles.empty}>
                          Kein Repository gefunden.
                        </Combobox.Empty>
                        <Combobox.List>
                          {(name: string) => (
                            <Combobox.Item
                              key={name}
                              value={name}
                              className={styles.option}
                            >
                              <span className={styles.optionText}>{name}</span>
                              <Combobox.ItemIndicator
                                className={styles.optionCheck}
                              >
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

              <label className={merge.field}>
                <span>Titel</span>
                <Input
                  ref={titleRef}
                  className={merge.input}
                  value={title}
                  onValueChange={setTitle}
                  disabled={creating}
                />
              </label>

              <label className={merge.field}>
                <span>
                  Beschreibung
                  {repoDetails?.value?.template && !bodyTouched && (
                    <span className={styles.fieldHint}>
                      {" "}
                      · aus der Issue-Vorlage
                    </span>
                  )}
                </span>
                <SkeletonField
                  loading={detailsLoading && !bodyTouched}
                  lines={3}
                >
                  <textarea
                    className={`${merge.textarea} ${styles.body}`}
                    value={body}
                    onChange={(event) => {
                      setBody(event.target.value);
                      setBodyTouched(true);
                      bodyTouchedRef.current = true;
                    }}
                    onKeyDown={(event) => {
                      if (
                        event.key === "Enter" &&
                        (event.ctrlKey || event.metaKey)
                      ) {
                        event.preventDefault();
                        submit();
                      }
                    }}
                    rows={8}
                    disabled={creating || (detailsLoading && !bodyTouched)}
                    placeholder={
                      detailsLoading && !bodyTouched
                        ? ""
                        : "Beschreibung (Markdown)…"
                    }
                  />
                </SkeletonField>
              </label>

              {repo && repoDetails?.error && (
                <p className={styles.fieldHint}>
                  Projekte nicht ladbar: {repoDetails.error}
                </p>
              )}
              <ProjectPicker
                key={repo ?? "none"}
                repo={repo ?? ""}
                projects={fields.projects}
                projectsError={fields.projectsError}
                value={project}
                onChange={setProject}
                preferStatus={["Backlog", "Todo"]}
                disabled={creating || !fieldsReady}
                loading={reposLoading || detailsLoading}
              />

              <div className={styles.twoColumns}>
                <ChipSelect
                  id="issue-assignees"
                  label="Zugewiesen an"
                  items={fields.assignees}
                  value={assignees}
                  onChange={setAssignees}
                  getKey={(a) => a.login}
                  getLabel={(a) => a.login}
                  renderItem={(a) => (
                    <>
                      <PersonAvatar person={a} />
                      <span className={styles.optionText}>
                        {a.login}
                        {a.login === ready?.viewer && (
                          <span className={styles.fieldHint}> (du)</span>
                        )}
                      </span>
                    </>
                  )}
                  renderChip={(a) => (
                    <>
                      <PersonAvatar person={a} />
                      {a.login}
                    </>
                  )}
                  placeholder={
                    !fieldsReady || canWrite
                      ? "Person suchen…"
                      : "Keine Schreibrechte"
                  }
                  empty="Niemand gefunden."
                  disabled={creating || !fieldsReady || !canWrite}
                  loading={detailsLoading}
                />
                <div className={merge.field}>
                  <span id="issue-blocked-by-label">Blockiert durch</span>
                  <IssuePicker
                    repo={repo}
                    value={blockedBy}
                    onChange={setBlockedBy}
                    labelledBy="issue-blocked-by-label"
                    disabled={creating}
                  />
                </div>
              </div>

              {error && <p className={merge.error}>{error}</p>}

              <div className={merge.actions}>
                <label className={styles.createMore}>
                  <Switch.Root
                    className={styles.switch}
                    checked={createMore}
                    onCheckedChange={(checked) => {
                      setCreateMore(checked);
                      createMoreDefault = checked;
                    }}
                    disabled={creating}
                  >
                    <Switch.Thumb className={styles.switchThumb} />
                  </Switch.Root>
                  Weitere anlegen
                </label>
                <Dialog.Close
                  className={buttonClass({ size: "md" })}
                  disabled={creating}
                >
                  Abbrechen
                </Dialog.Close>
                <button
                  type="submit"
                  className={buttonClass({ variant: "primary", size: "md" })}
                  disabled={!repo || !title.trim() || creating}
                >
                  {creating ? "Wird erstellt…" : "Issue erstellen"}
                </button>
              </div>
            </form>
          }
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function PersonAvatar({ person }: { person: PersonOption }) {
  return (
    <Avatar.Root className={styles.avatar}>
      <Avatar.Image src={person.avatarUrl} alt="" width={18} height={18} />
      <Avatar.Fallback>
        {person.login.slice(0, 1).toUpperCase()}
      </Avatar.Fallback>
    </Avatar.Root>
  );
}
