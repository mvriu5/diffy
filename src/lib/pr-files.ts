import { restGet } from "./github-rest";

export interface PrFile {
  filename: string;
  previousFilename: string | null;
  status: "added" | "removed" | "modified" | "renamed" | "copied" | "changed" | "unchanged";
  additions: number;
  deletions: number;
  /** Unified diff hunks; null for binary files or diffs GitHub considers too large. */
  patch: string | null;
  url: string;
}

const PER_PAGE = 100;
const MAX_PAGES = 3; // GitHub lists at most 3000 files; 300 is plenty for a review glance

interface RawFile {
  filename: string;
  previous_filename?: string;
  status: PrFile["status"];
  additions: number;
  deletions: number;
  patch?: string;
  blob_url: string;
}

/** Changed files of a PR with their diffs (REST, ETag-cached: unchanged lists cost nothing). */
export async function getPrFiles(repo: string, number: number): Promise<{ files: PrFile[]; truncated: boolean }> {
  const files: PrFile[] = [];
  let truncated = false;
  for (let page = 1; page <= MAX_PAGES; page++) {
    const { data } = await restGet<RawFile[]>(`/repos/${repo}/pulls/${number}/files?per_page=${PER_PAGE}&page=${page}`);
    for (const f of data) {
      files.push({
        filename: f.filename,
        previousFilename: f.previous_filename ?? null,
        status: f.status,
        additions: f.additions,
        deletions: f.deletions,
        patch: f.patch ?? null,
        url: f.blob_url,
      });
    }
    if (data.length < PER_PAGE) break;
    if (page === MAX_PAGES) truncated = true;
  }
  return { files, truncated };
}
