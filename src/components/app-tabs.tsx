import { Tabs } from "@base-ui/react/tabs";
import styles from "./app-tabs.module.css";

export const TABS = [
  { value: "github", label: "Todos", href: "/github" },
  { value: "actions", label: "Actions", href: "/actions" },
] as const;

export function AppTabs({active,onChange}: {active:string; onChange:(tab:string)=>void}) {
  return (
    <Tabs.Root value={active} onValueChange={(value) => onChange(String(value))}>
      <Tabs.List className={styles.list}>
        {TABS.map((tab) => (
          <Tabs.Tab
            key={tab.value}
            value={tab.value}
            className={styles.tab}
          >
            <span className={styles.label}>{tab.label}</span>
          </Tabs.Tab>
        ))}
        <Tabs.Indicator className={styles.indicator} />
      </Tabs.List>
    </Tabs.Root>
  );
}
