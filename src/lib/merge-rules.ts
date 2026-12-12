/**
 * The single rule for "may this PR be merged from the dashboard?", used by the merge
 * button (for its disabled state and reason) and re-checked on the server before merging.
 * Only fully green PRs qualify.
 */
export interface MergeRuleInput {
  state: "OPEN" | "CLOSED" | "MERGED";
  isDraft: boolean;
  hasConflicts: boolean;
  reviewDecision: "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | null;
  checks: "success" | "failure" | "pending" | null;
  mergeStateStatus: "BEHIND" | "BLOCKED" | "CLEAN" | "DIRTY" | "DRAFT" | "HAS_HOOKS" | "UNKNOWN" | "UNSTABLE" | null;
}

/** Null when the PR may be merged, otherwise the reason it may not. */
export function mergeBlockedReason(pr: MergeRuleInput): string | null {
  if (pr.state !== "OPEN") return "Der Pull Request ist nicht mehr offen.";
  if (pr.isDraft) return "Entwürfe können nicht gemergt werden.";
  if (pr.hasConflicts || pr.mergeStateStatus === "DIRTY") return "Es gibt Merge-Konflikte.";
  if (pr.reviewDecision === "CHANGES_REQUESTED") return "Es wurden Änderungen angefragt.";
  if (pr.checks === "failure") return "Die Pipeline ist fehlgeschlagen.";
  if (pr.checks === "pending") return "Die Pipeline läuft noch.";
  if (pr.checks === null) return "Es gibt keine Pipeline-Ergebnisse.";
  if (pr.mergeStateStatus === "BEHIND") return "Der Branch ist nicht auf dem neuesten Stand.";
  if (pr.mergeStateStatus === "BLOCKED") {
    return pr.reviewDecision === "REVIEW_REQUIRED"
      ? "Es fehlt noch eine erforderliche Freigabe."
      : "Durch Branch-Schutzregeln blockiert.";
  }
  if (pr.mergeStateStatus === "UNSTABLE") return "Nicht alle Checks sind grün.";
  if (pr.mergeStateStatus !== "CLEAN" && pr.mergeStateStatus !== "HAS_HOOKS") {
    return "GitHub prüft die Mergebarkeit noch.";
  }
  return null;
}
