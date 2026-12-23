use crate::api::{Backend, failures};
#[path = "probe.rs"]
mod probe;
pub use probe::Baseline;
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex},
};

pub type Result<T> = std::result::Result<T, &'static str>;
pub fn nodes(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn text<'a>(v: &'a V, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
pub fn repo(v: &V) -> &str {
    text(&v["repository"], "nameWithOwner")
}
pub fn pr(v: &V) -> bool {
    v["__typename"] == "PullRequest"
}
pub fn number(v: &V) -> u64 {
    v["number"].as_u64().unwrap_or_default()
}

pub(super) fn page_data(api: &Backend, path: &str, number: Option<u64>) -> Result<V> {
    let (owner, name) = path.split_once('/').ok_or("Invalid repository.")?;
    let query = if number.is_some() {
        r#"query($owner:String!,$name:String!,$number:Int!){
        repository(owner:$owner,name:$name){
          item:issueOrPullRequest(number:$number){
            __typename
            ... on Issue {
              id updatedAt createdAt state ISSUE_FIELDS assignees(first:100){nodes{login}}
              repository{nameWithOwner defaultBranchRef{name}}
              related:closedByPullRequestsReferences(first:20){nodes{number title state repository{nameWithOwner}}}
              PROJECT
            }
            ... on PullRequest {
              pullState:state additions deletions PULL_DETAILS
            }
          }
        }}"#.replace("PULL_DETAILS",PULL_DETAILS)
           .replace("closingIssuesReferences(first:10){nodes{id number}}","linkedIssues:closingIssuesReferences(first:20){nodes{id number title state repository{nameWithOwner}}}")
           .replace("ISSUE_FIELDS",ISSUE_FIELDS).replace("PR_FIELDS",PR_FIELDS)
    } else {
        r#"query($owner:String!,$name:String!){
        repository(owner:$owner,name:$name){
          nameWithOwner description visibility primaryLanguage{name} stargazerCount forkCount
          defaultBranchRef{name target{... on Commit{id committedDate tree{oid entries{name type oid}}}}}
          issues(first:30,states:[OPEN],orderBy:{field:UPDATED_AT,direction:DESC}){
            totalCount nodes{number title updatedAt author{login}}
          }
          pullRequests(first:30,states:[OPEN],orderBy:{field:UPDATED_AT,direction:DESC}){
            totalCount nodes{__typename id number title updatedAt author{login} isDraft repository{nameWithOwner}
              reviewRequests(first:30){nodes{requestedReviewer{... on User {login avatarUrl(size:40)} ... on Team {login:slug}}}}
              latestOpinionatedReviews(first:10){nodes{id state author{login avatarUrl(size:40)}}}
            }
          }
        }}"#.to_owned()
    };
    let mut vars = json!({"owner":owner,"name":name});
    if let Some(n) = number {
        vars["number"] = n.into();
    }
    let request = |body| api.json("/graphql", Some(body));
    let mut result = with_projects(&request, &api.projects, &query, vars)?;
    let root = &mut result["data"]["repository"];
    let value = if number.is_some() {
        &mut root["item"]
    } else {
        root
    };
    if value.is_object() && (number.is_none() || value["id"].is_string()) {
        if pr(value) {
            value["state"] = value["pullState"].take();
            value["related"] = value["linkedIssues"].take();
        }
        return Ok(value.take());
    }
    if result["errors"].is_null() {
        Err("Could not load this page. Check your access and try again.")
    } else {
        Err(failures::graphql(&result))
    }
}

/// Sends a query with the project fields, or without them if this account can't read them.
fn with_projects(
    request: &impl Fn(V) -> Result<V>,
    projects: &failures::Projects,
    template: &str,
    variables: V,
) -> Result<V> {
    let send =
        |fields| request(json!({"query":template.replace("PROJECT",fields),"variables":variables}));
    if projects.available() {
        let reply = send(PROJECT)?;
        if !failures::project_failed(&reply) {
            return Ok(reply);
        }
        if failures::project_denied(&reply) {
            projects.deny();
        }
    }
    send("")
}

const QUERY: &str = r#"
query($q:String!, $cursor:String){
 viewer {login name avatarUrl(size:120)}
 search(type:ISSUE,query:$q,first:40,after:$cursor){
 issueCount
 pageInfo{hasNextPage endCursor}
 nodes{
 __typename
 ... on Issue {
 id updatedAt createdAt ISSUE_FIELDS assignees(first:100){nodes{login}} repository{nameWithOwner defaultBranchRef{name}}
 PROJECT
 LINKED_PULLS
 blockedBy(first:10){nodes{id number title state repository{nameWithOwner}}}
 }
 ... on PullRequest {
 PULL_DETAILS
 }
 }
 }
}"#;
const PULL_DETAILS: &str = r#" id updatedAt createdAt PR_FIELDS repository{nameWithOwner defaultBranchRef{name} viewerPermission viewerDefaultMergeMethod mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed}
 isDraft mergeable mergeStateStatus reviewDecision headRefName headRefOid baseRefName baseRefOid
 closingIssuesReferences(first:10){nodes{id number}}
 commits(last:1){nodes{commit{statusCheckRollup{state contexts(first:1){totalCount}}}}}
 reviewRequests(first:30){nodes{requestedReviewer{... on User {login avatarUrl(size:40)} ... on Team {login:slug}}}}
 latestOpinionatedReviews(first:10){nodes{id state body comments(first:3){totalCount pageInfo{hasNextPage endCursor} nodes{path body}} author{login avatarUrl(size:40)}}}
 PROJECT"#;
const PROJECT: &str = r#"projectItems(first:1,includeArchived:false){nodes{id project{id title} priority:fieldValueByName(name:"Priority"){... on ProjectV2ItemFieldSingleSelectValue{name}} status:fieldValueByName(name:"Status"){... on ProjectV2ItemFieldSingleSelectValue{name color}}}}"#;

// Only reuse fields versioned by the item. CI, permissions, project status,
// blockers, review decisions and links are fetched even when updatedAt is unchanged.
const ISSUE_FIELDS: &str = "number title url author{login avatarUrl(size:40)}";
const PR_FIELDS: &str = "number title body url author{login avatarUrl(size:40)} changedFiles assignees(first:10){nodes{login avatarUrl(size:40)}}";
pub(super) const SNAPSHOT: &str = "overview-v1";

#[derive(Default, Clone)]
pub struct Overview {
    pub viewer: V,
    pub assigned: Vec<Arc<V>>,
    pub reviews: Vec<Arc<V>>,
}

type Index<'a> = HashMap<&'a str, &'a Arc<V>>;

fn same_version(old: &V, new: &V) -> bool {
    old["updatedAt"].is_string()
        && old["updatedAt"] == new["updatedAt"]
        && old["headRefOid"] == new["headRefOid"]
        && old["__typename"] == new["__typename"]
        && repo(old) == repo(new)
        && (!pr(old) || old["body"].is_string())
        && old["title"].is_string()
        && old["number"].is_number()
        && old["url"].is_string()
}

fn restore_fields(item: &mut V, old: &V) {
    for key in [
        "number",
        "title",
        "body",
        "url",
        "author",
        "changedFiles",
        "assignees",
    ] {
        if key == "assignees" && !pr(item) {
            continue;
        }
        if let Some(value) = old.get(key) {
            item[key] = value.clone();
        }
    }
}

fn complete(request: &impl Fn(V) -> Result<V>, items: &mut [V], index: &Index) -> Result<()> {
    let mut missing = vec![];
    for item in items {
        if let Some(old) = index
            .get(text(item, "id"))
            .filter(|old| same_version(old, item))
        {
            restore_fields(item, old);
        } else {
            missing.push(item);
        }
    }
    let query = "query($ids:[ID!]!){nodes(ids:$ids){id ... on Issue{ISSUE_FIELDS} ... on PullRequest{PR_FIELDS}}}"
        .replace("ISSUE_FIELDS",ISSUE_FIELDS).replace("PR_FIELDS",PR_FIELDS);
    for chunk in missing.chunks_mut(50) {
        let ids: Vec<_> = chunk.iter().map(|v| &v["id"]).collect();
        let reply = request(json!({"query":query,"variables":{"ids":ids}}))?;
        let rows = nodes(&reply["data"]["nodes"]);
        if rows.len() != chunk.len() {
            return Err("Incomplete GitHub search.");
        }
        for (item, row) in chunk.iter_mut().zip(rows) {
            if item["id"] != row["id"] || !row["title"].is_string() {
                return Err("Incomplete GitHub search.");
            }
            restore_fields(item, row);
        }
    }
    Ok(())
}

fn search(
    request: &impl Fn(V) -> Result<V>,
    projects: &failures::Projects,
    query: &str,
    index: &Index,
) -> Result<(V, Vec<Arc<V>>, V)> {
    let warm = !index.is_empty();
    let template = QUERY
        .replace("PULL_DETAILS", PULL_DETAILS)
        .replace(
            "LINKED_PULLS",
            if query.contains("assignee:@me") {
                "closedByPullRequestsReferences(first:100){nodes{id} pageInfo{hasNextPage endCursor}}"
            } else {
                ""
            },
        )
        .replace("ISSUE_FIELDS", if warm { "" } else { ISSUE_FIELDS })
        .replace("PR_FIELDS", if warm { "" } else { PR_FIELDS });
    let mut cursor = V::Null;
    let mut items = vec![];
    let mut head = V::Null;
    let viewer = loop {
        let mut v = with_projects(
            request,
            projects,
            &template,
            json!({"q":query,"cursor":cursor}),
        )?;
        if !v["data"]["search"]["nodes"].is_array() && !v["errors"].is_null() {
            return Err(failures::graphql(&v));
        }
        let s = &mut v["data"]["search"];
        if cursor.is_null() {
            head = probe::head(s);
        }
        let rows = s["nodes"].as_array_mut().ok_or("GitHub search failed.")?;
        items.extend(rows.drain(..).filter(|n| n["id"].is_string()));
        let page = &s["pageInfo"];
        if page["hasNextPage"] != true || page["endCursor"] == cursor || items.len() >= 1000 {
            break v["data"]["viewer"].take();
        }
        cursor = page["endCursor"].clone();
    };
    if warm {
        complete(request, &mut items, index)?;
    }
    let rows = items
        .into_iter()
        .map(|item| {
            index
                .get(text(&item, "id"))
                .filter(|old| old.as_ref() == &item)
                .map(|old| Arc::clone(old))
                .unwrap_or_else(|| Arc::new(item))
        })
        .collect();
    Ok((viewer, rows, head))
}

impl Overview {
    fn items(&self) -> impl Iterator<Item = &Arc<V>> {
        self.assigned.iter().chain(&self.reviews)
    }

    /// The last data of this sign-in and when GitHub last confirmed it.
    /// Its rows are marked, so nothing treats them as the state before a change.
    pub fn cached(api: &Backend) -> Option<(Self, i64)> {
        let (bytes, at) = api.cache.as_ref()?.dated(SNAPSHOT, 7 * 86400)?;
        let (viewer, assigned, reviews): (V, Vec<V>, Vec<V>) =
            serde_json::from_slice(&bytes).ok()?;
        let mark = |mut row: V| {
            if row.is_object() {
                row["snapshot"] = true.into();
            }
            Arc::new(row)
        };
        let data = Self {
            viewer,
            assigned: assigned.into_iter().map(mark).collect(),
            reviews: reviews.into_iter().map(mark).collect(),
        };
        (!text(&data.viewer, "login").is_empty() && data.items().all(|v| v["id"].is_string()))
            .then_some((data, at))
    }

    pub fn unchanged(&self, old: &Self) -> bool {
        self.viewer == old.viewer
            && self.assigned.len() == old.assigned.len()
            && self.reviews.len() == old.reviews.len()
            && self
                .items()
                .zip(old.items())
                .all(|(row, previous)| Arc::ptr_eq(row, previous))
    }

    pub fn save(&self, api: &Backend) {
        let Some(db) = &api.cache else { return };
        let assigned: Vec<_> = self.assigned.iter().map(Arc::as_ref).collect();
        let reviews: Vec<_> = self.reviews.iter().map(Arc::as_ref).collect();
        if let Ok(bytes) = serde_json::to_vec(&(&self.viewer, assigned, reviews)) {
            db.save_snapshot(SNAPSHOT, &bytes);
        }
    }
}

#[derive(Clone, Copy)]
pub enum SearchPart {
    Reviews,
    Assigned,
    Authored,
}

impl Overview {
    pub fn include(&mut self, part: SearchPart, mut rows: Vec<Arc<V>>) {
        match part {
            SearchPart::Reviews => {
                self.reviews = rows;
                return;
            }
            SearchPart::Assigned => std::mem::swap(&mut self.assigned, &mut rows),
            SearchPart::Authored => {}
        }
        let known: HashSet<_> = self
            .assigned
            .iter()
            .map(|v| text(v, "id").to_owned())
            .collect();
        self.assigned
            .extend(rows.into_iter().filter(|v| !known.contains(text(v, "id"))));
    }
}

/// Loads the dashboard. Without `force`, one small request may confirm the last result.
pub fn overview(
    api: &Backend,
    previous: Option<&Overview>,
    force: bool,
    publish: impl Fn(SearchPart, &V, &[Arc<V>]) + Sync,
) -> Result<Overview> {
    synced(
        &|body| api.json("/graphql", Some(body)),
        &api.projects,
        &api.synced,
        previous,
        force,
        publish,
    )
}

fn synced(
    request: &(impl Fn(V) -> Result<V> + Sync),
    projects: &failures::Projects,
    state: &Mutex<Option<Arc<Baseline>>>,
    previous: Option<&Overview>,
    force: bool,
    publish: impl Fn(SearchPart, &V, &[Arc<V>]) + Sync,
) -> Result<Overview> {
    let known = state.lock().unwrap().clone();
    if !force
        && let Some(known) = known
        && known.current(request, projects)?
    {
        return Ok(known.data.clone());
    }
    *state.lock().unwrap() = None;
    let at = std::time::Instant::now();
    let (data, heads) = stream_overview(request, projects, previous, publish)?;
    *state.lock().unwrap() = Some(Arc::new(Baseline {
        data: data.clone(),
        heads,
        at,
    }));
    Ok(data)
}

// The assignee search misses PRs assigned to a teammate. Load only missing
// nodes, in batches, retaining the same live fields as the normal PR search.
fn add_linked_pulls(
    request: &impl Fn(V) -> Result<V>,
    projects: &failures::Projects,
    assigned: &mut Vec<Arc<V>>,
    reviews: &[Arc<V>],
    index: &Index,
) -> Result<()> {
    for issue in assigned.iter_mut().filter(|v| !pr(v)) {
        let field = "closedByPullRequestsReferences";
        while issue[field]["pageInfo"]["hasNextPage"] == true {
            let cursor = issue[field]["pageInfo"]["endCursor"]
                .as_str()
                .ok_or("Missing linked PR cursor.")?;
            let reply = request(
                json!({"query":"query($id:ID!,$cursor:String!){node(id:$id){... on Issue{closedByPullRequestsReferences(first:100,after:$cursor){nodes{id} pageInfo{hasNextPage endCursor}}}}}","variables":{"id":issue["id"],"cursor":cursor}}),
            )?;
            let more = &reply["data"]["node"][field];
            if more["pageInfo"]["endCursor"] == cursor || !more["nodes"].is_array() {
                return Err("Incomplete list of linked pull requests.");
            }
            let connection = &mut Arc::make_mut(issue)[field];
            connection["nodes"]
                .as_array_mut()
                .ok_or("Missing linked PRs.")?
                .extend(nodes(&more["nodes"]).iter().cloned());
            connection["pageInfo"] = more["pageInfo"].clone();
        }
    }
    let mut known: HashSet<_> = assigned.iter().map(|v| text(v, "id")).collect();
    let mut ids = Vec::new();
    let mut extra = Vec::new();
    for issue in assigned.iter().filter(|v| !pr(v)) {
        for reference in nodes(&issue["closedByPullRequestsReferences"]["nodes"]) {
            let id = text(reference, "id");
            if id.is_empty() || !known.insert(id) {
                continue;
            }
            if let Some(review) = reviews.iter().find(|r| text(r, "id") == id) {
                extra.push(review.clone());
            } else {
                ids.push(id);
            }
        }
    }
    let template =
        "query($ids:[ID!]!){nodes(ids:$ids){__typename ... on PullRequest{state PULL_DETAILS}}}"
            .replace("PULL_DETAILS", PULL_DETAILS)
            .replace("PR_FIELDS", PR_FIELDS);
    for chunk in ids.chunks(40) {
        let response = with_projects(request, projects, &template, json!({"ids":chunk}))?;
        for item in nodes(&response["data"]["nodes"])
            .iter()
            .filter(|p| pr(p) && p["state"] == "OPEN")
        {
            extra.push(
                index
                    .get(text(item, "id"))
                    .filter(|v| v.as_ref() == item)
                    .map(|v| Arc::clone(v))
                    .unwrap_or_else(|| Arc::new(item.clone())),
            );
        }
    }
    assigned.extend(extra);
    Ok(())
}

#[cfg(test)]
fn overview_with(
    request: &(impl Fn(V) -> Result<V> + Sync),
    previous: Option<&Overview>,
) -> Result<Overview> {
    stream_overview(request, &Default::default(), previous, |_, _, _| {}).map(|(data, _)| data)
}

fn stream_overview(
    request: &(impl Fn(V) -> Result<V> + Sync),
    projects: &failures::Projects,
    previous: Option<&Overview>,
    publish: impl Fn(SearchPart, &V, &[Arc<V>]) + Sync,
) -> Result<(Overview, [V; 3])> {
    let index: Index = previous
        .into_iter()
        .flat_map(Overview::items)
        .map(|v| (text(v, "id"), v))
        .collect();
    std::thread::scope(|scope| {
        let reviews = scope.spawn(|| {
            search(request, projects, probe::REVIEWS, &index)
                .inspect(|(viewer, rows, _)| publish(SearchPart::Reviews, viewer, rows))
        });
        let authored = scope.spawn(|| {
            search(request, projects, probe::AUTHORED, &index)
                .inspect(|(viewer, rows, _)| publish(SearchPart::Authored, viewer, rows))
        });
        let assigned = search(request, projects, probe::ASSIGNED, &index)
            .inspect(|(viewer, rows, _)| publish(SearchPart::Assigned, viewer, rows));
        let (_, reviews, review_head) = reviews.join().map_err(|_| "GitHub search failed.")??;
        let (viewer, mut assigned, assigned_head) = assigned?;
        // Linked PRs depend only on assignments and reviews. Overlap their
        // fetch with any remaining pages of the authored issue search.
        let linked = add_linked_pulls(request, projects, &mut assigned, &reviews, &index);
        let (_, authored, authored_head) =
            authored.join().map_err(|_| "GitHub search failed.")??;
        linked?;
        let mut data = Overview {
            viewer,
            assigned,
            reviews,
        };
        data.include(SearchPart::Authored, authored);
        Ok::<_, &'static str>((data, [review_head, authored_head, assigned_head]))
    })
}

pub fn assigned_to(item: &V, viewer: &str) -> bool {
    nodes(&item["assignees"]["nodes"])
        .iter()
        .any(|user| text(user, "login").eq_ignore_ascii_case(viewer))
}
pub const OTHER_ISSUES: &str = "Issues not assigned to me";
#[test]
fn other_issues_follow_all_repositories() {
    let data = Overview {
        viewer: json!({"login":"me"}),
        assigned: vec![
            Arc::new(json!({"repository":{"nameWithOwner":"a/a"},"assignees":{"nodes":[]}})),
            Arc::new(
                json!({"repository":{"nameWithOwner":"b/b"},"assignees":{"nodes":[{"login":"you"}]}}),
            ),
            Arc::new(
                json!({"repository":{"nameWithOwner":"z/z"},"assignees":{"nodes":[{"login":"you"},{"login":"Me"}]}}),
            ),
            Arc::new(json!({"repository":{"nameWithOwner":"c/c"},"__typename":"PullRequest"})),
        ],
        reviews: vec![],
    };
    let grouped = groups(&data);
    assert_eq!(grouped.len(), 3);
    let (key, items) = grouped.last_key_value().unwrap();
    assert_eq!(*key, (true, OTHER_ISSUES));
    assert_eq!(items.len(), 2);
}

pub fn groups(data: &Overview) -> BTreeMap<(bool, &str), Vec<&Arc<V>>> {
    let viewer = text(&data.viewer, "login");
    let mut map = BTreeMap::new();
    for item in &data.assigned {
        let other = !pr(item) && !assigned_to(item, viewer);
        let name = if other { OTHER_ISSUES } else { repo(item) };
        map.entry((other, name)).or_insert_with(Vec::new).push(item)
    }
    map
}
#[test]
fn assigned_issues_include_linked_pulls_in_the_issue_filter() {
    let issue = Arc::new(
        json!({"__typename":"Issue","id":"I","number":1,"repository":{"nameWithOwner":"org/a"},"assignees":{"nodes":[{"login":"me"}]},"closedByPullRequestsReferences":{"nodes":[{"id":"P"},{"id":"Q"}]}}),
    );
    let p = Arc::new(
        json!({"__typename":"PullRequest","id":"P","repository":{"nameWithOwner":"org/a"},"closingIssuesReferences":{"nodes":[{"id":"I"}]}}),
    );
    let unrelated = Arc::new(
        json!({"__typename":"PullRequest","id":"U","repository":{"nameWithOwner":"org/a"}}),
    );
    let mut data = Overview {
        viewer: json!({"login":"me"}),
        assigned: vec![issue, p, unrelated],
        reviews: vec![],
    };
    add_linked_pulls(&|req|{
 assert_eq!(req["variables"]["ids"],json!(["Q"]));
 Ok(json!({"data":{"nodes":[{"__typename":"PullRequest","id":"Q","state":"OPEN","repository":{"nameWithOwner":"org/b"},"assignees":{"nodes":[{"login":"someone"}]}}]}}))
 },&Default::default(),&mut data.assigned,&[],&Index::new()).unwrap();
    let grouped = filtered_groups(&data, 1, true);
    let rows = &grouped[&(false, "org/a")];
    assert_eq!(rows.len(), 3);
    let (children, _) = links(rows);
    assert_eq!(
        children["I"]
            .iter()
            .map(|p| text(p, "id"))
            .collect::<Vec<_>>(),
        ["P", "Q"]
    );
    assert!(grouped[&(false, "org/b")].is_empty());
    assert_eq!(
        filtered_groups(&data, 2, true)
            .values()
            .map(Vec::len)
            .sum::<usize>(),
        3
    );
}
pub fn filtered_groups(
    data: &Overview,
    filter: usize,
    group_bots: bool,
) -> BTreeMap<(bool, &str), Vec<&Arc<V>>> {
    let mut grouped = groups(data);
    if filter == 2 {
        for rows in grouped.values_mut() {
            rows.retain(|v| pr(v));
        }
        return grouped;
    }
    let all: Vec<_> = data
        .assigned
        .iter()
        .filter(|v| !group_bots || !dependency(v))
        .collect();
    let (children, nested) = links(&all);
    for rows in grouped.values_mut() {
        rows.retain(|v| !pr(v) || (filter == 0 && !nested.contains(text(v, "id"))));
        let mut seen = HashSet::new();
        let pulls: Vec<_> = rows
            .iter()
            .filter(|i| !pr(i))
            .filter_map(|i| children.get(text(i, "id")))
            .flatten()
            .copied()
            .filter(|v| seen.insert(text(v, "id")))
            .collect();
        rows.extend(pulls);
    }
    grouped
}

pub(super) fn branch_issue(branch: &str) -> Option<u64> {
    let (kind, slug) = branch.split_once('/')?;
    if !matches!(kind, "feature" | "feat" | "fix") || slug.contains('/') {
        return None;
    }
    let slug = slug.strip_prefix('#').unwrap_or(slug);
    let id = slug.split('-').next()?;
    if !id.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    id.parse().ok().filter(|n| *n > 0)
}

fn referenced_issues(pull: &V) -> impl Iterator<Item = u64> + '_ {
    let mut references = text(pull, "body")
        .lines()
        .filter_map(|line| {
            let (keyword, id) = line.trim().split_once(" #")?;
            if !keyword.eq_ignore_ascii_case("closes") && !keyword.eq_ignore_ascii_case("refs") {
                return None;
            }
            id.parse().ok()
        })
        .peekable();
    // Recover older PRs without an explicit link, including ones from the push banner.
    let inferred = if references.peek().is_none()
        && nodes(&pull["closingIssuesReferences"]["nodes"]).is_empty()
    {
        branch_issue(text(pull, "headRefName"))
    } else {
        None
    };
    references.chain(inferred)
}

impl Overview {
    pub(super) fn issue(&self, repository: &str, n: u64) -> Option<&V> {
        self.assigned
            .iter()
            .find(|row| !pr(row) && number(row) == n && repo(row).eq_ignore_ascii_case(repository))
            .map(Arc::as_ref)
    }

    pub fn has_pull(&self, issue: &V) -> bool {
        !nodes(&issue["related"]["nodes"]).is_empty()
            || !nodes(&issue["closedByPullRequestsReferences"]["nodes"]).is_empty()
            || self.assigned.iter().chain(&self.reviews).any(|pull| {
                pr(pull)
                    && (nodes(&pull["closingIssuesReferences"]["nodes"])
                        .iter()
                        .any(|r| r["id"].is_string() && r["id"] == issue["id"])
                        || (repo(pull) == repo(issue)
                            && referenced_issues(pull).any(|n| n == number(issue))))
            })
    }
}

pub fn links<'a>(items: &[&'a Arc<V>]) -> (HashMap<&'a str, Vec<&'a Arc<V>>>, HashSet<&'a str>) {
    let mut children = HashMap::<&str, Vec<&Arc<V>>>::new();
    let mut nested = HashSet::new();

    let issues: HashMap<_, _> = items
        .iter()
        .filter(|v| !pr(v))
        .map(|v| ((repo(v), number(v)), text(v, "id")))
        .collect();
    let ids: HashSet<_> = issues.values().copied().collect();
    let mut reverse = HashMap::<&str, Vec<&str>>::new();
    for issue in items.iter().filter(|v| !pr(v)) {
        for r in nodes(&issue["closedByPullRequestsReferences"]["nodes"]) {
            reverse
                .entry(text(r, "id"))
                .or_default()
                .push(text(issue, "id"));
        }
    }
    for &pull in items.iter().filter(|v| pr(v)) {
        let refs = nodes(&pull["closingIssuesReferences"]["nodes"]);
        let mut parents: HashSet<_> = refs
            .iter()
            .map(|r| text(r, "id"))
            .filter(|id| ids.contains(id))
            .collect();
        parents.extend(reverse.get(text(pull, "id")).into_iter().flatten().copied());
        if refs.is_empty() {
            for n in referenced_issues(pull) {
                if let Some(id) = issues.get(&(repo(pull), n)) {
                    parents.insert(*id);
                }
            }
        }
        for id in parents {
            children.entry(id).or_default().push(pull);
            nested.insert(text(pull, "id"));
        }
    }

    (children, nested)
}

#[test]
fn created_issue_is_grouped_immediately_and_survives_search_delay() {
    let mut pending = PendingPulls::default();
    let mut data = Overview {
        viewer: json!({"login":"Me"}),
        ..Default::default()
    };
    let issue = json!({"node_id":"I1","number":42,"title":"Fix","html_url":"url","assignees":[{"login":"me"}]});
    pending.insert_issue(&mut data, &issue, "a/b");
    pending.insert_issue(&mut data, &issue, "a/b");
    assert_eq!(groups(&data)[&(false, "a/b")].len(), 1);
    data.assigned.clear();
    pending.reconcile(&mut data);
    assert_eq!(data.assigned[0]["number"], 42);
    data.assigned = vec![Arc::new(json!({"id":"I1","title":"Latest"}))];
    pending.reconcile(&mut data);
    assert_eq!(data.assigned.len(), 1);
    assert_eq!(data.assigned[0]["title"], "Latest");
    assert!(pending.created.is_empty());
}

#[derive(Default)]
pub struct PendingPulls {
    created: Vec<(std::time::Instant, V)>,
    removed: HashMap<String, Option<std::time::Instant>>,
}

#[derive(Default)]
pub struct RemovedPull {
    assigned: Option<(usize, Arc<V>)>,
    review: Option<(usize, Arc<V>)>,
}

impl RemovedPull {
    fn take(data: &mut Overview, id: &str) -> Self {
        let remove = |list: &mut Vec<Arc<V>>| {
            let at = list.iter().position(|row| row["id"] == id)?;
            Some((at, list.remove(at)))
        };
        Self {
            assigned: remove(&mut data.assigned),
            review: remove(&mut data.reviews),
        }
    }
    fn restore(self, data: &mut Overview) {
        for (list, saved) in [
            (&mut data.assigned, self.assigned),
            (&mut data.reviews, self.review),
        ] {
            if let Some((at, row)) = saved
                && !list.iter().any(|other| other["id"] == row["id"])
            {
                list.insert(at.min(list.len()), row);
            }
        }
    }
}

impl PendingPulls {
    pub fn insert_issue(&mut self, data: &mut Overview, created: &V, repo_name: &str) {
        let issue = json!({
            "__typename":"Issue", "id":created["node_id"], "number":created["number"],
            "title":created["title"], "url":created["html_url"], "state":"OPEN",
            "createdAt":created["created_at"], "updatedAt":created["updated_at"],
            "repository":{"nameWithOwner":repo_name}, "author":data.viewer,
            "assignees":{"nodes":created["assignees"]}
        });
        self.track_created(data, issue);
    }

    pub fn insert(
        &mut self,
        data: &mut Overview,
        created: &V,
        repo_name: &str,
        body: &str,
        reviewers: &[String],
    ) {
        let pull = json!({
            "__typename":"PullRequest", "id":created["node_id"], "number":created["number"],
            "title":created["title"], "url":created["html_url"], "body":body,
            "repository":{"nameWithOwner":repo_name}, "headRefOid":created["head"]["sha"], "headRefName":created["head"]["ref"],
            "isDraft":created["draft"], "author":data.viewer, "assignees":{"nodes":[data.viewer]},
            "reviewRequests":{"nodes":reviewers.iter().map(|login| json!({"requestedReviewer":{"login":login}})).collect::<Vec<_>>()}
        });
        self.track_created(data, pull);
    }
    fn track_created(&mut self, data: &mut Overview, item: V) {
        if !text(&item, "id").is_empty() && !data.assigned.iter().any(|p| p["id"] == item["id"]) {
            data.assigned.insert(0, Arc::new(item.clone()));
            self.created.push((std::time::Instant::now(), item));
        }
    }
    pub fn hidden(&self, id: &str) -> bool {
        self.removed.contains_key(id)
    }
    pub fn begin_merge_issues(
        &mut self,
        data: &mut Overview,
        pull: &V,
    ) -> Vec<(String, RemovedPull)> {
        let base = text(pull, "baseRefName");
        let default = text(&pull["repository"]["defaultBranchRef"], "name");
        if !default.is_empty() && base != default {
            return vec![];
        }
        // Detail pages call this connection "related". A plain Refs link or
        // a matching branch name groups rows but doesn't close an issue.
        let mut ids = HashSet::new();
        for field in ["closingIssuesReferences", "related"] {
            for r in nodes(&pull[field]["nodes"]) {
                ids.insert(text(r, "id"));
            }
        }
        let targets: Vec<_> = data
            .assigned
            .iter()
            .filter(|row| !pr(row))
            .filter(|issue| {
                ids.contains(text(issue, "id"))
                    || nodes(&issue["closedByPullRequestsReferences"]["nodes"])
                        .iter()
                        .any(|r| r["id"] == pull["id"])
                    || (repo(issue) == repo(pull)
                        && text(pull, "body").lines().any(|line| {
                            line.trim()
                                .eq_ignore_ascii_case(&format!("Closes #{}", number(issue)))
                        }))
            })
            .map(|issue| text(issue, "id").to_owned())
            .filter(|id| !id.is_empty() && !self.hidden(id))
            .collect();
        targets
            .into_iter()
            .map(|id| {
                let saved = self.begin_remove(data, &id);
                (id, saved)
            })
            .collect()
    }
    pub fn begin_remove(&mut self, data: &mut Overview, id: &str) -> RemovedPull {
        self.removed.insert(id.to_owned(), None);
        RemovedPull::take(data, id)
    }
    pub fn finish_remove(
        &mut self,
        data: &mut Overview,
        id: &str,
        saved: RemovedPull,
        success: bool,
    ) {
        if success {
            self.created.retain(|(_, row)| row["id"] != id);
            self.removed
                .insert(id.to_owned(), Some(std::time::Instant::now()));
        } else {
            self.removed.remove(id);
            saved.restore(data);
        }
    }
    pub fn reconcile(&mut self, data: &mut Overview) {
        self.created.retain(|(at, pull)| {
            if at.elapsed().as_secs() >= 120 || data.assigned.iter().any(|p| p["id"] == pull["id"])
            {
                return false;
            }
            data.assigned.insert(0, Arc::new(pull.clone()));
            true
        });
        // Ignore stale searches until GitHub reflects the close or merge.
        self.removed.retain(|id, confirmed| {
            if confirmed.is_some_and(|at| at.elapsed().as_secs() >= 120) {
                return false;
            }
            let stale = RemovedPull::take(data, id);
            confirmed.is_none() || stale.assigned.is_some() || stale.review.is_some()
        });
    }
}

#[test]
fn closing_pull_hides_both_lists_during_refresh_and_restores_on_error() {
    let mut pending = PendingPulls::default();
    let row = Arc::new(json!({"id":"P"}));
    let mut data = Overview {
        assigned: vec![Arc::new(json!({"id":"I"})), row.clone()],
        reviews: vec![row.clone()],
        ..Default::default()
    };
    let saved = pending.begin_remove(&mut data, "P");
    assert_eq!(data.assigned.len(), 1);
    assert!(data.reviews.is_empty());
    data.reviews.push(row.clone());
    pending.reconcile(&mut data);
    assert!(data.reviews.is_empty());
    pending.finish_remove(&mut data, "P", saved, false);
    assert_eq!(data.assigned[1]["id"], "P");
    assert_eq!(data.reviews.len(), 1);
    let saved = pending.begin_remove(&mut data, "P");
    pending.finish_remove(&mut data, "P", saved, true);
    data.assigned.push(row);
    pending.reconcile(&mut data);
    assert_eq!(data.assigned.len(), 1);
    pending.reconcile(&mut data);
    assert!(!pending.hidden("P"));
}
pub fn dependency(item: &V) -> bool {
    pr(item)
        && matches!(
            text(&item["author"], "login"),
            "dependabot" | "renovate" | "dependabot[bot]" | "renovate[bot]"
        )
}
pub fn pull_files(api: &Backend, item: &V) -> Result<Vec<V>> {
    file_pages(item["changedFiles"].as_u64().unwrap_or(0), |page| {
        let mut result = api.json(
            &format!(
                "/repos/{}/pulls/{}/files?per_page=100&page={page}",
                repo(item),
                number(item)
            ),
            None,
        )?;
        Ok(match result.take() {
            V::Array(files) => files,
            _ => vec![],
        })
    })
}

/// Loads the expected pages side by side. The count may be outdated, so the last page decides.
fn file_pages(expected: u64, load: impl Fn(u64) -> Result<Vec<V>> + Sync) -> Result<Vec<V>> {
    const LAST: u64 = 30;
    const PARALLEL: u64 = 6;
    let known = expected.div_ceil(100).clamp(1, LAST);
    let mut files = vec![];
    let mut next = 1;
    while next <= LAST {
        let end = if next <= known {
            known.min(next + PARALLEL - 1)
        } else {
            next
        };
        let load = &load;
        let batches: Vec<_> = std::thread::scope(|s| {
            let rest: Vec<_> = (next + 1..=end).map(|p| s.spawn(move || load(p))).collect();
            let first = load(next);
            std::iter::once(first)
                .chain(rest.into_iter().map(|page| {
                    page.join()
                        .unwrap_or(Err("Could not load the changed files."))
                }))
                .collect()
        });
        for batch in batches {
            let batch = batch?;
            let full = batch.len() >= 100;
            files.extend(batch);
            if !full {
                return Ok(files);
            }
        }
        next = end + 1;
    }
    Ok(files)
}

#[test]
fn changed_files_keep_their_order_for_any_expected_count() {
    use std::sync::atomic::{AtomicU64, Ordering};
    for (total, expected) in [
        (0, 0),
        (40, 40),
        (250, 0),
        (250, 250),
        (250, 900),
        (1234, 700),
        (4000, 4000),
    ] {
        let calls = AtomicU64::new(0);
        let files = file_pages(expected, |page| {
            calls.fetch_add(1, Ordering::Relaxed);
            Ok(((page - 1) * 100..(page * 100).min(total))
                .map(V::from)
                .collect())
        })
        .unwrap();
        assert_eq!(files, (0..total.min(3000)).map(V::from).collect::<Vec<_>>());
        if expected == total {
            assert_eq!(calls.into_inner(), total.div_ceil(100).clamp(1, 30));
        }
    }
    assert_eq!(
        file_pages(300, |page| if page == 2 {
            Err("offline")
        } else {
            Ok(vec![V::Null; 100])
        }),
        Err("offline")
    );
}

#[test]
fn build_is_hidden_for_linked_pulls_even_outside_dashboard_filters() {
    let data = Overview::default();
    for field in ["related", "closedByPullRequestsReferences"] {
        let mut issue = json!({"id":"I"});
        assert!(!data.has_pull(&issue));
        issue[field] = json!({"nodes":[{"id":"P"}]});
        assert!(data.has_pull(&issue));
    }
}

#[test]
fn created_pull_survives_search_lag_and_is_replaced_once() {
    let issue = Arc::new(json!({"id":"I","number":42,"repository":{"nameWithOwner":"org/repo"}}));
    let linked = |issue: &Arc<V>, pull: &Arc<V>| links(&[issue, pull]).1.contains("P");
    let mut pending = PendingPulls::default();
    let mut data = Overview::default();
    pending.insert(
        &mut data,
        &json!({"node_id":"P","number":91}),
        "org/repo",
        "Details\n\nCloses #42",
        &[],
    );
    assert!(linked(&issue, &data.assigned[0]));
    data.assigned.clear();
    pending.reconcile(&mut data);
    assert!(linked(&issue, &data.assigned[0]));
    Arc::make_mut(&mut data.assigned[0])["title"] = json!("Updated");
    pending.reconcile(&mut data);
    assert_eq!(data.assigned.len(), 1);
    assert_eq!(data.assigned[0]["title"], "Updated");
    Arc::make_mut(&mut data.assigned[0])["body"] = json!("Closes #420");
    assert!(!linked(&issue, &data.assigned[0]));
    assert!(!data.has_pull(&issue));
    Arc::make_mut(&mut data.assigned[0])["body"] = json!("Refs #42");
    assert!(data.has_pull(&issue));
    Arc::make_mut(&mut data.assigned[0])["body"] = json!("");
    Arc::make_mut(&mut data.assigned[0])["closingIssuesReferences"] = json!({"nodes":[{"id":"I"}]});
    assert!(linked(&issue, &data.assigned[0]));
    data.assigned.clear();
    pending.reconcile(&mut data);
    assert!(data.assigned.is_empty());
}

#[cfg(test)]
mod performance_tests {
    use super::*;
    fn row(id: &str) -> V {
        json!({"id":id,"__typename":"Issue","updatedAt":"t1","repository":{"nameWithOwner":"org/repo"}})
    }
    fn full(id: &str) -> V {
        let mut v = row(id);
        restore_fields(
            &mut v,
            &json!({"number":1,"title":"Title","url":"https://github.com"}),
        );
        v
    }

    #[test]
    fn linked_pulls_can_load_before_authored_search_finishes() {
        let (sent, received) = std::sync::mpsc::channel();
        let received = std::sync::Mutex::new(received);
        let data = overview_with(&|req| {
            let vars = &req["variables"];
            if vars["ids"].is_array() {
                assert_eq!(vars["ids"], json!(["P"]));
                sent.send(()).unwrap();
                return Ok(json!({"data":{"nodes":[{"id":"P","__typename":"PullRequest","state":"OPEN"}]}}));
            }
            let query = text(vars, "q");
            if query.contains("author:@me") {
                received.lock().unwrap().recv_timeout(std::time::Duration::from_secs(3)).unwrap();
            }
            let rows = if query.contains("assignee:@me") {
                json!([{"id":"I","__typename":"Issue","closedByPullRequestsReferences":{"nodes":[{"id":"P"}]}}])
            } else { json!([]) };
            Ok(json!({"data":{"search":{"nodes":rows}}}))
        }, None).unwrap();
        assert_eq!(data.assigned[1]["id"], "P");
    }

    #[test]
    fn refresh_reuses_unchanged_rows_and_fetches_only_missing_fields() {
        let previous = Overview {
            viewer: V::Null,
            assigned: vec![
                Arc::new(full("A")),
                Arc::new(full("B")),
                Arc::new(full("C")),
            ],
            reviews: vec![],
        };
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let fresh=overview_with(&|req|{
            let vars=&req["variables"];
            if vars["ids"].is_array() {
                assert_eq!(vars["ids"],json!(["B","D"]));
                calls.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                return Ok(json!({"data":{"nodes":[full("B"),full("D")]}}));
            }
            let mut rows=vec![];
            if text(vars,"q").contains("assignee:") {
                if vars["cursor"].is_null() {
                    let mut b=row("B"); b["updatedAt"]=json!("t2");
                    return Ok(json!({"data":{"search":{"nodes":[row("A"),b],"pageInfo":{"hasNextPage":true,"endCursor":"next"}}}}));
                }
                assert_eq!(vars["cursor"],"next");
                rows.push(row("D"));
            }
            Ok(json!({"data":{"search":{"nodes":rows}}}))
        },Some(&previous)).unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert!(Arc::ptr_eq(&previous.assigned[0], &fresh.assigned[0]));
        assert_eq!(fresh.assigned.len(), 3);
        assert_eq!(fresh.assigned[1]["updatedAt"], "t2");
        assert_eq!(fresh.assigned[2]["id"], "D");
        assert_eq!(fresh.assigned[2]["title"], "Title");
    }

    #[test]
    fn live_fields_override_cached_status_without_a_new_commit() {
        let mut old = full("A");
        old["commits"] = json!({"state":"PENDING"});
        let mut new = row("A");
        new["commits"] = json!({"state":"SUCCESS"});
        assert!(same_version(&old, &new));
        restore_fields(&mut new, &old);
        assert_eq!(new["commits"]["state"], "SUCCESS");
        new["headRefOid"] = json!("other");
        assert!(!same_version(&old, &new));
    }

    #[test]
    fn missing_project_access_is_remembered_across_searches() {
        let calls = Mutex::new(vec![]);
        let request = |body: V| {
            let projects = text(&body, "query").contains("projectItems");
            calls.lock().unwrap().push(projects);
            Ok(if projects {
                json!({"data":null,"errors":[{"type":"INSUFFICIENT_SCOPES","message":"The 'projectItems' field requires read:project"}]})
            } else {
                json!({"data":{"search":{"nodes":[full("A")]}}})
            })
        };
        let projects = failures::Projects::default();
        let run = || search(&request, &projects, probe::REVIEWS, &Index::new()).unwrap();
        assert_eq!(run().1.len(), 1);
        run();
        assert_eq!(*calls.lock().unwrap(), [true, false, false]);
        projects.reset();
        run();
        assert_eq!(calls.lock().unwrap().len(), 5);
    }

    #[test]
    fn unrelated_errors_keep_projects_and_partial_rows() {
        let projects = failures::Projects::default();
        let request = |_: V| {
            Ok(json!({"data":{"search":{"nodes":[null,full("A")]}},
                "errors":[{"type":"FORBIDDEN","path":["search","nodes",0]}]}))
        };
        let (_, rows, _) = search(&request, &projects, probe::REVIEWS, &Index::new()).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(projects.available());
        let failed = |_: V| Ok(json!({"data":{"search":null},"errors":[{"type":"NOT_FOUND"}]}));
        assert_eq!(
            search(&failed, &projects, probe::REVIEWS, &Index::new()).unwrap_err(),
            failures::graphql(&failed(V::Null).unwrap())
        );
    }

    #[test]
    fn branch_links_work_for_fetched_and_cached_pulls() {
        let mut issue = row("I");
        issue["number"] = json!(452);
        // GitHub only returns the branch if the query asks for it.
        let pull = |query: &str| {
            let mut pull = json!({"id":"P","__typename":"PullRequest","updatedAt":"t1","headRefOid":"sha","repository":{"nameWithOwner":"org/repo"}});
            if query.contains("headRefName") {
                pull["headRefName"] = json!("feature/452-login");
            }
            if query.contains("title body") {
                restore_fields(
                    &mut pull,
                    &json!({"number":9,"title":"Login","body":"","url":"u"}),
                );
            }
            pull
        };
        let details = Mutex::new(0);
        let request = |body: V| {
            let query = text(&body, "query");
            if body["variables"]["ids"].is_array() {
                *details.lock().unwrap() += 1;
                return Err("Cached rows need no details.");
            }
            let rows = if text(&body["variables"], "q").contains("assignee:") {
                let mut issue = issue.clone();
                restore_fields(&mut issue, &json!({"title":"Test login","url":"u"}));
                json!([issue, pull(query)])
            } else {
                json!([])
            };
            Ok(json!({"data":{"search":{"nodes":rows}}}))
        };
        let nested = |data: &Overview| {
            let rows: Vec<_> = data.assigned.iter().collect();
            links(&rows).1.contains("P")
        };
        let fetched = overview_with(&request, None).unwrap();
        assert!(nested(&fetched));
        // Rows saved by older versions have no branch.
        let mut old = fetched.clone();
        for row in &mut old.assigned {
            Arc::make_mut(row)
                .as_object_mut()
                .unwrap()
                .remove("headRefName");
        }
        assert!(!nested(&old));
        let refreshed = overview_with(&request, Some(&old)).unwrap();
        assert!(nested(&refreshed));
        assert_eq!(refreshed.assigned[1]["title"], "Login");
        assert_eq!(*details.lock().unwrap(), 0);
    }

    #[test]
    fn snapshots_open_without_a_connection_and_are_marked() {
        let mut api = crate::api::test_backend("one");
        assert!(Overview::cached(&api).is_none());
        api.cache = Some(crate::cache::test_cache("one"));
        let data = Overview {
            viewer: json!({"login":"me"}),
            assigned: vec![Arc::new(full("A"))],
            reviews: vec![],
        };
        data.save(&api);
        let (snapshot, at) = Overview::cached(&api).unwrap();
        assert!(failures::now().abs_diff(at as u64) < 5);
        assert_eq!(snapshot.assigned[0]["snapshot"], true);
        assert_eq!(snapshot.assigned[0]["title"], "Title");
        // Fresh rows replace marked ones, but reuse their unchanged fields.
        let fresh = overview_with(
            &|req| {
                assert!(req["variables"]["ids"].is_null());
                Ok(json!({"data":{"viewer":{"login":"me"},"search":{"nodes":[row("A")]}}}))
            },
            Some(&snapshot),
        )
        .unwrap();
        assert_eq!(fresh.assigned[0], data.assigned[0]);
        assert!(!fresh.unchanged(&snapshot));
    }
}

#[test]
fn partial_search_preserves_assigned_metadata_in_either_order() {
    for assigned_first in [true, false] {
        let mut data = Overview::default();
        let assigned = vec![Arc::new(json!({"id":"one","links":true}))];
        let authored = vec![Arc::new(json!({"id":"one"})), Arc::new(json!({"id":"two"}))];
        if assigned_first {
            data.include(SearchPart::Assigned, assigned);
            data.include(SearchPart::Authored, authored);
        } else {
            data.include(SearchPart::Authored, authored);
            data.include(SearchPart::Assigned, assigned);
        }
        assert_eq!(data.assigned.len(), 2);
        assert_eq!(data.assigned[0]["links"], true);
        assert_eq!(data.assigned[1]["id"], "two");
    }
}

#[test]
fn failed_issue_close_restores_its_position_after_refresh() {
    let mut pending = PendingPulls::default();
    let mut data = Overview {
        assigned: vec![
            Arc::new(json!({"id":"A"})),
            Arc::new(json!({"id":"B","__typename":"Issue"})),
        ],
        ..Default::default()
    };
    let mut refresh = data.clone();
    let saved = pending.begin_remove(&mut data, "B");
    pending.reconcile(&mut refresh);
    assert_eq!(refresh.assigned.len(), 1);
    pending.finish_remove(&mut refresh, "B", saved, false);
    assert_eq!(refresh.assigned[1]["id"], "B");
    assert!(!pending.hidden("B"));
}

#[test]
fn older_branch_links_are_scoped_and_explicit_references_win() {
    let issue = Arc::new(json!({"id":"I","number":452,"repository":{"nameWithOwner":"a/b"}}));
    let mut pull = Arc::new(
        json!({"id":"P","__typename":"PullRequest","headRefName":"feature/452-test-login","repository":{"nameWithOwner":"a/b"}}),
    );
    let linked = |pull: &Arc<V>| links(&[&issue, pull]).1.contains("P");
    assert!(linked(&pull));
    let data = Overview {
        assigned: vec![issue.clone(), pull.clone()],
        ..Default::default()
    };
    assert!(data.has_pull(&issue));
    assert_eq!(
        filtered_groups(&data, 1, false).values().flatten().count(),
        2
    );
    Arc::make_mut(&mut pull)["body"] = json!("Refs #453");
    assert!(!linked(&pull));
    Arc::make_mut(&mut pull)["body"] = json!("");
    Arc::make_mut(&mut pull)["repository"]["nameWithOwner"] = json!("other/repo");
    assert!(!linked(&pull));
    assert_eq!(
        branch_issue("feat/#446-require-current-password"),
        Some(446)
    );
    assert_eq!(branch_issue("codex/diffy-452-0"), None);
    assert_eq!(branch_issue("fix/452x-something"), None);
    assert_eq!(branch_issue("feature/0-test"), None);
}

#[test]
fn refreshed_pulls_keep_explicit_issue_links_after_cache_reuse() {
    let old = json!({"__typename":"PullRequest","id":"P","number":459,"url":"https://github.com/org/app/pull/459","title":"Login","updatedAt":"t","body":"Summary\n\nRefs #452","repository":{"nameWithOwner":"org/app"}});
    let mut fresh = json!({"__typename":"PullRequest","id":"P","updatedAt":"t","headRefName":"feature/123-old","repository":{"nameWithOwner":"org/app"}});
    assert!(same_version(&old, &fresh));
    restore_fields(&mut fresh, &old);
    assert_eq!(referenced_issues(&fresh).collect::<Vec<_>>(), [452]);
}

#[test]
fn merge_hides_closing_issues_and_restores_order_on_failure() {
    let pull = json!({"id":"P","__typename":"PullRequest","baseRefName":"main","repository":{"nameWithOwner":"org/app","defaultBranchRef":{"name":"main"}},"closingIssuesReferences":{"nodes":[{"id":"I"}]},"body":"Refs #3"});
    let mut data = Overview {
        assigned: vec![
            Arc::new(json!({"id":"I"})),
            Arc::new(pull.clone()),
            Arc::new(json!({"id":"J","closedByPullRequestsReferences":{"nodes":[{"id":"P"}]}})),
            Arc::new(json!({"id":"K","number":3,"repository":{"nameWithOwner":"org/app"}})),
        ],
        ..Default::default()
    };
    let original = data.assigned.clone();
    let mut pending = PendingPulls::default();
    let saved = pending.begin_merge_issues(&mut data, &pull);
    assert_eq!(
        data.assigned,
        vec![original[1].clone(), original[3].clone()]
    );
    for (id, row) in saved.into_iter().rev() {
        pending.finish_remove(&mut data, &id, row, false);
    }
    assert_eq!(data.assigned, original);
    let mut other = pull.clone();
    other["baseRefName"] = json!("develop");
    assert!(pending.begin_merge_issues(&mut data, &other).is_empty());
    for (id, row) in pending.begin_merge_issues(&mut data, &pull) {
        pending.finish_remove(&mut data, &id, row, true);
    }
    data.assigned = original;
    pending.reconcile(&mut data);
    assert_eq!(data.assigned.len(), 2);
}
