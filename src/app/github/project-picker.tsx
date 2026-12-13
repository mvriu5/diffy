import { useEffect, useState, type ReactNode } from "react";
import { Select } from "@base-ui/react/select";
import { FieldSkeleton } from "@/components/ui";
import type { ProjectOption } from "@/lib/github";
import type { ProjectFields } from "@/lib/projects";
import { fieldsFor, statusClass } from "./project-status";
import merge from "./merge.module.css";
import styles from "./create-pr.module.css";
import gh from "./github.module.css";

export interface ProjectChoice {
  projectId: string | null;
  statusOptionId: string | null;
  sprintId: string | null;
}

const NONE = "";

/**
 * Project, Status and Sprint for a new issue or PR. Picks defaults once a project's
 * fields are loaded: the first status named in `preferStatus`, `preferSprintId` if it
 * still exists, otherwise the current sprint.
 */
export function ProjectPicker({
  repo,
  projects,
  projectsError,
  value,
  onChange,
  preferStatus,
  preferSprintId = null,
  disabled,
  loading = false,
  aside,
  compact = false,
}: {
  repo: string;
  projects: ProjectOption[];
  projectsError: string | null;
  value: ProjectChoice;
  onChange: (value: ProjectChoice) => void;
  /** Status names to preselect, case-insensitive, first match wins. */
  preferStatus: string[];
  preferSprintId?: string | null;
  disabled?: boolean;
  /** The project list itself is still loading: skeletons in all three selects. */
  loading?: boolean;
  /** Shown next to the project select (e.g. the assignee). */
  aside?: ReactNode;
  /** Project, Status and Sprint side by side in one row (less height). */
  compact?: boolean;
}) {
  const [fields, setFields] = useState<{
    projectId: string;
    value: ProjectFields | null;
    error?: string;
  } | null>(null);
  const loaded = fields && fields.projectId === value.projectId ? fields : null;
  // Status and sprint wait for the project list, then for the chosen project's fields.
  const fieldsLoading = loading || (!!value.projectId && !loaded);

  useEffect(() => {
    const projectId = value.projectId;
    if (!projectId) return;
    let active = true;
    fieldsFor(projectId, repo).then(
      (result) => {
        if (!active) return;
        setFields({ projectId, value: result });
        if (!result) return;
        const wanted = preferStatus.map((s) => s.toLowerCase());
        const status =
          wanted
            .map((w) => result.statuses.find((s) => s.name.toLowerCase() === w))
            .find(Boolean) ?? null;
        const sprint =
          result.sprints.find((s) => s.id === preferSprintId) ??
          result.sprints.find((s) => s.current) ??
          null;
        onChange({
          projectId,
          statusOptionId: status?.id ?? null,
          sprintId: sprint?.id ?? null,
        });
      },
      (error: Error) =>
        active && setFields({ projectId, value: null, error: error.message }),
    );
    return () => {
      active = false;
    };
    // Defaults are applied when the project changes, not when the caller re-renders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value.projectId, repo]);

  const projectItems = [
    { value: NONE, label: "Kein Projekt" },
    ...projects.map((p) => ({ value: p.id, label: `${p.title} · ${p.owner}` })),
  ];
  const statuses = loaded?.value?.statuses ?? [];
  const sprints = loaded?.value?.sprints ?? [];

  const projectField = (
    <div className={merge.field}>
      <span id="project-label">Projekt</span>
      <SelectField
        labelledBy="project-label"
        items={projectItems}
        value={value.projectId ?? NONE}
        onChange={(id) =>
          onChange({
            projectId: id || null,
            statusOptionId: null,
            sprintId: null,
          })
        }
        disabled={disabled}
        loading={loading}
      />
      {projectsError && (
        <span className={styles.fieldHint}>
          Projekte nicht ladbar: {projectsError}
        </span>
      )}
      {loaded?.error && (
        <span className={styles.fieldHint}>
          Felder nicht ladbar: {loaded.error}
        </span>
      )}
    </div>
  );

  const statusField = (
    <div className={merge.field}>
      <span id="status-label">Status</span>
      <SelectField
        labelledBy="status-label"
        items={[
          {
            value: NONE,
            label: "Kein Status",
          },
          ...statuses.map((s) => ({
            value: s.id,
            label: s.name,
            icon: (
              <span
                className={`${gh.statusDot} ${statusClass(s.color)}`}
                aria-hidden
              />
            ),
          })),
        ]}
        value={value.statusOptionId ?? NONE}
        onChange={(id) => onChange({ ...value, statusOptionId: id || null })}
        disabled={
          disabled || !value.projectId || !loaded || statuses.length === 0
        }
        loading={fieldsLoading}
      />
    </div>
  );

  const sprintField = (
    <div className={merge.field}>
      <span id="sprint-label">Sprint</span>
      <SelectField
        labelledBy="sprint-label"
        items={[
          {
            value: NONE,
            label:
              !value.projectId || !loaded || loaded.value?.sprintFieldId
                ? "Kein Sprint"
                : "Kein Sprint-Feld",
          },
          ...sprints.map((s) => ({
            value: s.id,
            label: s.current ? `${s.title} (aktuell)` : s.title,
            hint: sprintRange(s.startDate, s.duration),
          })),
        ]}
        value={value.sprintId ?? NONE}
        onChange={(id) => onChange({ ...value, sprintId: id || null })}
        disabled={
          disabled || !value.projectId || !loaded || sprints.length === 0
        }
        loading={fieldsLoading}
      />
    </div>
  );

  if (compact) {
    return (
      <div className={styles.row3}>
        {projectField}
        {statusField}
        {sprintField}
      </div>
    );
  }

  return (
    <>
      <div className={aside ? styles.row : undefined}>
        {projectField}
        {aside}
      </div>

      {/* Always shown (disabled without a project) so the dialog keeps its height. */}
      <div className={styles.row2}>
        {statusField}
        {sprintField}
      </div>
    </>
  );
}

function sprintRange(start: string, days: number) {
  const fmt = new Intl.DateTimeFormat("de", { day: "numeric", month: "short" });
  const from = new Date(`${start}T00:00:00`);
  const to = new Date(from.getTime() + (days - 1) * 86_400_000);
  return `${fmt.format(from)} – ${fmt.format(to)}`;
}

interface SelectItem {
  value: string;
  label: string;
  icon?: ReactNode;
  hint?: string;
}

export function SelectField({
  items,
  value,
  onChange,
  labelledBy,
  disabled,
  loading = false,
  placeholder,
  autoFocus,
}: {
  items: SelectItem[];
  value: string;
  onChange: (value: string) => void;
  labelledBy: string;
  disabled?: boolean;
  /** Skeleton in place of the value, select disabled. */
  loading?: boolean;
  /** Shown while `value` matches no item. */
  placeholder?: string;
  autoFocus?: boolean;
}) {
  const current = items.find((i) => i.value === value);
  return (
    <Select.Root
      items={items}
      value={current ? value : null}
      onValueChange={(v) => onChange((v as string | null) ?? NONE)}
      disabled={disabled || loading}
    >
      <Select.Trigger
        className={styles.selectTrigger}
        aria-labelledby={labelledBy}
        aria-busy={loading || undefined}
        autoFocus={autoFocus}
      >
        {loading ? (
          <FieldSkeleton width="55%" />
        ) : (
          <>
            {current?.icon}
            <Select.Value
              className={styles.selectValue}
              placeholder={placeholder}
            />
          </>
        )}
        <Select.Icon className={styles.selectIcon}>
          <ChevronDown />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Positioner
          className={styles.positioner}
          sideOffset={4}
          alignItemWithTrigger={false}
        >
          <Select.Popup className={styles.listPopup}>
            <Select.List>
              {items.map((item) => (
                <Select.Item
                  key={item.value}
                  value={item.value}
                  className={styles.option}
                >
                  {item.icon}
                  <Select.ItemText className={styles.optionText}>
                    {item.label}
                  </Select.ItemText>
                  {item.hint && (
                    <span className={styles.optionHint}>{item.hint}</span>
                  )}
                  <Select.ItemIndicator className={styles.optionCheck}>
                    <Check />
                  </Select.ItemIndicator>
                </Select.Item>
              ))}
            </Select.List>
          </Select.Popup>
        </Select.Positioner>
      </Select.Portal>
    </Select.Root>
  );
}

export function Check() {
  return (
    <svg
      viewBox="0 0 16 16"
      width="14"
      height="14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d="M3.5 8.5l3 3 6-7" />
    </svg>
  );
}

function ChevronDown() {
  return (
    <svg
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
      <path d="M4 6l4 4 4-4" />
    </svg>
  );
}
