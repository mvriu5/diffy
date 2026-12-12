import { Suspense } from "react";
import type { Metadata } from "next";
import { GithubOverview } from "./overview";
import styles from "./github.module.css";

export const metadata: Metadata = { title: "Todos · Dashboard" };

export default function GithubPage() {
  return (
    <Suspense fallback={<Skeleton />}>
      <GithubOverview />
    </Suspense>
  );
}

function Skeleton() {
  return (
    <div className={styles.skeleton} aria-busy="true" aria-label="Lädt">
      {[0, 1, 2].map((i) => (
        <div key={i} className={styles.skeletonBlock} />
      ))}
    </div>
  );
}
