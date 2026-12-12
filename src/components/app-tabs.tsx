"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { Tabs } from "@base-ui/react/tabs";
import styles from "./app-tabs.module.css";

/** Top-level tabs. Add an entry here and a matching route under src/app to add a tab. */
export const TABS = [
  { value: "github", label: "Todos", href: "/github" },
  { value: "actions", label: "Actions", href: "/actions" },
] as const;

export function AppTabs() {
  const pathname = usePathname();
  const active = TABS.find((t) => pathname.startsWith(t.href))?.value ?? null;

  return (
    <Tabs.Root value={active}>
      <Tabs.List className={styles.list}>
        {TABS.map((tab) => (
          <Tabs.Tab
            key={tab.value}
            value={tab.value}
            nativeButton={false}
            render={<Link href={tab.href} />}
            className={styles.tab}
          >
            {tab.label}
          </Tabs.Tab>
        ))}
        <Tabs.Indicator className={styles.indicator} renderBeforeHydration />
      </Tabs.List>
    </Tabs.Root>
  );
}
