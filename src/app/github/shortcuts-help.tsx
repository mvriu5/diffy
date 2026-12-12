"use client";

import { useEffect, useState } from "react";
import { Dialog } from "@base-ui/react/dialog";
import { Button, CloseIcon } from "@/components/ui";
import merge from "./merge.module.css";
import styles from "./shortcuts.module.css";

const GROUPS: { title: string; keys: [string[], string][] }[] = [
  {
    title: "Liste",
    keys: [
      [["W"], "Vorherige Zeile"],
      [["S"], "Nächste Zeile"],
      [["Enter"], "Zeile auf- oder zuklappen"],
      [["O"], "Auf GitHub öffnen"],
      [["N"], "Neues Issue"],
    ],
  },
  {
    title: "Review",
    keys: [
      [["Umschalt", "Klick"], "Zeilenbereich kommentieren"],
      [["Strg", "Enter"], "Kommentar hinzufügen oder abschicken"],
      [["Esc"], "Eingabe abbrechen"],
    ],
  },
  {
    title: "Allgemein",
    keys: [
      [["?"], "Diese Übersicht"],
      [["Esc"], "Dialog oder Menü schließen"],
    ],
  },
];

/** "?" opens a list of the keyboard shortcuts; also reachable from the keyboard icon in the summary. */
export function ShortcutsHelp() {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== "?" || event.ctrlKey || event.metaKey || event.altKey) return;
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest("input, textarea, select, [contenteditable='true']")) return;
      if (document.querySelector("[role='dialog'][data-open]")) return;
      event.preventDefault();
      setOpen(true);
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  return (
    <Dialog.Root open={open} onOpenChange={setOpen}>
      <Dialog.Trigger
        render={<Button variant="icon" aria-label="Tastenkürzel (?)" title="Tastenkürzel (?)" />}
      >
        <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" aria-hidden>
          <rect x="1.5" y="4" width="13" height="8.5" rx="1.5" />
          <path d="M4 7h.01M6.5 7h.01M9 7h.01M11.5 7h.01M5 10h6" />
        </svg>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className={merge.backdrop} />
        <Dialog.Popup className={`${merge.popup} ${styles.popup}`}>
          <div className={styles.head}>
            <Dialog.Title className={merge.title}>Tastenkürzel</Dialog.Title>
            <Dialog.Close render={<Button variant="icon" aria-label="Schließen" />}>
              <CloseIcon />
            </Dialog.Close>
          </div>
          {GROUPS.map((group) => (
            <section key={group.title} className={styles.group}>
              <h3 className={styles.groupTitle}>{group.title}</h3>
              <dl className={styles.list}>
                {group.keys.map(([keys, label]) => (
                  <div key={label} className={styles.row}>
                    <dt className={styles.label}>{label}</dt>
                    <dd className={styles.keys}>
                      {keys.map((k) => (
                        <kbd key={k} className={styles.kbd}>
                          {k}
                        </kbd>
                      ))}
                    </dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
