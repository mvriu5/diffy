//! One cheap request that tells whether the dashboard searches would return anything new.
use super::*;
use crate::api::failures;
use std::time::{Duration, Instant};

/// Links, permissions and review texts are only covered by a complete search.
const COMPLETE: Duration = Duration::from_secs(290);
/// Larger dashboards always use the complete search.
const BATCHES: usize = 5;

/// The result of the last complete search, exactly as GitHub returned it.
pub struct Baseline {
    pub data: Overview,
    /// Total and newest entry of each search, in the order of `SEARCHES`.
    pub heads: [V; 3],
    pub at: Instant,
}

pub(super) const REVIEWS: &str =
    "is:open is:pr review-requested:@me archived:false sort:updated-desc";
// Issues you opened belong on your list too, even when nobody assigned them to you.
pub(super) const AUTHORED: &str = "is:open is:issue author:@me archived:false sort:updated-desc";
pub(super) const ASSIGNED: &str = "is:open assignee:@me archived:false sort:updated-desc";
const SEARCHES: [&str; 3] = [REVIEWS, AUTHORED, ASSIGNED];

pub(super) fn head(search: &V) -> V {
    let newest = &search["nodes"][0];
    json!([search["issueCount"], newest["id"], newest["updatedAt"]])
}

/// Everything that can change on GitHub, partly without touching `updatedAt`.
fn live(v: &V) -> V {
    let blockers: Vec<_> = nodes(&v["blockedBy"]["nodes"])
        .iter()
        .map(|b| json!([b["id"], b["state"]]))
        .collect();
    json!([
        v["id"],
        v["updatedAt"],
        repo(v),
        v["headRefOid"],
        v["baseRefOid"],
        v["isDraft"],
        v["mergeable"],
        v["mergeStateStatus"],
        v["reviewDecision"],
        v["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"],
        v["projectItems"],
        blockers
    ])
}

fn query(batches: usize) -> String {
    let mut variables = String::new();
    let mut fields = String::from("viewer{login name avatarUrl(size:120)}");
    for (i, search) in SEARCHES.iter().enumerate() {
        fields += &format!(
            " s{i}:search(type:ISSUE,query:\"{search}\",first:1){{issueCount nodes{{... on Issue{{id updatedAt}} ... on PullRequest{{id updatedAt}}}}}}"
        );
    }
    for i in 0..batches {
        variables += &format!("$ids{i}:[ID!]! ");
        fields += &format!(" n{i}:nodes(ids:$ids{i}){{...Live}}");
    }
    if batches == 0 {
        return format!("query{{{fields}}}");
    }
    format!(
        "query({variables}){{{fields}}} fragment Live on Node{{id ... on Issue{{updatedAt repository{{nameWithOwner}} PROJECT blockedBy(first:10){{nodes{{id state}}}}}} ... on PullRequest{{updatedAt repository{{nameWithOwner}} isDraft mergeable mergeStateStatus reviewDecision headRefOid baseRefOid commits(last:1){{nodes{{commit{{statusCheckRollup{{state}}}}}}}} PROJECT}}}}"
    )
}

impl Baseline {
    /// Whether GitHub still has exactly this data. An error means that the searches
    /// would fail as well, everything unexpected is left to the complete search.
    pub(super) fn current(
        &self,
        request: &impl Fn(V) -> Result<V>,
        projects: &failures::Projects,
    ) -> Result<bool> {
        if self.at.elapsed() >= COMPLETE {
            return Ok(false);
        }
        let mut seen = HashSet::new();
        let rows: Vec<_> = self
            .data
            .items()
            .filter(|row| seen.insert(text(row, "id")))
            .collect();
        let batches: Vec<_> = rows.chunks(100).collect();
        if batches.len() > BATCHES {
            return Ok(false);
        }
        let variables: serde_json::Map<_, _> = batches
            .iter()
            .enumerate()
            .map(|(i, rows)| {
                let ids: Vec<_> = rows.iter().map(|row| &row["id"]).collect();
                (format!("ids{i}"), json!(ids))
            })
            .collect();
        let reply = match with_projects(request, projects, &query(batches.len()), variables.into())
        {
            Ok(reply) => reply,
            Err(e) if failures::connection(e) || failures::limited(e) || e == failures::SIGN_IN => {
                return Err(e);
            }
            Err(_) => return Ok(false),
        };
        let data = &reply["data"];
        Ok(reply["errors"].is_null()
            && data["viewer"].is_object()
            && data["viewer"] == self.data.viewer
            && (0..SEARCHES.len()).all(|i| head(&data[format!("s{i}")]) == self.heads[i])
            && batches.iter().enumerate().all(|(i, rows)| {
                let fresh = nodes(&data[format!("n{i}")]);
                fresh.len() == rows.len()
                    && fresh
                        .iter()
                        .zip(*rows)
                        .all(|(new, old)| live(new) == live(old))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn issue() -> V {
        json!({"id":"I","__typename":"Issue","updatedAt":"t1","title":"Issue","number":1,
            "url":"u","repository":{"nameWithOwner":"org/repo","defaultBranchRef":{"name":"main"}},
            "projectItems":{"nodes":[{"status":{"name":"Todo"}}]},
            "blockedBy":{"nodes":[{"id":"B","state":"OPEN","title":"Blocker"}]}})
    }
    fn pull() -> V {
        json!({"id":"P","__typename":"PullRequest","updatedAt":"t1","title":"Pull","number":2,
            "url":"u","body":"","headRefOid":"head","baseRefOid":"base","isDraft":false,
            "mergeable":"CONFLICTING","mergeStateStatus":"DIRTY","reviewDecision":"REVIEW_REQUIRED",
            "repository":{"nameWithOwner":"org/repo"},"projectItems":{"nodes":[]},
            "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"PENDING","contexts":{"totalCount":3}}}}]}})
    }
    fn baseline() -> Baseline {
        Baseline {
            data: Overview {
                viewer: json!({"login":"me"}),
                assigned: vec![Arc::new(issue()), Arc::new(pull())],
                // The same pull request can be in both lists.
                reviews: vec![Arc::new(pull())],
            },
            heads: [
                json!([1, "P", "t1"]),
                json!([0, null, null]),
                json!([2, "I", "t1"]),
            ],
            at: Instant::now(),
        }
    }
    fn reply() -> V {
        json!({"data":{"viewer":{"login":"me"},
            "s0":{"issueCount":1,"nodes":[{"id":"P","updatedAt":"t1"}]},
            "s1":{"issueCount":0,"nodes":[]},
            "s2":{"issueCount":2,"nodes":[{"id":"I","updatedAt":"t1"}]},
            "n0":[issue(),pull()]}})
    }
    fn check(baseline: &Baseline, reply: Result<V>) -> Result<bool> {
        baseline.current(&|_| reply.clone(), &Default::default())
    }

    #[test]
    fn one_request_confirms_unchanged_data() {
        let calls = RefCell::new(vec![]);
        let base = baseline();
        let same = base.current(
            &|body| {
                calls.borrow_mut().push(body);
                Ok(reply())
            },
            &Default::default(),
        );
        assert_eq!(same, Ok(true));
        let calls = calls.into_inner();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["variables"], json!({"ids0":["I","P"]}));
        assert!(text(&calls[0], "query").contains("projectItems"));
    }

    #[test]
    fn changes_without_a_new_timestamp_are_noticed() {
        let base = baseline();
        for (path, value) in [
            ("/data/n0/0/updatedAt", json!("t2")),
            ("/data/n0/0/projectItems/nodes/0/status/name", json!("Done")),
            ("/data/n0/0/blockedBy/nodes/0/state", json!("CLOSED")),
            ("/data/n0/1/headRefOid", json!("new")),
            ("/data/n0/1/baseRefOid", json!("new")),
            ("/data/n0/1/mergeable", json!("MERGEABLE")),
            ("/data/n0/1/mergeStateStatus", json!("CLEAN")),
            ("/data/n0/1/reviewDecision", json!("APPROVED")),
            (
                "/data/n0/1/commits/nodes/0/commit/statusCheckRollup/state",
                json!("SUCCESS"),
            ),
            ("/data/n0/1", V::Null),
            ("/data/n0", json!([])),
            ("/data/s0/issueCount", json!(2)),
            ("/data/s1/nodes", json!([{"id":"N","updatedAt":"t2"}])),
            ("/data/s2/nodes/0/updatedAt", json!("t2")),
            ("/data/viewer/login", json!("other")),
            ("/data/viewer", V::Null),
        ] {
            let mut changed = reply();
            *changed.pointer_mut(path).expect(path) = value;
            assert_eq!(check(&base, Ok(changed)), Ok(false), "{path}");
        }
        let mut partial = reply();
        partial["errors"] = json!([{"message":"Something went wrong"}]);
        assert_eq!(check(&base, Ok(partial)), Ok(false));
    }

    #[test]
    fn failures_only_stop_the_sync_when_searches_would_fail_too() {
        let base = baseline();
        for e in [failures::OFFLINE, failures::LIMIT, failures::SIGN_IN] {
            assert_eq!(check(&base, Err(e)), Err(e));
        }
        assert_eq!(check(&base, Err("Something else.")), Ok(false));
    }

    #[test]
    fn old_and_huge_baselines_skip_the_request() {
        let mut base = baseline();
        base.data.assigned = (0..501)
            .map(|i| Arc::new(json!({"id":i.to_string()})))
            .collect();
        let never =
            |base: &Baseline| base.current(&|_| panic!("No request expected"), &Default::default());
        assert_eq!(never(&base), Ok(false));
        let mut base = baseline();
        let Some(at) = Instant::now().checked_sub(COMPLETE) else {
            return;
        };
        base.at = at;
        assert_eq!(never(&base), Ok(false));
    }

    #[test]
    fn missing_project_access_costs_one_extra_request_once() {
        let mut base = baseline();
        for list in [&mut base.data.assigned, &mut base.data.reviews] {
            for row in list {
                Arc::make_mut(row)
                    .as_object_mut()
                    .unwrap()
                    .remove("projectItems");
            }
        }
        let calls = RefCell::new(0);
        let request = |body: V| {
            *calls.borrow_mut() += 1;
            if text(&body, "query").contains("projectItems") {
                return Ok(
                    json!({"errors":[{"type":"INSUFFICIENT_SCOPES","message":"requires read:project"}]}),
                );
            }
            let mut fresh = reply();
            for row in fresh["data"]["n0"].as_array_mut().unwrap() {
                row.as_object_mut().unwrap().remove("projectItems");
            }
            Ok(fresh)
        };
        let projects = Default::default();
        assert_eq!(base.current(&request, &projects), Ok(true));
        assert_eq!(*calls.borrow(), 2);
        assert_eq!(base.current(&request, &projects), Ok(true));
        assert_eq!(*calls.borrow(), 3);
    }

    #[test]
    fn complete_search_results_are_a_valid_baseline() {
        let searches = std::sync::atomic::AtomicUsize::new(0);
        let request = |body: V| {
            let variables = &body["variables"];
            if variables["ids0"].is_array() {
                return Ok(reply());
            }
            searches.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let (total, rows) = match text(variables, "q") {
                REVIEWS => (1, json!([pull()])),
                AUTHORED => (0, json!([])),
                _ => (2, json!([issue(), pull()])),
            };
            Ok(json!({"data":{"viewer":{"login":"me"},"search":{"issueCount":total,"nodes":rows}}}))
        };
        let (state, projects) = Default::default();
        let sync = |force| synced(&request, &projects, &state, None, force, |_, _, _| {}).unwrap();
        let first = sync(false);
        assert_eq!(searches.load(std::sync::atomic::Ordering::Relaxed), 3);
        assert!(sync(false).unchanged(&first));
        assert_eq!(searches.load(std::sync::atomic::Ordering::Relaxed), 3);
        sync(true);
        assert_eq!(searches.load(std::sync::atomic::Ordering::Relaxed), 6);
        // A failed complete search must be repeated even if the next poll is a cheap one.
        let offline = |_: V| Err(failures::OFFLINE);
        assert!(synced(&offline, &projects, &state, None, true, |_, _, _| {}).is_err());
        sync(false);
        assert_eq!(searches.load(std::sync::atomic::Ordering::Relaxed), 9);
        // A failed check keeps the baseline.
        assert!(synced(&offline, &projects, &state, None, false, |_, _, _| {}).is_err());
        sync(false);
        assert_eq!(searches.load(std::sync::atomic::Ordering::Relaxed), 9);
    }
}
