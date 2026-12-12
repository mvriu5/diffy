"use client";

import { createContext, useCallback, useContext, useState, type ReactNode } from "react";
import { Menu } from "@base-ui/react/menu";
import { Toast } from "@base-ui/react/toast";
import type { Item, ProjectState } from "@/lib/github";
import type { ProjectColor, ProjectFields } from "@/lib/projects";
import type { ToastData } from "@/components/toaster";
import { chipClass } from "@/components/ui";
import { loadProjectFields, setItemStatus } from "./actions";
import styles from "./github.module.css";

type StatusOverride = Pick<ProjectState, "projectId" | "projectTitle" | "status">;

interface StatusStore {
  overrides: ReadonlyMap<string, StatusOverride>;
  apply: (ids: string[], value: StatusOverride) => void;
}

const StatusContext = createContext<StatusStore>({ overrides: new Map(), apply: () => {} });

/** Status changes made here, shown right away (also on linked items) until the next reload. */
export function ProjectStatusProvider({ children }: { children: ReactNode }) {
  const [overrides, setOverrides] = useState<ReadonlyMap<string, StatusOverride>>(new Map());
  const apply = useCallback((ids: string[], value: StatusOverride) => {
    setOverrides((prev) => {
      const next = new Map(prev);
      for (const id of ids) next.set(id, value);
      return next;
    });
  }, []);
  return <StatusContext.Provider value={{ overrides, apply }}>{children}</StatusContext.Provider>;
}

/** The item's project state with local changes applied. */
export function useProjectState(item: Item): ProjectState | null {
  const override = useContext(StatusContext).overrides.get(item.id);
  if (!override) return item.project;
  return { sprint: item.project?.projectId === override.projectId ? item.project.sprint : null, ...override };
}

/** Project fields per project id (or "repo:<name>" for a repository's default project). */
import { withTimeout } from "@/lib/timeout";

const fieldCache = new Map<string, Promise<ProjectFields | null>>();

export function fieldsFor(projectId: string | null, repo: string): Promise<ProjectFields | null> {
  const key = projectId ?? `repo:${repo}`;
  if (!fieldCache.has(key)) {
    const load = withTimeout(loadProjectFields(projectId, repo)).then((result) => {
      if ("error" in result) throw new Error(result.error);
      return result.fields;
    });
    load.catch(() => fieldCache.delete(key));
    fieldCache.set(key, load);
  }
  return fieldCache.get(key)!;
}

export function statusClass(color: ProjectColor | undefined) {
  return styles[`status_${color ?? "GRAY"}`];
}

/**
 * Status chip of an issue/PR; opens a menu to change the project status. Items on no
 * board go to `fallbackProjectId` (the linked item's board) or the repository's project.
 */
export function StatusMenu({
  item,
  fallbackProjectId,
  parent = null,
}: {
  item: Item;
  fallbackProjectId: string | null;
  /** The row this one is nested under: its chip already shows a shared status. */
  parent?: Item | null;
}) {
  const project = useProjectState(item);
  const parentProject = useProjectState(parent ?? item);
  const { apply } = useContext(StatusContext);
  const toasts = Toast.useToastManager();
  const [fields, setFields] = useState<ProjectFields | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const projectId = project?.projectId ?? fallbackProjectId;

  function load() {
    setError(null);
    fieldsFor(projectId, item.repo).then(setFields, (e: Error) => setError(e.message));
  }

  async function choose(optionId: string) {
    if (!fields || optionId === project?.status?.optionId) return;
    const option = fields.statuses.find((s) => s.id === optionId)!;
    const value = {
      projectId: fields.projectId,
      projectTitle: fields.title,
      status: { name: option.name, optionId: option.id, color: option.color },
    };
    const before = project;
    apply([item.id], value);
    setSaving(true);
    const result = await setItemStatus(item.id, fields.projectId, optionId);
    setSaving(false);
    if ("error" in result) {
      apply([item.id], before ?? { projectId: fields.projectId, projectTitle: fields.title, status: null });
      toasts.add({
        title: "Status nicht geändert",
        description: result.error,
        data: { tone: "failure" } satisfies ToastData,
      });
      return;
    }
    apply(result.updated, value);
  }

  const status = project?.status ?? null;
  // Nested rows show a status only when it differs; the parent's switcher changes both.
  if (parent && (!status || (parentProject?.status?.optionId === status.optionId && parentProject.projectId === project?.projectId))) {
    return null;
  }
  return (
    <Menu.Root onOpenChange={(open) => open && fields === undefined && load()}>
      <Menu.Trigger
        className={`${chipClass()} ${styles.statusChip} ${status ? statusClass(status.color) : styles.statusEmpty}`}
        aria-label={status ? `Status: ${status.name} – ändern` : "Projektstatus setzen"}
        data-saving={saving || undefined}
      >
        <span className={styles.statusDot} aria-hidden />
        {status ? status.name : "Status"}
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="end" sideOffset={6} className={styles.menuPositioner}>
          <Menu.Popup className={styles.menuPopup}>
            {error ? (
              <div className={styles.menuNote}>{error}</div>
            ) : fields === undefined ? (
              <div className={styles.menuNote}>Lädt …</div>
            ) : fields === null || fields.statuses.length === 0 ? (
              <div className={styles.menuNote}>Kein Projekt mit Status-Feld gefunden.</div>
            ) : (
              <>
                <div className={styles.menuLabel}>
                  {fields.title}
                  {project?.sprint && <span className={styles.menuLabelMuted}> · {project.sprint}</span>}
                </div>
                <Menu.RadioGroup value={status?.optionId ?? null} onValueChange={(v: string) => void choose(v)}>
                  {fields.statuses.map((option) => (
                    <Menu.RadioItem key={option.id} value={option.id} closeOnClick className={styles.menuItem}>
                      <span className={`${styles.statusDot} ${statusClass(option.color)}`} aria-hidden />
                      <span className={styles.menuItemText}>{option.name}</span>
                      <Menu.RadioItemIndicator className={styles.menuCheck}>✓</Menu.RadioItemIndicator>
                    </Menu.RadioItem>
                  ))}
                </Menu.RadioGroup>
                <div className={styles.menuHint}>
                  {item.kind === "issue" ? "Gilt auch für verknüpfte PRs." : "Gilt auch für verknüpfte Issues."}
                </div>
              </>
            )}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
