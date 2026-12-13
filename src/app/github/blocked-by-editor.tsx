import { useState, type ReactNode } from "react";
import { useRouter } from "@/lib/navigation";
import { Popover } from "@base-ui/react/popover";
import { Tooltip } from "@base-ui/react/tooltip";
import type { Item } from "@/lib/github";
import type { IssueOption } from "@/lib/issue-links";
import { updateBlockedByAction } from "./actions";
import { IssuePicker } from "./issue-picker";
import styles from "./github.module.css";

function fromItem(item: Item): IssueOption[] {
  return item.blockedBy.map((b) => ({ id: b.id, number: b.number, title: b.title, repo: b.repo }));
}

/**
 * "Blocked by" right in the row, like the status chip: the blocked icon (or, on
 * hover, a faint one to add the first blocker) opens a popover to pick issues.
 * Each change is saved right away.
 */
export function BlockedByMenu({ item, icon, summary }: { item: Item; icon: ReactNode; summary: ReactNode }) {
  const router = useRouter();
  const [open, setOpen] = useState(false);
  const [value, setValue] = useState<IssueOption[]>(() => fromItem(item));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const blocked = item.blockedBy.length > 0;
  const labelId = `blocked-by-${item.id}`;

  async function change(next: IssueOption[]) {
    const before = value;
    const add = next.filter((n) => !before.some((b) => b.id === n.id)).map((n) => n.id);
    const remove = before.filter((b) => !next.some((n) => n.id === b.id)).map((b) => b.id);
    if (add.length + remove.length === 0) return;
    setValue(next);
    setSaving(true);
    setError(null);
    const result = await updateBlockedByAction({ issueId: item.id, add, remove });
    setSaving(false);
    if ("error" in result || result.failures.length > 0) {
      setValue(before);
      setError("error" in result ? result.error : result.failures.join(" · "));
      if ("error" in result) return;
    }
    // Row icon and tooltip follow the new links.
    router.refresh();
  }

  const trigger = (
    <Popover.Trigger
      className={`${styles.blockedTrigger} ${blocked ? "" : styles.blockedAdd}`}
      aria-label={blocked ? "Blocker bearbeiten" : "Blocker hinzufügen"}
    >
      {icon}
    </Popover.Trigger>
  );

  return (
    <Popover.Root
      open={open}
      onOpenChange={(next) => {
        // Fresh from the row each time, so changes from elsewhere show up.
        if (next) {
          setValue(fromItem(item));
          setError(null);
        }
        setOpen(next);
      }}
    >
      {/* Same element either way, so the popover keeps its anchor; the tooltip lists the blockers. */}
      <Tooltip.Root disabled={!blocked || open}>
        <Tooltip.Trigger render={<span />} className={styles.hintTrigger}>
          {trigger}
        </Tooltip.Trigger>
        <Tooltip.Portal>
          <Tooltip.Positioner side="top" sideOffset={8} className={styles.tooltipPositioner}>
            <Tooltip.Popup className={styles.tooltip}>{summary}</Tooltip.Popup>
          </Tooltip.Positioner>
        </Tooltip.Portal>
      </Tooltip.Root>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} className={styles.menuPositioner}>
          <Popover.Popup className={`${styles.menuPopup} ${styles.blockedPopup}`}>
            <div id={labelId} className={styles.menuLabel}>
              Blockiert durch
            </div>
            <div className={styles.blockedPopupBody}>
              <IssuePicker
                repo={item.repo}
                value={value}
                onChange={change}
                excludeId={item.id}
                disabled={saving}
                labelledBy={labelId}
                placeholder="Issue suchen oder owner/repo#123…"
                openOnMount
              />
              {error && <p className={styles.blockedEditorError}>{error}</p>}
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
