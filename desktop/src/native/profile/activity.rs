use super::*;
use time::Duration;

#[derive(Default)]
pub(super) struct Repos {
    pub name: String,
    pub items: Vec<V>,
    pub total: usize,
    pub next: Option<String>,
    pub loading: bool,
    pub error: Option<&'static str>,
    pub updated: Option<OffsetDateTime>,
    pub retry_more: bool,
}
#[derive(Default)]
pub(super) struct Commits {
    pub days: Vec<(Date, u64)>,
    pub loading: bool,
    pub error: Option<&'static str>,
    pub updated: Option<OffsetDateTime>,
}
fn recent(updated: Option<OffsetDateTime>, now: OffsetDateTime) -> bool {
    updated.is_some_and(|at| {
        at.date() == now.date() && (0..REFRESH_SECONDS).contains(&(now - at).whole_seconds())
    })
}

const REPOS: &str = r#"query ProfileRepos($after:String){
 viewer {login name repositories(first:30,after:$after,ownerAffiliations:[OWNER,COLLABORATOR,ORGANIZATION_MEMBER],orderBy:{field:PUSHED_AT,direction:DESC}){
 totalCount pageInfo{hasNextPage endCursor}
 nodes{nameWithOwner owner{__typename} isPrivate isArchived isFork pushedAt stargazerCount primaryLanguage{name color}}
 }}
}"#;

type RepoGroups<'a> = BTreeMap<(u8, String), Vec<(usize, &'a V)>>;
impl Repos {
    pub fn groups(&self, login: &str) -> RepoGroups<'_> {
        let mut groups = RepoGroups::new();
        for (i, r) in self.items.iter().enumerate() {
            let owner = text(r, "nameWithOwner")
                .split('/')
                .next()
                .unwrap_or_default();
            let key = if owner.eq_ignore_ascii_case(login) {
                (0, String::new())
            } else if r["owner"]["__typename"] == "Organization" {
                (1, owner.to_owned())
            } else {
                (2, String::new())
            };
            groups.entry(key).or_default().push((i, r));
        }
        groups
    }
    fn apply(&mut self, viewer: &V, more: bool) -> Result<()> {
        let r = &viewer["repositories"];
        let invalid = "Could not load repositories.";
        let items = r["nodes"].as_array().ok_or(invalid)?;
        let next = if r["pageInfo"]["hasNextPage"] == true {
            Some(
                r["pageInfo"]["endCursor"]
                    .as_str()
                    .ok_or(invalid)?
                    .to_owned(),
            )
        } else {
            None
        };
        if !more {
            self.items.clear()
        }
        self.name = text(viewer, "name").to_owned();
        self.next = next;
        for repo in items {
            let path = text(repo, "nameWithOwner");
            if !path.is_empty() && !self.items.iter().any(|r| text(r, "nameWithOwner") == path) {
                self.items.push(repo.clone())
            }
        }
        self.total = r["totalCount"]
            .as_u64()
            .map_or(self.items.len(), |n| n as usize);
        Ok(())
    }
}

pub(super) const COMMIT_KEY: &str = "profile-commits-v1";
const DAYS: usize = 84;

#[derive(serde::Serialize, serde::Deserialize)]
struct History {
    login: String,
    updated: i64,
    counts: Vec<u64>,
}
impl History {
    fn restore(
        self,
        login: &str,
        now: OffsetDateTime,
    ) -> Option<(OffsetDateTime, Vec<(Date, u64)>)> {
        let at = OffsetDateTime::from_unix_timestamp(self.updated).ok()?;
        if at > now || !self.login.eq_ignore_ascii_case(login) || self.counts.len() != DAYS {
            return None;
        }
        let first = at.date().checked_sub(Duration::days(DAYS as i64 - 1))?;
        Some((
            at,
            self.counts
                .into_iter()
                .enumerate()
                .map(|(i, n)| (first + Duration::days(i as i64), n))
                .collect(),
        ))
    }
}

// Reuse the overlapping part of the last complete window. Recheck the
// most recent week for late contributions and fetch all dates on manual refresh.
fn daily(
    today: Date,
    previous: &[(Date, u64)],
    mut request: impl FnMut(V) -> Result<V>,
) -> Result<Vec<(Date, u64)>> {
    use std::fmt::Write;
    let first = today - Duration::days(DAYS as i64 - 1);
    let mut days = previous
        .iter()
        .copied()
        .filter(|(d, _)| *d >= first && *d <= today - Duration::days(7))
        .collect::<Vec<_>>();
    if let Some((last, _)) = previous.last() {
        days.retain(|(date, _)| date < last);
    }
    while days.len() < DAYS {
        let start = first + Duration::days(days.len() as i64);
        let batch = (DAYS - days.len()).min(28);
        let mut query = String::from("query ProfileCommits{viewer{");
        for i in 0..batch as i64 {
            let date = start + Duration::days(i);
            write!(query,r#"d{i}:contributionsCollection(from:"{date}T00:00:00Z",to:"{date}T23:59:59Z"){{totalCommitContributions}} "#).unwrap();
        }
        query.push_str("}}");
        let reply = request(json!({"query":query}))?;
        let viewer = &reply["data"]["viewer"];
        for i in 0..batch as i64 {
            let count = viewer[format!("d{i}")]["totalCommitContributions"]
                .as_u64()
                .ok_or("Commit history unavailable.")?;
            days.push((start + Duration::days(i), count));
        }
    }
    Ok(days)
}
impl Board {
    pub(super) fn load_profile_repos(&mut self, more: bool, force: bool, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let now = OffsetDateTime::now_utc();
        let state = &mut self.profile.repos;
        if state.loading || (!more && !force && recent(state.updated, now)) {
            return;
        }
        let after = if more { state.next.clone() } else { None };
        state.loading = true;
        state.error = None;
        state.retry_more = more;
        cx.notify();
        let client = api.clone();
        let task = cx.background_spawn(async move {
            client.json(
                "/graphql",
                Some(json!({"query":REPOS,"variables":{"after":after}})),
            )
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let state = &mut b.profile.repos;
                state.loading = false;
                match res.and_then(|data| state.apply(&data["data"]["viewer"], more)) {
                    Ok(()) => state.updated = Some(now),
                    Err(e) => state.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn load_profile_commits(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let now = OffsetDateTime::now_utc();
        let state = &mut self.profile.commits;
        if state.loading || (!force && recent(state.updated, now)) {
            return;
        }
        state.loading = true;
        state.error = None;
        cx.notify();
        let login = text(&self.data.viewer, "login").to_owned();
        let mut previous = state.days.clone();
        let client = api.clone();
        cx.spawn(async move |this, cx| {
            if previous.is_empty() && !force {
                let reader = client.clone();
                let user = login.clone();
                let cached = cx
                    .background_spawn(async move {
                        let bytes = reader.cache.as_ref()?.recent(COMMIT_KEY, 90 * 86400)?;
                        serde_json::from_slice::<History>(&bytes)
                            .ok()?
                            .restore(&user, now)
                    })
                    .await;
                if let Some((at, days)) = cached {
                    let fresh = recent(Some(at), now);
                    let proceed = this.update(cx, |b, cx| {
                        if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                            return false;
                        }
                        let state = &mut b.profile.commits;
                        state.days = days.clone();
                        state.updated = Some(at);
                        state.loading = !fresh;
                        cx.notify();
                        !fresh
                    });
                    if !matches!(proceed, Ok(true)) {
                        return;
                    }
                    previous = days;
                }
            }
            let res = cx
                .background_spawn(async move {
                    let days = daily(now.date(), if force { &[] } else { &previous }, |body| {
                        client.json("/graphql", Some(body))
                    })?;
                    let history = History {
                        login,
                        updated: now.unix_timestamp(),
                        counts: days.iter().map(|(_, n)| *n).collect(),
                    };
                    if let Some(db) = &client.cache
                        && let Ok(bytes) = serde_json::to_vec(&history)
                    {
                        db.save(COMMIT_KEY, &bytes)
                    }
                    Ok::<_, &'static str>(days)
                })
                .await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let state = &mut b.profile.commits;
                state.loading = false;
                match res {
                    Ok(days) => {
                        state.days = days;
                        state.updated = Some(now)
                    }
                    Err(e) => state.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
}
#[test]
fn commit_batches_span_twelve_weeks_without_gaps() {
    let today = OffsetDateTime::UNIX_EPOCH.date();
    let mut n = 0;
    let days = daily(today, &[], |q| {
        let query = text(&q, "query");
        assert_eq!(query.matches("totalCommitContributions").count(), 28);
        let mut viewer = json!({});
        for i in 0..28 {
            let day = today - Duration::days(83 - n);
            assert!(query.contains(&format!("{day}T00:00:00Z")));
            viewer[format!("d{i}")] = json!({"totalCommitContributions":n});
            n += 1;
        }
        Ok(json!({"data":{"viewer":viewer}}))
    })
    .unwrap();
    assert_eq!(days.len(), 84);
    assert_eq!(days[83], (today, 83));
    assert!(daily(today, &[], |_| Ok(json!({}))).is_err());
}
#[test]
fn repository_pagination_deduplicates_and_preserves_rows_on_error() {
    let mut state = Repos::default();
    let data = json!({"name":"A","repositories":{"nodes":[{"nameWithOwner":"a/b"}],"totalCount":2,"pageInfo":{"hasNextPage":true,"endCursor":"next"}}});
    state.apply(&data, false).unwrap();
    assert_eq!(state.next.as_deref(), Some("next"));
    state.apply(&data, true).unwrap();
    assert!(state.apply(&V::Null, false).is_err());
    assert_eq!(state.items.len(), 1);
}

#[test]
fn commit_cache_reopens_for_owner_and_fetches_only_recent_days() {
    let now = OffsetDateTime::UNIX_EPOCH + Duration::days(20000);
    let bytes = serde_json::to_vec(&History {
        login: "M".into(),
        updated: now.unix_timestamp(),
        counts: vec![2; DAYS],
    })
    .unwrap();
    let load = |login| {
        serde_json::from_slice::<History>(&bytes)
            .unwrap()
            .restore(login, now)
    };
    assert!(load("other").is_none());
    let (at, days) = load("m").unwrap();
    assert!(recent(Some(at), now));
    assert_eq!(days.last().unwrap().0, now.date());
    let mut calls = 0;
    let tomorrow = now.date() + Duration::days(1);
    let updated = daily(tomorrow, &days, |q| {
        calls += 1;
        assert_eq!(
            text(&q, "query")
                .matches("totalCommitContributions")
                .count(),
            7
        );
        let mut viewer = json!({});
        for i in 0..7 {
            viewer[format!("d{i}")] = json!({"totalCommitContributions":5})
        }
        Ok(json!({"data":{"viewer":viewer}}))
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(updated.len(), 84);
    assert_eq!(updated[76].1, 2);
    assert_eq!(updated[83], (tomorrow, 5));
}
#[test]
fn groups_keep_personal_repos_first_and_one_section_per_organization() {
    let state = Repos {
        items: vec![
            json!({"nameWithOwner":"z/one","owner":{"__typename":"Organization"}}),
            json!({"nameWithOwner":"a/one","owner":{"__typename":"Organization"}}),
            json!({"nameWithOwner":"ME/mine"}),
            json!({"nameWithOwner":"z/two","owner":{"__typename":"Organization"}}),
            json!({"nameWithOwner":"person/shared","owner":{"__typename":"User"}}),
        ],
        ..Default::default()
    };
    let groups = state.groups("me");
    assert_eq!(
        groups.values().map(|rows| rows.len()).collect::<Vec<_>>(),
        [1, 1, 2, 1]
    );
    assert_eq!(groups[&(1, "z".into())][1].0, 3);
}
