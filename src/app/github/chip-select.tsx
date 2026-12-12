"use client";

import type { ReactNode } from "react";
import { Combobox } from "@base-ui/react/combobox";
import { SkeletonField } from "@/components/ui";
import { Check } from "./project-picker";
import merge from "./merge.module.css";
import styles from "./create-pr.module.css";

/**
 * Searchable multi-select whose choices show as removable chips (assignees,
 * reviewers, blocking issues).
 */
export function ChipSelect<T>({
  id,
  label,
  items,
  value,
  onChange,
  getKey,
  getLabel,
  renderItem,
  renderChip,
  placeholder,
  empty,
  disabled,
  loading = false,
}: {
  id: string;
  label: ReactNode;
  items: T[];
  value: T[];
  onChange: (value: T[]) => void;
  getKey: (item: T) => string;
  /** Text searched and read out. */
  getLabel: (item: T) => string;
  renderItem?: (item: T) => ReactNode;
  renderChip?: (item: T) => ReactNode;
  placeholder: string;
  empty: string;
  disabled?: boolean;
  /** Choices still loading: skeleton in the field. */
  loading?: boolean;
}) {
  return (
    <div className={merge.field}>
      <span id={`${id}-label`}>{label}</span>
      <Combobox.Root
        items={items}
        multiple
        value={value}
        onValueChange={(next) => onChange(next as T[])}
        itemToStringLabel={getLabel}
        isItemEqualToValue={(a: T, b: T) => getKey(a) === getKey(b)}
        disabled={disabled || loading}
      >
        <SkeletonField loading={loading} width="40%">
          <Combobox.InputGroup className={styles.chipsGroup}>
            <Combobox.Chips className={styles.chips}>
              {value.map((item) => (
                <Combobox.Chip
                  key={getKey(item)}
                  className={styles.chip}
                  aria-label={getLabel(item)}
                >
                  {renderChip ? renderChip(item) : getLabel(item)}
                  <Combobox.ChipRemove
                    className={styles.chipRemove}
                    aria-label={`${getLabel(item)} entfernen`}
                  >
                    <svg
                      viewBox="0 0 16 16"
                      width="12"
                      height="12"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.5"
                      strokeLinecap="round"
                      aria-hidden
                    >
                      <path d="M4 4l8 8M12 4l-8 8" />
                    </svg>
                  </Combobox.ChipRemove>
                </Combobox.Chip>
              ))}
              <Combobox.Input
                className={styles.chipsInput}
                placeholder={loading || value.length > 0 ? "" : placeholder}
                aria-labelledby={`${id}-label`}
              />
            </Combobox.Chips>
          </Combobox.InputGroup>
        </SkeletonField>
        <Combobox.Portal>
          <Combobox.Positioner className={styles.positioner} sideOffset={4}>
            <Combobox.Popup className={styles.listPopup}>
              <Combobox.Empty className={styles.empty}>{empty}</Combobox.Empty>
              <Combobox.List>
                {(item: T) => (
                  <Combobox.Item
                    key={getKey(item)}
                    value={item}
                    className={styles.option}
                  >
                    {renderItem ? (
                      renderItem(item)
                    ) : (
                      <span className={styles.optionText}>
                        {getLabel(item)}
                      </span>
                    )}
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
  );
}
