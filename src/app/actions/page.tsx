import { Suspense } from "react";
import type { Metadata } from "next";
import { connection } from "next/server";
import { getRecentRuns } from "@/lib/ci";
import { Skeleton } from "@/components/ui";
import { RunList } from "./run-list";
import styles from "./actions.module.css";

export const metadata: Metadata = { title: "Actions · Dashboard" };

export default function ActionsPage() {
  return (
    <Suspense fallback={<Skeleton lines={8} label="Workflow-Runs laden" />}>
      <Runs />
    </Suspense>
  );
}

async function Runs() {
  await connection();
  const result = await getRecentRuns().then(
    (runs) => ({ runs }),
    (error: unknown) => ({ error: error instanceof Error ? error.message : String(error) }),
  );
  if ("error" in result) {
    return <div className={styles.note}>Workflow-Runs konnten nicht geladen werden: {result.error}</div>;
  }
  return <RunList initial={result.runs} />;
}
