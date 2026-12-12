import { connection } from "next/server";
import { localTokenMode } from "@/lib/auth/config";
import { getViewer } from "@/lib/github";
import { ProfileBadge } from "@/app/github/profile-badge";

/** Signed-in GitHub user, right in the header bar on every page. */
export async function HeaderProfile() {
  await connection();
  // Not signed in or GitHub unreachable: the page itself says so.
  const viewer = await getViewer().catch(() => null);
  return viewer && <ProfileBadge viewer={viewer} canSignOut={!localTokenMode() && !process.env.GITBOARD_WINDOW_KEY} />;
}
