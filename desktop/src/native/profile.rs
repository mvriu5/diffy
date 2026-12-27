use super::*;
mod activity;
mod charts;
mod page;
pub(super) const PAGE: usize = 1;
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Chart {
    #[default]
    Calendar,
    Weekdays,
    Trend,
    Months,
}

use time::{Date, OffsetDateTime};

pub(super) const CACHE_KEY: &str = "profile-calendar-v1";
const REFRESH_SECONDS: i64 = 300;

#[derive(Default)]
pub(super) struct State {
    pub snapshot: Option<Arc<Snapshot>>,
    pub error: Option<&'static str>,
    loading: bool,
    chart: Chart,
    folded: HashSet<String>,
    logout_error: Option<&'static str>,
    repos: activity::Repos,
    commits: activity::Commits,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Snapshot {
    pub login: String,
    pub days: BTreeMap<String, u64>,
    updated: i64,
}

fn day_commits(day: &str, request: impl FnOnce(V) -> Result<V>) -> Result<String> {
    let reply = request(json!({
        "query":"query DayCommits($from:DateTime!,$to:DateTime!){viewer{contributionsCollection(from:$from,to:$to){totalCommitContributions}}}",
        "variables":{"from":format!("{day}T00:00:00Z"),"to":format!("{day}T23:59:59Z")}
    }))?;
    let count = reply["data"]["viewer"]["contributionsCollection"]["totalCommitContributions"]
        .as_u64()
        .ok_or("Commit count unavailable")?;
    Ok(format!(
        "{count} commit{}",
        if count == 1 { "" } else { "s" }
    ))
}
pub(super) fn day_tip(
    owner: &gpui::WeakEntity<Board>,
    date: String,
    count: u64,
    cx: &mut App,
) -> gpui::AnyView {
    let key = format!("day-commits:{date}:{count}");
    let known = owner.upgrade().and_then(|b| {
        let state = &b.read(cx).profile.commits;
        let (last, _) = state.days.last()?;
        let date = Date::parse(
            &date,
            &time::format_description::well_known::Iso8601::DEFAULT,
        )
        .ok()?;
        let index = usize::try_from((*last - date).whole_days()).ok()?;
        state.days.iter().rev().nth(index).map(|(_, n)| *n)
    });
    let title = format!(
        "{date} · {count} contribution{}",
        if count == 1 { "" } else { "s" }
    );
    if let Some(n) = known.or((count == 0).then_some(0)) {
        return cx
            .new(|_| {
                ReviewTip(
                    title,
                    format!("{n} commit{}", if n == 1 { "" } else { "s" }),
                    FG,
                )
            })
            .into();
    }
    tips::load_tip(
        owner,
        &key,
        title,
        "Loading …".into(),
        FG,
        move |api| day_commits(&date, |body| api.json("/graphql", Some(body))),
        cx,
    )
}
fn start(today: Date) -> Date {
    today - time::Duration::days(364)
}

impl Snapshot {
    fn date(&self) -> Option<Date> {
        OffsetDateTime::from_unix_timestamp(self.updated)
            .ok()
            .map(|t| t.date())
    }

    fn fresh(&self, now: OffsetDateTime) -> bool {
        self.date() == Some(now.date())
            && (0..REFRESH_SECONDS).contains(&(now.unix_timestamp() - self.updated))
    }

    pub fn first_weekday(&self) -> usize {
        self.date()
            .map_or(0, |d| start(d).weekday().number_days_from_sunday() as usize)
    }
}

fn refresh(
    previous: Option<&Snapshot>,
    now: OffsetDateTime,
    request: impl FnOnce(V) -> Result<V>,
) -> Result<Snapshot> {
    let today = now.date();
    let first = start(today);
    // Include the last cached date so contributions after the last visit are counted.
    let from = previous
        .and_then(Snapshot::date)
        .filter(|date| (first..=today).contains(date))
        .unwrap_or(first);
    let response = request(json!({
        "query": "query Profile($from:DateTime!){ viewer {login contributionsCollection(from:$from){contributionCalendar{weeks{contributionDays{date contributionCount}}}}}}",
        "variables":{"from":format!("{from}T00:00:00Z")}
    }))?;
    let user = &response["data"]["viewer"];
    let login = text(user, "login");
    let invalid = "Could not update contribution history.";
    if login.is_empty()
        || !response["errors"].is_null()
        || previous.is_some_and(|p| !p.login.eq_ignore_ascii_case(login))
    {
        return Err(invalid);
    }
    let mut days = previous.map(|p| p.days.clone()).unwrap_or_default();
    let first_key = first.to_string();
    let from_key = from.to_string();
    days.retain(|date, _| date >= &first_key && date < &from_key);
    let last_key = today.to_string();
    for week in nodes(&user["contributionsCollection"]["contributionCalendar"]["weeks"]) {
        for day in nodes(&week["contributionDays"]) {
            let date = text(day, "date");
            if date < from_key.as_str() || date > last_key.as_str() {
                continue;
            }
            days.insert(
                date.to_owned(),
                day["contributionCount"].as_u64().ok_or(invalid)?,
            );
        }
    }
    if days.len() != 365 || !days.contains_key(&last_key) {
        return Err(invalid);
    }
    Ok(Snapshot {
        login: login.to_owned(),
        days,
        updated: now.unix_timestamp(),
    })
}

impl Board {
    pub(super) fn load_profile(&mut self, force: bool, cx: &mut Context<Self>) {
        self.profile.logout_error = None;
        if self.local_profile() {
            return;
        }
        self.load_profile_repos(false, force, cx);
        self.warm_statistics(force, cx);
    }
    pub(super) fn warm_statistics(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        self.load_profile_commits(force, cx);
        cx.notify();
        let now = OffsetDateTime::now_utc();
        if self.profile.loading
            || !force && self.profile.snapshot.as_ref().is_some_and(|s| s.fresh(now))
        {
            return;
        }
        self.profile.loading = true;
        self.profile.error = None;
        let previous = self.profile.snapshot.clone();
        let login = text(&self.data.viewer, "login").to_owned();
        cx.spawn(async move |this, cx| {
            let current = |b: &Board| b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api));
            let previous = if previous.is_none() && !force {
                let reader = api.clone();
                let cached = cx
                    .background_spawn(async move {
                        let bytes = reader.cache.as_ref()?.recent(CACHE_KEY, 90 * 86400)?;
                        serde_json::from_slice::<Snapshot>(&bytes)
                            .ok()
                            .filter(|s| {
                                s.login.eq_ignore_ascii_case(&login)
                                    && s.days.len() == 365
                                    && s.date().is_some()
                            })
                            .map(Arc::new)
                    })
                    .await;
                let done = this.update(cx, |b, cx| {
                    if !current(b) {
                        return true;
                    }
                    b.profile.snapshot = cached.clone();
                    b.profile.loading = !cached.as_ref().is_some_and(|s| s.fresh(now));
                    cx.notify();
                    !b.profile.loading
                });
                if !matches!(done, Ok(false)) {
                    return;
                }
                cached
            } else {
                previous
            };
            let client = api.clone();
            let result = cx
                .background_spawn(async move {
                    let next = refresh(
                        if force { None } else { previous.as_deref() },
                        now,
                        |body| client.json("/graphql", Some(body)),
                    )?;
                    if let Some(db) = &client.cache
                        && let Ok(bytes) = serde_json::to_vec(&next)
                    {
                        db.save(CACHE_KEY, &bytes);
                    }
                    Ok::<_, &'static str>(Arc::new(next))
                })
                .await;
            let _ = this.update(cx, |b, cx| {
                if !current(b) {
                    return;
                }
                b.profile.loading = false;
                match result {
                    Ok(next) => b.profile.snapshot = Some(next),
                    Err(e) => b.profile.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    #[test]
    fn commits_are_scoped_to_one_day() {
        let text=day_commits("2026-03-16",|request|{
            assert_eq!(request["variables"]["from"],"2026-03-16T00:00:00Z");
            assert_eq!(request["variables"]["to"],"2026-03-16T23:59:59Z");
            Ok(json!({"data":{"viewer":{"contributionsCollection":{"totalCommitContributions":1}}}}))
        }).unwrap();
        assert_eq!(text, "1 commit");
        assert!(day_commits("2026-03-16", |_| Ok(json!({}))).is_err());
    }
    fn response(start: Date, count: i64, value: u64) -> V {
        let days = (0..count)
            .map(|i| {
                json!({
                    "date":(start + Duration::days(i)).to_string(),
                    "contributionCount":value
                })
            })
            .collect::<Vec<_>>();
        json!({"data":{"viewer":{"login":"me","contributionsCollection":{
            "contributionCalendar":{"weeks":[{"contributionDays":days}]}
        }}}})
    }

    #[test]
    fn reopens_cached_calendar_and_only_replaces_today() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(20000);
        let full = refresh(None, now, |_| Ok(response(start(now.date()), 365, 1))).unwrap();
        let cache: Snapshot = serde_json::from_slice(&serde_json::to_vec(&full).unwrap()).unwrap();
        assert!(cache.fresh(now + Duration::minutes(4)));
        let later = now + Duration::minutes(5);
        assert!(!cache.fresh(later));
        let next = refresh(Some(&cache), later, |req| {
            assert_eq!(
                req["variables"]["from"],
                format!("{}T00:00:00Z", now.date())
            );
            Ok(response(now.date(), 1, 7))
        })
        .unwrap();
        assert_eq!(next.days.values().sum::<u64>(), 371);
        assert!(refresh(Some(&next), later, |_| Ok(response(now.date(), 0, 0))).is_err());
    }

    #[test]
    fn rollover_rechecks_last_day_and_expires_oldest_days() {
        let midnight = OffsetDateTime::UNIX_EPOCH + Duration::days(20000);
        let before = midnight - Duration::seconds(1);
        let first = start(before.date());
        let cache = refresh(None, before, |_| Ok(response(first, 365, 1))).unwrap();
        assert!(!cache.fresh(midnight));
        let next = refresh(Some(&cache), midnight + Duration::days(1), |req| {
            assert_eq!(
                req["variables"]["from"],
                format!("{}T00:00:00Z", before.date())
            );
            Ok(response(before.date(), 3, 2))
        })
        .unwrap();
        assert!(!next.days.contains_key(&first.to_string()));
        assert_eq!(next.days.values().sum::<u64>(), 368);
    }
}
