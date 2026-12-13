import type { Overview } from "@/lib/github";
import { HeaderActions } from "@/components/header-slot";
import { NewIssueButton } from "./create-issue-dialog";
import { NotificationsButton } from "./notifications-button";
import { LiveProvider, type TrackedItem } from "./live";
import { ProjectStatusProvider } from "./project-status";
import { Notices } from "./notices";
import { RateBadge } from "./rate-badge";
import { RefreshButton } from "./refresh-button";
import { ShortcutsHelp } from "./shortcuts-help";
import { FilterButton, FilterEmpty } from "./summary-filter";
import { Bone, EmptyState } from "@/components/ui";
import { ExpandProvider, RepoSection, ReviewSection } from "./repo-section";
import styles from "./github.module.css";

export function GithubOverview({overview}: {overview: Overview}) {
  if (overview.repos.length === 0 && overview.reviewRequests.length === 0) {
    return (
      <EmptyState
        title="Nichts zu tun"
        hint="Dir sind keine offenen Issues oder Pull Requests zugewiesen, und niemand wartet auf dein Review."
      />
    );
  }

  // Everything the live stream watches: all PRs and issues on the page.
  const tracked = new Map<string, TrackedItem>();
  for (const i of overview.reviewRequests)
    tracked.set(i.id, {
      id: i.id,
      kind: i.kind,
      title: i.title,
      repo: i.repo,
      url: i.url,
      review: true,
    });
  for (const i of overview.repos.flatMap((r) =>
    r.groups.flatMap((g) => [g.primary, ...g.linked]),
  )) {
    tracked.set(i.id, {
      id: i.id,
      kind: i.kind,
      title: i.title,
      repo: i.repo,
      url: i.url,
      review: false,
    });
  }

  return (
    <LiveProvider items={[...tracked.values()]} login={overview.login}>
      {overview.staleError && (
        <div className={styles.staleNotice}>
          {overview.staleError} Angezeigt wird der Stand von{" "}
          {new Intl.DateTimeFormat("de", {
            hour: "2-digit",
            minute: "2-digit",
          }).format(overview.loadedAt)}{" "}
          Uhr.
        </div>
      )}
      <Notices />
      <ExpandProvider rowCount={overview.reviewRequests.length + overview.repos.reduce(
        (count, repo) => count + repo.groups.reduce((n, group) => n + 1 + group.linked.length, 0), 0,
      )}>
        <div className={styles.summary}>
          <FilterButton value="issues">
            {plural(overview.totalIssues, "Issue", "Issues")}
          </FilterButton>
          <span className={styles.dot}>·</span>
          <FilterButton value="prs">
            {plural(overview.totalPrs, "Pull Request", "Pull Requests")}
          </FilterButton>
          <span className={styles.dot}>·</span>
          <FilterButton value="reviews">
            {plural(overview.reviewRequests.length, "Review", "Reviews")}
          </FilterButton>
          <span className={styles.pageActions}>
            <NewIssueButton />
            <RefreshButton />
          </span>
          <HeaderActions>
            <RateBadge />
            <NotificationsButton />
            <ShortcutsHelp />
          </HeaderActions>
        </div>
        <ProjectStatusProvider>
          <div className={styles.repos}>
            {overview.reviewRequests.length > 0 && (
              <ReviewSection items={overview.reviewRequests} />
            )}
            {overview.repos.map((repo) => (
              <RepoSection key={repo.name} repo={repo} />
            ))}
            <FilterEmpty
              counts={{
                issues: overview.totalIssues,
                prs: overview.totalPrs,
                reviews: overview.reviewRequests.length,
              }}
            />
          </div>
        </ProjectStatusProvider>
      </ExpandProvider>
    </LiveProvider>
  );
}

function plural(n: number, one: string, many: string) {
  return `${n} ${n === 1 ? one : many}`;
}

/** Title widths of the placeholder rows; fixed so the skeleton does not jump between renders. */
const ROW_TITLES = ["62%", "48%", "71%", "55%", "40%", "66%", "52%"];
const SKELETON_REPOS = [
  { name: 150, rows: 4, counts: [56, 44] },
  { name: 118, rows: 3, counts: [56, 44] },
  { name: 170, rows: 2, counts: [44] },
];

/**
 * The overview while it loads: summary line, then repository cards with item rows,
 * built from the same classes as the real list so the page does not shift on arrival.
 */
export function OverviewSkeleton() {
  let row = 0;
  return (
    <div aria-busy="true" aria-label="GitHub wird geladen">
      <div className={`${styles.summary} ${styles.skeletonSummary}`}>
        <Bone width={58} height={12} />
        <span className={styles.dot}>·</span>
        <Bone width={104} height={12} />
        <span className={styles.dot}>·</span>
        <Bone width={66} height={12} />
        <span className={styles.pageActions}>
          <Bone width={28} height={28} radius={6} />
          <Bone width={28} height={28} radius={6} />
        </span>
      </div>
      <div className={styles.repos}>
        {SKELETON_REPOS.map((repo, r) => (
          <div key={r} className={styles.repo}>
            <div className={`${styles.repoTrigger} ${styles.skeletonStatic}`} data-panel-open="">
              <Bone width={12} height={12} radius={3} />
              <span className={styles.skeletonTitle}>
                <Bone width={repo.name} height={13} />
              </span>
              <span className={styles.repoCounts}>
                {repo.counts.map((w, i) => (
                  <Bone key={i} width={w} height={11} />
                ))}
              </span>
            </div>
            <ul className={styles.groups}>
              {Array.from({ length: repo.rows }, (_, i) => (
                <li key={i} className={styles.group}>
                  <ItemRowSkeleton title={ROW_TITLES[row++ % ROW_TITLES.length]} status={(r + i) % 3 !== 2} checks={(r + i) % 2 === 0} />
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </div>
  );
}

/** One list row: state icon, "#123 Title", then the fixed meta columns (status · hints · CI · chevron). */
function ItemRowSkeleton({ title, status, checks }: { title: string; status: boolean; checks: boolean }) {
  return (
    <div className={`${styles.item} ${styles.skeletonStatic}`}>
      <Bone width={16} circle />
      <span className={styles.itemTitleWrap}>
        <span className={styles.skeletonTitle}>
          <Bone width={30} height={12} />
          <Bone width={title} height={12} />
        </span>
      </span>
      <span className={styles.itemMeta}>
        <span className={styles.colStatus}>{status && <Bone width={86} height={20} radius={999} />}</span>
        <span className={styles.colHints} />
        <span className={styles.checks}>{checks && <Bone width={8} circle />}</span>
        <span className={styles.expand}>
          <Bone width={12} height={12} radius={3} />
        </span>
      </span>
    </div>
  );
}
