import { connection } from "next/server";
import { redirect } from "next/navigation";
import { getOverview, MissingTokenError, type Overview } from "@/lib/github";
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
import { EmptyState } from "@/components/ui";
import { ExpandProvider, RepoSection, ReviewSection } from "./repo-section";
import styles from "./github.module.css";

export async function GithubOverview() {
  await connection();

  let overview: Overview;
  try {
    overview = await getOverview();
  } catch (error) {
    // Session gone or token revoked at GitHub: sign in again.
    if (error instanceof MissingTokenError) redirect("/login?next=/github");
    return (
      <div className={styles.notice}>
        <strong>GitHub konnte nicht geladen werden.</strong>
        <p>{error instanceof Error ? error.message : String(error)}</p>
      </div>
    );
  }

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
      <ExpandProvider>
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
          <HeaderActions>
            <RateBadge />
            <NotificationsButton />
            <NewIssueButton />
            <RefreshButton />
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
