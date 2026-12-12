import { createRoot } from "react-dom/client";
import { useCallback, useEffect, useMemo, useState } from "react";
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "./app/globals.css";
import layout from "./app/layout.module.css";
import { Navigation } from "./lib/navigation";
import { getOverview, invalidateOverview, type Overview } from "./lib/github";
import { getRecentRuns, type RecentRuns } from "./lib/ci";
import { AppTabs } from "./components/app-tabs";
import { HeaderSlot } from "./components/header-slot";
import { ProfileBadge } from "./app/github/profile-badge";
import { Toaster } from "./components/toaster";
import { Skeleton } from "./components/ui";
import { GithubOverview } from "./app/github/overview";
import { RunList } from "./app/actions/run-list";

function Gitboard() {
  const [tab, setTab] = useState("github");
  const [overview, setOverview] = useState<Overview>();
  const [runs, setRuns] = useState<RecentRuns>();
  const [error, setError] = useState<string>();
  const refresh = useCallback(async () => {
    try {
      await invalidateOverview();
      const data = await getOverview();
      setOverview(data);
      setError(undefined);
    } catch (e) {
      setError(String(e));
    }
  }, []);
  const navigation = useMemo(() => ({ refresh }), [refresh]);
  useEffect(() => { void refresh(); }, [refresh]);
  useEffect(() => {
    if (tab !== "actions") return;
    let active = true;
    getRecentRuns().then(
      (value) => { if (active) setRuns(value); },
      (e) => { if (active) setError(String(e)); }
    );
    return () => { active = false; };
  }, [tab]);
  function select(value: string) {
    if (value === tab) return;
    setError(undefined);
    setRuns(undefined);
    setTab(value);
    window.scrollTo(0, 0);
    if (value === "github") void refresh();
  }
  return (
    <Navigation.Provider value={navigation}>
      <Toaster>
        <header className={layout.header}>
          <div className={layout.inner}>
            <img className={layout.logo} src="./gitboard.png" width="26" height="26" alt="Gitboard" />
            <AppTabs active={tab} onChange={select} />
            <div className={layout.end}>
              <HeaderSlot className={layout.actions} />
              {overview && <ProfileBadge viewer={overview.viewer} />}
            </div>
          </div>
        </header>
        <main className={layout.main}>
          {error && <p role="alert">{error} <button onClick={() => window.location.reload()}>Erneut versuchen</button></p>}
          {tab === "github"
            ? overview && <GithubOverview overview={overview} />
            : runs && <RunList initial={runs} />}
          {!error && !(tab === "github" ? overview : runs) && <Skeleton lines={8} label="GitHub wird geladen" />}
        </main>
      </Toaster>
    </Navigation.Provider>
  );
}

createRoot(document.getElementById("root")!).render(<Gitboard />);
