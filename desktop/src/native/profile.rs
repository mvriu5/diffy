use super::*;
use time::{Date, OffsetDateTime};

pub(super) const CACHE_KEY: &str = "profile-calendar-v1";
const REFRESH_SECONDS: i64 = 300;

#[derive(Default)]
pub(super) struct State {
    pub snapshot: Option<Arc<Snapshot>>,
    pub error: Option<&'static str>,
    loading: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Snapshot {
    pub login: String,
    pub name: Option<String>,
    pub url: String,
    pub days: BTreeMap<String, u64>,
    updated: i64,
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
        "query": "query Profile($from:DateTime!){ viewer {login name url contributionsCollection(from:$from){contributionCalendar{weeks{contributionDays{date contributionCount}}}}}}",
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
        name: user["name"].as_str().map(str::to_owned),
        url: text(user, "url").to_owned(),
        days,
        updated: now.unix_timestamp(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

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

impl Board {
    pub(super) fn open_profile(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        self.panel = "profile".into();
        self.panel_error = None;
        self.request_id += 1;
        let now = OffsetDateTime::now_utc();
        if self.profile.loading || self.profile.snapshot.as_ref().is_some_and(|s| s.fresh(now)) {
            return;
        }
        self.profile.loading = true;
        self.profile.error = None;
        let previous = self.profile.snapshot.clone();
        cx.spawn(async move |this, cx| {
            let current = |b: &Board| b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api));
            let previous = if previous.is_none() {
                let reader = api.clone();
                let cached = cx
                    .background_spawn(async move {
                        let bytes = reader.cache.as_ref()?.recent(CACHE_KEY, 7 * 86400)?;
                        serde_json::from_slice::<Snapshot>(&bytes)
                            .ok()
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
                    let next = refresh(previous.as_deref(), now, |body| {
                        client.json("/graphql", Some(body))
                    })?;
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
