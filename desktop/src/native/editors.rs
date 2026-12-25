//! Inline editors on todo rows: the project status chip and the "blocked by" icon.
//! Also the GitHub Projects and issue helpers the new-issue dialog shares.
use super::*;
pub(super) mod workflow;
use gpui::{Anchor, MouseButton, anchored, deferred};

// ---------- GitHub helpers ----------

pub(super) fn gql(api: &api::Backend, query: &str, variables: V) -> Result<V> {
    let v = api.json(
        "/graphql",
        Some(json!({"query": query, "variables": variables})),
    )?;
    if !v["errors"].is_null() || v["data"].is_null() {
        return Err(api::failures::graphql(&v));
    }
    Ok(v["data"].clone())
}

#[derive(Clone, Default)]
pub(super) struct Project {
    pub id: String,
    pub title: String,
    pub status_field: Option<String>,
    /// (option id, name, color)
    pub statuses: Vec<(String, String, String)>,
    pub sprint_field: Option<String>,
    /// (iteration id, title, current)
    pub sprints: Vec<(String, String, bool)>,
}

const FIELDS: &str = r#"query($ids:[ID!]!){nodes(ids:$ids){... on ProjectV2{id title fields(first:50){nodes{__typename ... on ProjectV2FieldCommon{id name dataType} ... on ProjectV2SingleSelectField{options{id name color}} ... on ProjectV2IterationField{configuration{iterations{id title startDate duration}}}}}}}}"#;

fn project_fields(api: &api::Backend, id: &str) -> Result<Project> {
    let data = gql(api, FIELDS, json!({ "ids": [id] }))?;
    parse_project(&data["nodes"][0])
}

fn parse_project(node: &V) -> Result<Project> {
    if text(node, "id").is_empty() {
        return Err("Project not found.");
    }
    let fields = nodes(&node["fields"]["nodes"]);
    let named = |kind: &str, names: &[&str]| {
        fields.iter().find(|f| {
            f["dataType"] == kind && names.contains(&text(f, "name").to_lowercase().as_str())
        })
    };
    let status = named("SINGLE_SELECT", &["status"]);
    let sprint = named("ITERATION", &["sprint", "iteration"])
        .or_else(|| fields.iter().find(|f| f["dataType"] == "ITERATION"));
    let today = jiff::Zoned::now().date();
    let mut sprints: Vec<(String, String, bool)> = sprint
        .map(|f| nodes(&f["configuration"]["iterations"]))
        .unwrap_or_default()
        .iter()
        .map(|it| {
            let current = text(it, "startDate")
                .parse::<jiff::civil::Date>()
                .ok()
                .zip(it["duration"].as_i64())
                .is_some_and(|(start, days)| {
                    start <= today
                        && start
                            .checked_add(jiff::Span::new().days(days))
                            .is_ok_and(|end| today < end)
                });
            (
                text(it, "id").to_owned(),
                text(it, "title").to_owned(),
                current,
            )
        })
        .collect();
    sprints.sort_by_key(|s| !s.2);
    Ok(Project {
        id: text(node, "id").to_owned(),
        title: text(node, "title").to_owned(),
        status_field: status.map(|f| text(f, "id").to_owned()),
        statuses: status
            .map(|f| nodes(&f["options"]))
            .unwrap_or_default()
            .iter()
            .map(|o| {
                (
                    text(o, "id").to_owned(),
                    text(o, "name").to_owned(),
                    text(o, "color").to_owned(),
                )
            })
            .collect(),
        sprint_field: sprint.map(|f| text(f, "id").to_owned()),
        sprints,
    })
}

const PROJECTS: &str = r#"query($owner:String!,$name:String!){viewer{projectsV2(first:20,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{id title closed}}} repository(owner:$owner,name:$name){projectsV2(first:20,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{id title closed}} owner{... on Organization{projectsV2(first:30,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{id title closed}}}}}}"#;

/// Open projects an issue of this repository could be added to, with their fields.
pub(super) fn projects(api: &api::Backend, repo: &str) -> Result<Vec<Project>> {
    let (owner, name) = repo.split_once('/').ok_or("Invalid repository.")?;
    let data = gql(api, PROJECTS, json!({"owner": owner, "name": name}))?;
    let mut seen = HashSet::new();
    let mut ids = vec![];
    for list in [
        &data["repository"]["projectsV2"]["nodes"],
        &data["repository"]["owner"]["projectsV2"]["nodes"],
        &data["viewer"]["projectsV2"]["nodes"],
    ] {
        for p in nodes(list) {
            if p["closed"] != true && seen.insert(text(p, "id").to_owned()) {
                ids.push(text(p, "id").to_owned())
            }
        }
    }
    ids.truncate(8);
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let fields = gql(api, FIELDS, json!({"ids":ids}))?;
    nodes(&fields["nodes"])
        .iter()
        .filter(|n| !n.is_null())
        .map(parse_project)
        .collect()
}

fn ensure_item(api: &api::Backend, project: &str, content: &str) -> Result<String> {
    let data = gql(
        api,
        "mutation($input:AddProjectV2ItemByIdInput!){addProjectV2ItemById(input:$input){item{id}}}",
        json!({"input": {"projectId": project, "contentId": content}}),
    )?;
    Ok(text(&data["addProjectV2ItemById"]["item"], "id").to_owned())
}

fn set_field(
    api: &api::Backend,
    project: &str,
    item: &str,
    field: &str,
    value: Option<V>,
) -> Result<()> {
    match value {
        None => gql(
            api,
            "mutation($input:ClearProjectV2ItemFieldValueInput!){clearProjectV2ItemFieldValue(input:$input){projectV2Item{id}}}",
            json!({"input": {"projectId": project, "itemId": item, "fieldId": field}}),
        ),
        Some(value) => gql(
            api,
            "mutation($input:UpdateProjectV2ItemFieldValueInput!){updateProjectV2ItemFieldValue(input:$input){projectV2Item{id}}}",
            json!({"input": {"projectId": project, "itemId": item, "fieldId": field, "value": value}}),
        ),
    }
    .map(|_| ())
}

/// Adds the issue to the project (if needed) and sets its status and sprint.
pub(super) fn place(
    api: &api::Backend,
    project: &Project,
    content: &str,
    status: Option<&str>,
    sprint: Option<&str>,
) -> Result<()> {
    let item = ensure_item(api, &project.id, content)?;
    if let (Some(field), Some(option)) = (&project.status_field, status) {
        set_field(
            api,
            &project.id,
            &item,
            field,
            Some(json!({ "singleSelectOptionId": option })),
        )?
    }
    if let (Some(field), Some(sprint)) = (&project.sprint_field, sprint) {
        set_field(
            api,
            &project.id,
            &item,
            field,
            Some(json!({ "iterationId": sprint })),
        )?
    }
    Ok(())
}

pub(super) fn set_blocked(
    api: &api::Backend,
    issue: &str,
    blocking: &str,
    add: bool,
) -> Result<()> {
    let name = if add {
        "addBlockedBy"
    } else {
        "removeBlockedBy"
    };
    gql(
        api,
        &format!(
            "mutation($issue:ID!,$blocking:ID!){{{name}(input:{{issueId:$issue,blockingIssueId:$blocking}}){{clientMutationId}}}}"
        ),
        json!({"issue": issue, "blocking": blocking}),
    )
    .map(|_| ())
}

/// Open issues to pick as blockers: the repository's own when the query is empty,
/// otherwise a search in the owner's account; "owner/repo#12" or "#12" resolve directly.
pub(super) fn search_issues(api: &api::Backend, repo: &str, query: &str) -> Result<Vec<V>> {
    let q = query.trim();
    let fields = "id number title state repository{nameWithOwner}";
    let reference = q
        .rsplit_once('#')
        .and_then(|(r, n)| Some((if r.is_empty() { repo } else { r }, n.parse::<u64>().ok()?)));
    if let Some((r, n)) = reference
        && let Some((owner, name)) = r.split_once('/')
    {
        let data = gql(
            api,
            &format!(
                "query($o:String!,$n:String!,$i:Int!){{repository(owner:$o,name:$n){{issue(number:$i){{{fields}}}}}}}"
            ),
            json!({"o": owner, "n": name, "i": n}),
        )?;
        let issue = &data["repository"]["issue"];
        return Ok(if issue.is_null() {
            vec![]
        } else {
            vec![issue.clone()]
        });
    }
    let search = if q.is_empty() && !repo.is_empty() {
        format!("is:issue is:open archived:false repo:{repo} sort:updated-desc")
    } else {
        // Every account the viewer works in: their own, their organisations and the repo owner.
        let mut owners = vec![repo.split('/').next().unwrap_or_default().to_owned()];
        if let Ok(me) = gql(
            api,
            "query{viewer{login organizations(first:30){nodes{login}}}}",
            json!({}),
        ) {
            owners.push(text(&me["viewer"], "login").to_owned());
            for org in nodes(&me["viewer"]["organizations"]["nodes"]) {
                owners.push(text(org, "login").to_owned())
            }
        }
        owners.retain(|o| !o.is_empty());
        owners.dedup();
        let scope = owners
            .iter()
            .map(|o| format!("user:{o}"))
            .collect::<Vec<_>>()
            .join(" ");
        format!("is:issue is:open archived:false {scope} {q} sort:updated-desc")
    };
    let data = gql(
        api,
        &format!(
            "query($q:String!){{search(query:$q,type:ISSUE,first:20){{nodes{{__typename ... on Issue{{{fields}}}}}}}}}"
        ),
        json!({ "q": search }),
    )?;
    let mut list: Vec<V> = nodes(&data["search"]["nodes"])
        .iter()
        .filter(|n| n["__typename"] == "Issue")
        .cloned()
        .collect();
    list.sort_by_key(|i| repo_of(i) != repo);
    Ok(list)
}

fn repo_of(issue: &V) -> &str {
    text(&issue["repository"], "nameWithOwner")
}

/// "#12 Title" within the repository, "owner/repo#12 Title" elsewhere.
pub(super) fn issue_label(issue: &V, repo: &str) -> String {
    let r = repo_of(issue);
    let prefix = if r == repo || r.is_empty() {
        String::new()
    } else {
        r.to_owned()
    };
    format!("{prefix}#{} {}", number(issue), text(issue, "title"))
}

pub(super) fn status_color(color: &str) -> u32 {
    match color {
        "PURPLE" => 0xb589fa,
        "YELLOW" | "ORANGE" => GOLD,
        "BLUE" => 0x4493f8,
        "RED" => RED,
        "PINK" => 0xdb61a2,
        "GRAY" => DIM,
        _ => GREEN,
    }
}

fn status_symbol(name: &str, color: u32) -> (&'static str, u32) {
    match name.trim().to_ascii_lowercase().as_str() {
        "todo" | "to do" => ("todo", MUTED),
        "in progress" => ("appearance", GOLD),
        "in review" | "review" => ("review-eye", 0xb589fa),
        "done" | "completed" => ("check", color),
        _ => ("todo", color),
    }
}

fn status_mark(name: &str, color: u32) -> Div {
    let (symbol, tint) = status_symbol(name, color);
    row().flex_none().child(icon(symbol, tint).size(px(13.)))
}

#[test]
fn status_symbols_preserve_custom_project_colors() {
    assert_eq!(status_symbol("To Do", GREEN), ("todo", MUTED));
    assert_eq!(status_symbol("in PROGRESS", GREEN), ("appearance", GOLD));
    assert_eq!(status_symbol("In review", GREEN).0, "review-eye");
    assert_eq!(status_symbol("Blocked", RED), ("todo", RED));
}

// ---------- state ----------

#[derive(PartialEq, Clone, Copy)]
pub(super) enum Kind {
    Status,
    Blocked,
    Reviewer,
    AddReviewer,
    Labels,
    Assignees,
}

pub(super) enum Loaded {
    /// The item is on a board: that project's fields.
    Board(Project, String),
    /// Not on a board yet: projects to add it to.
    Projects(Vec<Project>),
    Issues(Vec<V>),
    People(Vec<V>),
    Labels(Vec<V>),
}

pub(super) struct Editor {
    pub kind: Kind,
    pub row: String,
    pub item: V,
    pub loaded: Option<Result<Loaded>>,
    pub query: String,
    pub busy: bool,
    pub error: Option<&'static str>,
    generation: usize,
}

#[derive(Default)]
pub(super) struct Edits {
    pub flow: focus::State,
    pub open: Option<Editor>,
    pub reviewer_query: String,
    generation: usize,
    /// Changes made here, shown until a refresh that started afterwards arrives.
    pub status: HashMap<String, (usize, V)>,
    pending_status: HashMap<String, V>,
    pub blockers: HashMap<String, (usize, Vec<V>)>,
    pub requested: HashMap<String, usize>,
    // New requests bridge the interval between a click and GitHub's updated PR data.
    additions: HashMap<String, Vec<(V, std::time::Instant)>>,
    pub seq: usize,
}

impl Edits {
    pub(super) fn add_reviewer(&mut self, id: &str, user: V) {
        let added = self.additions.entry(id.to_owned()).or_default();
        let login = text(&user, "login");
        if let Some((existing, _)) = added
            .iter_mut()
            .find(|(u, _)| text(u, "login").eq_ignore_ascii_case(login))
        {
            *existing = user;
        } else {
            added.push((user, std::time::Instant::now()));
        }
    }

    pub(super) fn with_reviewers(&self, item: &Arc<V>) -> Arc<V> {
        let Some(added) = self.additions.get(text(item, "id")) else {
            return item.clone();
        };
        let mut result = item.clone();
        let existing = reviewers(item);
        for (user, _) in added {
            if existing
                .iter()
                .any(|(u, _)| text(u, "login").eq_ignore_ascii_case(text(user, "login")))
            {
                continue;
            }
            let requests = &mut Arc::make_mut(&mut result)["reviewRequests"]["nodes"];
            if !requests.is_array() {
                *requests = json!([]);
            }
            requests
                .as_array_mut()
                .unwrap()
                .push(json!({"requestedReviewer":user}));
        }
        result
    }

    pub(super) fn forget_reviewer(&mut self, id: &str, login: &str) {
        if let Some(users) = self.additions.get_mut(id) {
            users.retain(|(u, _)| !text(u, "login").eq_ignore_ascii_case(login));
            if users.is_empty() {
                self.additions.remove(id);
            }
        }
    }

    /// Forget local changes that a refresh started at `seq` already reflects.
    pub(super) fn settle(&mut self, seq: usize) {
        self.additions.retain(|_, users| {
            users.retain(|(_, at)| at.elapsed().as_secs() < 120);
            !users.is_empty()
        });
        self.requested.retain(|_, at| *at > seq);
        self.status.retain(|_, (at, _)| *at > seq);
        self.blockers.retain(|_, (at, _)| *at > seq);
    }
}

#[test]
fn local_reviewers_appear_immediately_and_roll_back_independently() {
    let mut edits = Edits::default();
    let item = Arc::new(json!({"id":"P"}));
    edits.add_reviewer("P", json!({"login":"Ada","avatarUrl":"image"}));
    edits.add_reviewer("P", json!({"login":"Bob"}));
    edits.settle(0);
    let shown = edits.with_reviewers(&item);
    assert_eq!(reviewers(&shown).len(), 2);
    assert_eq!(avatar_url(reviewers(&shown)[0].0), "image");
    assert!(reviewers(&item).is_empty());
    edits.forget_reviewer("P", "Bob");
    assert_eq!(
        reviewer_names(&edits.with_reviewers(&item)),
        "Reviewers · @Ada"
    );
    let remote = Arc::new(
        json!({"id":"P","reviewRequests":{"nodes":[{"requestedReviewer":{"login":"ada"}}]}}),
    );
    assert!(Arc::ptr_eq(&edits.with_reviewers(&remote), &remote));
    assert!(reviewers(&edits.with_reviewers(&Arc::new(json!({"id":"Q"})))).is_empty());
}

#[test]
fn pending_review_replaces_previous_opinion() {
    let item = json!({
        "reviewRequests":{"nodes":[{"requestedReviewer":{"login":"Alice"}}]},
        "latestOpinionatedReviews":{"nodes":[
            {"author":{"login":"alice"},"state":"CHANGES_REQUESTED"},
            {"author":{"login":"Bob"},"state":"APPROVED"}
        ]}
    });
    let users = reviewers(&item);
    assert_eq!(users.len(), 2);
    assert!(users[0].1.is_none());
    assert_eq!(users[1].1.unwrap()["state"], "APPROVED");
}

fn rest_pages(api: &api::Backend, path: &str) -> Result<Vec<V>> {
    let mut rows = vec![];
    for page in 1..=10 {
        let batch = api.json(&format!("{path}?per_page=100&page={page}"), None)?;
        let batch = batch.as_array().ok_or("Invalid GitHub response.")?;
        rows.extend_from_slice(batch);
        if batch.len() < 100 {
            break;
        }
    }
    Ok(rows)
}

fn repository_labels(api: &api::Backend, repo: &str) -> Result<Vec<V>> {
    let rows = rest_pages(api, &format!("/repos/{repo}/labels"))?;
    Ok(rows
        .iter()
        .map(|l| json!({"name":l["name"],"color":l["color"]}))
        .collect())
}

pub(super) fn repository_people(api: &api::Backend, repo: &str) -> Result<Vec<V>> {
    let people = rest_pages(api, &format!("/repos/{repo}/assignees"))?;
    Ok(people
        .iter()
        .map(|u| json!({"login":u["login"],"avatarUrl":text(u,"avatar_url")}))
        .collect())
}

fn reviewer_options(item: &V, people: &[V], query: &str) -> Vec<String> {
    let query = query.trim().trim_start_matches('@').to_ascii_lowercase();
    let mut excluded = HashSet::from([text(&item["author"], "login").to_ascii_lowercase()]);
    for (user, _) in reviewers(item) {
        excluded.insert(text(user, "login").to_ascii_lowercase());
    }
    let mut options = vec![];
    for person in people {
        let login = text(person, "login");
        let key = login.to_ascii_lowercase();
        if !key.is_empty() && key.contains(&query) && excluded.insert(key) {
            options.push(login.to_owned());
        }
    }
    // A login outside the cached first page can still be requested explicitly.
    if options.is_empty()
        && !excluded.contains(&query)
        && !query.is_empty()
        && query.len() <= 39
        && query
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        options.push(query);
    }
    options
}

#[test]
fn reviewer_picker_skips_author_existing_and_duplicate_logins() {
    let item = json!({"author":{"login":"Me"},"reviewRequests":{"nodes":[{"requestedReviewer":{"login":"Alice"}}]},
        "latestOpinionatedReviews":{"nodes":[{"author":{"login":"Bob"}}]}});
    let people = ["ME", "alice", "Bob", "Carol", "carol"].map(|login| json!({"login":login}));
    assert_eq!(reviewer_options(&item, &people, ""), ["Carol"]);
    assert_eq!(reviewer_options(&item, &people, "@car"), ["Carol"]);
    assert!(reviewer_options(&item, &people, "alice").is_empty());
    assert_eq!(reviewer_options(&item, &people, "@dave"), ["dave"]);
}

pub(super) fn reviewer_names(item: &V) -> String {
    let names = reviewers(item)
        .into_iter()
        .map(|(user, _)| format!("@{}", text(user, "login")))
        .collect::<Vec<_>>();
    if names.is_empty() {
        "No reviewers".into()
    } else {
        format!("Reviewers · {}", names.join(", "))
    }
}

fn stale_requests<'a>(before: &V, item: &'a V, viewer: &str) -> Vec<&'a V> {
    if viewer.is_empty()
        // An old offline snapshot is not the state before this change.
        || before["snapshot"] == true
        || !pr(item)
        || item["author"]["login"] != viewer
        || matches!(text(item, "state"), "CLOSED" | "MERGED")
        || !before["headRefOid"].is_string()
        || !item["headRefOid"].is_string()
        || before["headRefOid"] == item["headRefOid"]
    {
        return vec![];
    }
    let previous = nodes(&before["latestOpinionatedReviews"]["nodes"]);
    reviewers(item)
        .into_iter()
        .filter_map(|(user, review)| {
            let r = review?;
            (r["state"] == "CHANGES_REQUESTED"
                && user["login"] != viewer
                && r["id"].is_string()
                && previous
                    .iter()
                    .any(|old| old["id"] == r["id"] && old["state"] == "CHANGES_REQUESTED"))
            .then_some(user)
        })
        .collect()
}

#[test]
fn new_head_only_requests_existing_red_reviews() {
    let mut pull = json!({"__typename":"PullRequest","author":{"login":"me"},"headRefOid":"a",
        "latestOpinionatedReviews":{"nodes":[
            {"id":"1","author":{"login":"red"},"state":"CHANGES_REQUESTED"},
            {"id":"2","author":{"login":"green"},"state":"APPROVED"},
            {"id":"3","author":{"login":"pending"},"state":"CHANGES_REQUESTED"}
        ]},"reviewRequests":{"nodes":[{"requestedReviewer":{"login":"pending"}}]}});
    let before = pull.clone();
    assert!(stale_requests(&before, &pull, "me").is_empty());
    pull["headRefOid"] = json!("b");
    assert!(stale_requests(&before, &pull, "other").is_empty());
    let users = stale_requests(&before, &pull, "me");
    assert_eq!(users.len(), 1);
    assert_eq!(users[0]["login"], "red");
    let mut snapshot = before.clone();
    snapshot["snapshot"] = json!(true);
    assert!(stale_requests(&snapshot, &pull, "me").is_empty());
    pull["latestOpinionatedReviews"]["nodes"][0]["id"] = json!("new");
    assert!(stale_requests(&before, &pull, "me").is_empty());
}

fn reviewers(item: &V) -> Vec<(&V, Option<&V>)> {
    let requests = nodes(&item["reviewRequests"]["nodes"])
        .iter()
        .map(|r| (&r["requestedReviewer"], None));
    let reviews = nodes(&item["latestOpinionatedReviews"]["nodes"])
        .iter()
        .map(|r| (&r["author"], Some(r)));
    let mut seen = HashSet::new();
    requests
        .chain(reviews)
        .filter(|(user, _)| {
            let login = text(user, "login");
            !login.is_empty() && seen.insert(login.to_ascii_lowercase())
        })
        .collect()
}

impl Board {
    pub(super) fn status_of<'a>(&'a self, item: &'a V) -> &'a V {
        if let Some(v) = self.edits.pending_status.get(text(item, "id")) {
            return v;
        }
        match self.edits.status.get(text(item, "id")) {
            Some((_, v)) => v,
            None => &item["projectItems"]["nodes"][0]["status"],
        }
    }
    pub(super) fn blockers_of(&self, item: &V) -> Vec<V> {
        match self.edits.blockers.get(text(item, "id")) {
            Some((_, v)) => v.clone(),
            None => nodes(&item["blockedBy"]["nodes"])
                .iter()
                .filter(|b| b["state"] != "CLOSED")
                .cloned()
                .collect(),
        }
    }
    /// False when no editor is open to show the error.
    pub(super) fn set_editor_error(&mut self, error: Option<&'static str>) -> bool {
        match &mut self.edits.open {
            Some(e) => {
                e.error = error;
                true
            }
            None => false,
        }
    }
    pub(super) fn editing(&self, row: &str, kind: Kind) -> bool {
        self.edits
            .open
            .as_ref()
            .is_some_and(|e| e.row == row && e.kind == kind)
    }

    pub(super) fn open_editor(&mut self, kind: Kind, row: String, item: V, cx: &mut Context<Self>) {
        if self.editing(&row, kind) {
            self.edits.open = None;
            cx.notify();
            return;
        }
        if self.just_closed(&format!("{row}{}", kind as u8)) {
            return;
        }
        self.edits.generation += 1;
        self.edits.open = Some(Editor {
            kind,
            row,
            item,
            loaded: None,
            query: String::new(),
            busy: false,
            error: None,
            generation: self.edits.generation,
        });
        if kind == Kind::AddReviewer {
            self.edits.reviewer_query.clear();
            self.autofocus = Some(Field::ReviewerSearch);
        }
        if kind == Kind::Blocked {
            self.autofocus = Some(Field::Blocker)
        }
        if matches!(kind, Kind::Labels | Kind::Assignees) {
            let hint = if kind == Kind::Labels {
                "Search labels…"
            } else {
                "Search people…"
            };
            let search = self.text_entry(hint, false, "", cx);
            cx.observe(&search, |b, _, _| {
                b.nav.get_mut().index = Some(0);
                b.edits.flow.scroll.scroll_to_item(0);
            })
            .detach();
            self.focus_soon(&search, cx);
            self.edits.flow.search = Some(search);
        }
        if kind != Kind::Reviewer {
            self.load_editor(cx);
        }
        cx.notify()
    }

    pub(super) fn load_editor(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let Some(e) = self.edits.open.as_mut() else {
            return;
        };
        self.edits.generation += 1;
        e.generation = self.edits.generation;
        let generation = e.generation;
        let name = repo(&e.item).to_owned();
        let node = &e.item["projectItems"]["nodes"][0];
        let project = text(&node["project"], "id").to_owned();
        let item = text(node, "id").to_owned();
        let query = e.query.clone();
        let cached = match e.kind {
            Kind::AddReviewer | Kind::Assignees => {
                self.lookups.people.get(&name).map(Loaded::People)
            }
            Kind::Labels => self.lookups.labels.get(&name).map(Loaded::Labels),
            Kind::Status if project.is_empty() => {
                self.lookups.projects.get(&name).map(Loaded::Projects)
            }
            Kind::Status => self
                .lookups
                .fields
                .get(&project)
                .map(|p| Loaded::Board(p, item.clone())),
            Kind::Blocked if query.trim().is_empty() => {
                self.lookups.issues.get(&name).map(Loaded::Issues)
            }
            _ => None,
        };
        if let Some(value) = cached {
            if let Loaded::People(people) = &value {
                self.load_user_avatars(people.iter(), cx);
            }
            self.edits.open.as_mut().unwrap().loaded = Some(Ok(value));
            cx.notify();
            return;
        }
        let task = match e.kind {
            Kind::Reviewer => return,
            Kind::Labels => {
                let load = self
                    .lookups
                    .labels
                    .loader(&name.clone(), move || repository_labels(&api, &name));
                cx.background_spawn(async move { load().map(Loaded::Labels) })
            }
            Kind::AddReviewer | Kind::Assignees => {
                let load = self
                    .lookups
                    .people
                    .loader(&name.clone(), move || repository_people(&api, &name));
                cx.background_spawn(async move { load().map(Loaded::People) })
            }
            Kind::Status if project.is_empty() => {
                let load = self
                    .lookups
                    .projects
                    .loader(&name.clone(), move || projects(&api, &name));
                cx.background_spawn(async move { load().map(Loaded::Projects) })
            }
            Kind::Status => {
                let load = self
                    .lookups
                    .fields
                    .loader(&project.clone(), move || project_fields(&api, &project));
                cx.background_spawn(async move { load().map(|p| Loaded::Board(p, item)) })
            }
            Kind::Blocked if query.trim().is_empty() => {
                let load = self
                    .lookups
                    .issues
                    .loader(&name.clone(), move || search_issues(&api, &name, ""));
                cx.background_spawn(async move { load().map(Loaded::Issues) })
            }
            Kind::Blocked => cx.background_spawn(async move {
                search_issues(&api, &name, &query).map(Loaded::Issues)
            }),
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if let Some(e) = b.edits.open.as_mut()
                    && e.generation == generation
                {
                    if let Ok(Loaded::Projects(projects)) = &result {
                        for p in projects {
                            b.lookups.fields.put(p.id.clone(), p.clone());
                        }
                    }
                    e.loaded = Some(result);
                    if let Some(Ok(Loaded::People(people))) = &e.loaded {
                        let users = people.clone();
                        b.load_user_avatars(users.iter(), cx);
                    }
                    cx.notify()
                }
            });
        })
        .detach();
    }

    /// Typing in the open "blocked by" search.
    pub(super) fn editor_key(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(e) = self.edits.open.as_mut() else {
            return false;
        };
        if k.key == "escape" {
            self.edits.open = None;
            cx.notify();
            return true;
        }
        if e.kind != Kind::Blocked || e.busy {
            return true;
        }
        match k.key.as_str() {
            "backspace" => {
                e.query.pop();
            }
            "space" => e.query.push(' '),
            "v" if k.modifiers.control => {
                if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                    e.query.push_str(t.trim())
                }
            }
            _ => {
                if let Some(c) = &k.key_char {
                    e.query.push_str(c)
                } else if k.key.len() == 1 {
                    e.query.push_str(&k.key)
                } else {
                    return true;
                }
            }
        }
        e.loaded = None;
        self.load_editor(cx);
        cx.notify();
        true
    }

    fn choose_status(
        &mut self,
        project: Project,
        existing: Option<String>,
        option: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        let Some(e) = self.edits.open.as_mut() else {
            return;
        };
        let Some(field) = project.status_field.clone() else {
            e.error = Some("This project has no status field.");
            cx.notify();
            return;
        };
        let content = text(&e.item, "id").to_owned();
        if self.edits.pending_status.contains_key(&content) {
            return;
        }
        let owner = api.clone();
        let id = content.clone();
        self.edits.open = None;
        let chosen = option.map(|i| project.statuses[i].clone());
        let value = chosen
            .as_ref()
            .map(|(id, _, _)| json!({ "singleSelectOptionId": id }));
        let shown = chosen
            .map(|(_, name, color)| json!({"name": name, "color": color}))
            .unwrap_or(V::Null);
        self.edits.pending_status.insert(id.clone(), shown);
        let task = cx.background_spawn(async move {
            let item = match existing {
                Some(item) => item,
                None => ensure_item(&api, &project.id, &content)?,
            };
            set_field(&api, &project.id, &item, &field, value)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                let Some(shown) = b.edits.pending_status.remove(&id) else {
                    return;
                };
                match result {
                    Ok(()) => {
                        b.edits.seq += 1;
                        b.edits.status.insert(id, (b.edits.seq, shown));
                        b.refresh(cx)
                    }
                    Err(err) => b.error = Some(err),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }

    fn toggle_blocker(&mut self, blocker: V, add: bool, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let Some(e) = self.edits.open.as_mut() else {
            return;
        };
        e.busy = true;
        e.error = None;
        let issue = text(&e.item, "id").to_owned();
        let blocking = text(&blocker, "id").to_owned();
        let task = cx.background_spawn(async move { set_blocked(&api, &issue, &blocking, add) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                let Some(e) = b.edits.open.as_ref() else {
                    return;
                };
                let item = e.item.clone();
                match result {
                    Ok(()) => {
                        let mut list = b.blockers_of(&item);
                        list.retain(|x| x["id"] != blocker["id"]);
                        if add {
                            list.push(blocker.clone())
                        }
                        b.edits.seq += 1;
                        b.edits
                            .blockers
                            .insert(text(&item, "id").to_owned(), (b.edits.seq, list));
                        if let Some(e) = b.edits.open.as_mut() {
                            e.busy = false;
                            e.query.clear();
                        }
                        b.load_editor(cx);
                        b.refresh(cx)
                    }
                    Err(err) => {
                        if let Some(e) = b.edits.open.as_mut() {
                            e.busy = false;
                            e.error = Some(err)
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }

    // ---------- rendering ----------

    pub(super) fn request_stale_reviews(&mut self, before: &V, item: &V, cx: &mut Context<Self>) {
        for user in stale_requests(before, item, text(&self.data.viewer, "login")) {
            let key = format!("{}:{}", text(item, "id"), text(user, "login"));
            if !self.edits.requested.contains_key(&key) {
                self.request_reviewer(item, user, false, cx);
            }
        }
    }

    fn reviewer_menu(&self, item: &Arc<V>, cx: &mut Context<Self>) -> Div {
        let mut menu = col().gap(px(5.)).p(px(4.));
        let Some(editor) = &self.edits.open else {
            return menu;
        };
        let mut current = col()
            .id("current-reviewers")
            .max_h(px(100.))
            .overflow_y_scroll();
        for (i, (user, review)) in reviewers(item).into_iter().enumerate() {
            let login = text(user, "login");
            let key = format!("{}:{login}", text(item, "id"));
            let (status, color) = match review.filter(|_| {
                !self.rerequested.contains(&key) && !self.edits.requested.contains_key(&key)
            }) {
                None => ("Requested", GOLD),
                Some(r) if r["state"] == "APPROVED" => ("Approved", GREEN),
                Some(r) if r["state"] == "CHANGES_REQUESTED" => ("Changes requested", RED),
                _ => ("Commented", MUTED),
            };
            current = current.child(
                row()
                    .h(px(28.))
                    .flex_none()
                    .gap(px(6.))
                    .child(self.avatar(user))
                    .child(
                        label(format!("@{login}"), FG, 13.)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    )
                    .map(|row| {
                        if color != RED
                            || self.api.is_none()
                            || login == text(&self.data.viewer, "login")
                            || matches!(text(item, "state"), "MERGED" | "CLOSED")
                        {
                            return row.child(label(status, color, 12.));
                        }
                        let user = user.clone();
                        let item = item.clone();
                        row.child(
                            Self::menu_row(
                                "Re-request review",
                                ("request-again", i),
                                Some(div().child(icon("refresh", MUTED))),
                            )
                            .on_click(cx.listener(
                                move |b, _, _, cx| {
                                    cx.stop_propagation();
                                    b.edits.open = None;
                                    b.request_reviewer(&item, &user, false, cx);
                                },
                            )),
                        )
                    }),
            );
        }
        menu = menu
            .child(label("Reviewers", FG, 13.).font_weight(FontWeight::SEMIBOLD))
            .child(current)
            .child(self.input(Field::ReviewerSearch));
        let people = match &editor.loaded {
            Some(Ok(Loaded::People(people))) => people.as_slice(),
            Some(Err(_)) => {
                menu = menu.child(
                    label("Enter a GitHub username to request a review.", MUTED, 12.)
                        .whitespace_normal(),
                );
                &[]
            }
            _ => return menu.child(loading_lines(2)),
        };
        let mut list = col()
            .id("reviewer-options")
            .min_h_0()
            .max_h(px(160.))
            .overflow_y_scroll();
        let options = reviewer_options(item, people, &self.edits.reviewer_query);
        if options.is_empty() {
            list = list.child(label("No additional reviewers", MUTED, 12.).p(px(6.)));
        }
        for (i, login) in options.into_iter().enumerate() {
            let data = item.clone();
            let user = people
                .iter()
                .find(|u| text(u, "login").eq_ignore_ascii_case(&login))
                .cloned()
                .unwrap_or_else(|| json!({"login":login}));
            let busy = self
                .rerequested
                .contains(&format!("{}:{login}", text(item, "id")));
            list = list.child(
                Self::menu_row(
                    format!("@{login}"),
                    ("request-review", i),
                    Some(self.avatar(&user)),
                )
                .when(busy, |el| el.opacity(0.5).cursor_default())
                .when(!busy, |el| {
                    el.on_click(cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        b.edits.open = None;
                        b.request_reviewer(&data, &user, true, cx);
                    }))
                }),
            );
        }
        menu.child(list)
    }

    pub(super) fn reviewer_badges(
        &self,
        item: &Arc<V>,
        row_id: &str,
        hover_group: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let item = &self.edits.with_reviewers(item);
        let mut badges = row()
            .flex_none()
            .when(row_id != "page-reviewers", |el| {
                el.min_w(px(if self.compact { 64. } else { 96. }))
            })
            .justify_end()
            .gap(px(if row_id == "page-reviewers" {
                3.
            } else if self.compact {
                -9.
            } else {
                -5.
            }));
        for (i, (user, review)) in reviewers(item).into_iter().enumerate() {
            let login = text(user, "login");
            let key = format!("{}:{login}", text(item, "id"));
            let pending = review.is_none()
                || self.rerequested.contains(&key)
                || self.edits.requested.contains_key(&key);
            let (status, color, problem) = match review.filter(|_| !pending) {
                None => ("Review requested", GOLD, String::new()),
                Some(r) if r["state"] == "APPROVED" => ("Approved", GREEN, String::new()),
                Some(r) if r["state"] == "CHANGES_REQUESTED" => {
                    ("Changes requested", RED, review_problem(r))
                }
                _ => ("Commented", MUTED, String::new()),
            };
            let title = format!("@{login} - {status}");
            let row = format!("{row_id}-{login}");
            let open = self.editing(&row, Kind::Reviewer);
            let data = item.clone();
            let avatar = div()
                .rounded_full()
                .bg(rgb(color))
                .p(px(if pending || color == RED { 2. } else { 1. }))
                .child(self.avatar(user))
                .id(("reviewer", i))
                .cursor_pointer()
                .when(!open, |el| {
                    let title = title.clone();
                    let problem = problem.clone();
                    let board = cx.weak_entity();
                    let review = review.filter(|_| color == RED).cloned();
                    el.side_view(format!("reviewer-{row}"), self, cx, move |cx| {
                        tips::reviewer_tooltip(
                            &board,
                            title.clone(),
                            color,
                            problem.clone(),
                            review.as_ref(),
                            cx,
                        )
                    })
                })
                .on_click(cx.listener(move |b, _, _, cx| {
                    cx.stop_propagation();
                    b.hover_tip(&format!("reviewer-{row}"), false, cx);
                    b.open_editor(Kind::Reviewer, row.clone(), data.as_ref().clone(), cx)
                }));
            badges = badges.child(div().relative().flex_none().child(avatar).when(open, |el| {
                let mut menu = col().p(px(8.)).gap(px(6.)).child(label(title, color, 13.));
                if !pending
                    && self.api.is_some()
                    && login != text(&self.data.viewer, "login")
                    && item["state"] != "MERGED"
                    && item["state"] != "CLOSED"
                {
                    let user = user.clone();
                    let item = item.clone();
                    menu = menu.child(
                        Self::menu_row(
                            "Re-request review",
                            ("rerequest", i),
                            Some(div().child(icon("refresh", MUTED))),
                        )
                        .on_click(cx.listener(move |b, _, _, cx| {
                            cx.stop_propagation();
                            b.edits.open = None;
                            b.request_reviewer(&item, &user, false, cx);
                        })),
                    );
                }
                if !problem.is_empty() {
                    menu = menu.child(
                        div()
                            .text_color(rgb(FG))
                            .child(problem)
                            .id("review-problem")
                            .max_h(px(220.))
                            .overflow_y_scroll(),
                    );
                }
                el.child(self.popover(menu, cx))
            }));
        }
        if !pr(item)
            || self.api.is_none()
            || matches!(text(item, "state"), "MERGED" | "CLOSED")
            || self.pending_pulls.hidden(text(item, "id"))
        {
            return badges;
        }
        let row_key = format!("{row_id}-add-reviewer-{}", text(item, "id"));
        let open = self.editing(&row_key, Kind::AddReviewer);
        let data = item.clone();
        let add = ghost()
            .size(px(22.))
            .px_0()
            .rounded_full()
            .id("add-reviewer")
            .when_some(hover_group, |el, group| {
                el.invisible().group_hover(group, |s| s.visible())
            })
            .child(icon("plus", if open { self.accent.light } else { MUTED }).size(px(14.)))
            .when(!open, |el| {
                el.side_tip(row_key.clone(), self, cx, || {
                    tooltip_label("Add reviewer", FG)
                })
            })
            .on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                b.open_editor(
                    Kind::AddReviewer,
                    row_key.clone(),
                    data.as_ref().clone(),
                    cx,
                );
            }));
        row().gap(px(4.)).flex_none().child(badges).child(
            div().relative().child(add).when(open, |el| {
                el.child(self.popover(self.reviewer_menu(item, cx), cx))
            }),
        )
    }

    pub(super) fn status_chip(&self, item: &Arc<V>, row_id: &str, cx: &mut Context<Self>) -> Div {
        let status = self.status_of(item);
        let named = status["name"].is_string();
        let editing = self.editing(row_id, Kind::Status);
        let focused =
            self.cursor.as_deref() == Some(row_id) || self.open_row.as_deref() == Some(row_id);
        let chip = if named {
            let color = status_color(text(status, "color"));
            row()
                .w_full()
                .h(px(20.))
                .px(px(3.))
                .gap(px(4.))
                .rounded(px(SMALL_RADIUS))
                .child(status_mark(text(status, "name"), color))
                .child(
                    label(text(status, "name").to_owned(), MUTED, BADGE)
                        .min_w_0()
                        .truncate(),
                )
        } else {
            row()
                .w_full()
                .justify_center()
                .rounded(px(SMALL_RADIUS))
                .h(px(20.))
                .child(label("Status", MUTED, BADGE))
                .when(!editing && !focused, |el| {
                    el.invisible()
                        .group_hover(format!("row-{row_id}"), |s| s.visible())
                })
        }
        .id(gpui::SharedString::from(format!("status-{row_id}")))
        .cursor_pointer()
        .when(editing, |el| el.bg(rgb(ACTIVE)))
        .hover(|s| s.bg(rgb(ACTIVE)))
        .when(self.api.is_some(), |el| {
            let row = row_id.to_owned();
            let data = item.clone();
            el.on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                b.open_editor(Kind::Status, row.clone(), data.as_ref().clone(), cx)
            }))
        });
        div().relative().w_full().child(chip).when(editing, |el| {
            el.child(self.popover(self.status_menu(cx), cx))
        })
    }

    /// Grey "blocked by" icon on open issues; amber with a count when blockers are open.
    pub(super) fn blocked_icon(&self, item: &Arc<V>, row_id: &str, cx: &mut Context<Self>) -> Div {
        let count = self.blockers_of(item).len();
        let editing = self.editing(row_id, Kind::Blocked);
        let group = gpui::SharedString::from(format!("blocked-{row_id}"));
        let hidden = count == 0 && !editing && self.cursor.as_deref() != Some(row_id);
        let button = row()
            .id(group.clone())
            .group(group.clone())
            // Nothing blocks it: the button only shows while the row is hovered.
            .when(hidden, |el| {
                el.invisible()
                    .group_hover(format!("row-{row_id}"), |s| s.visible())
            })
            .h(px(20.))
            .px(px(4.))
            .gap(px(3.))
            .rounded(px(SMALL_RADIUS))
            .cursor_pointer()
            .when(editing, |el| el.bg(rgb(LINE)))
            .hover(|s| s.bg(rgb(LINE)))
            .child(
                div()
                    .opacity(if count > 0 || editing { 1. } else { 0.3 })
                    .group_hover(group.clone(), |s| s.opacity(1.))
                    .child(icon("blocked", if count > 0 { GOLD } else { MUTED }).size(px(14.))),
            )
            .when(self.api.is_some(), |el| {
                let row = row_id.to_owned();
                let data = item.clone();
                el.on_click(cx.listener(move |b, _, _, cx| {
                    cx.stop_propagation();
                    b.open_editor(Kind::Blocked, row.clone(), data.as_ref().clone(), cx)
                }))
            });
        div().relative().child(button).when(editing, |el| {
            el.child(self.popover(self.blocked_menu(cx), cx))
        })
    }

    pub(super) fn popover(&self, content: Div, cx: &mut Context<Self>) -> impl IntoElement {
        div().absolute().top_full().right_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::TopRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(motion::dialog(
                        content
                            .occlude()
                            .mt(px(6.))
                            .w(px(300.))
                            .max_h(px(360.))
                            .p(px(4.))
                            .bg(rgb(SURFACE))
                            .border_1()
                            .border_color(rgb(CONTROL_LINE))
                            .rounded(px(DIALOG_RADIUS))
                            .shadow_md()
                            .text_size(px(13.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                                if let Some(e) = b.edits.open.as_ref()
                                    && !e.busy
                                {
                                    let key = format!("{}{}", e.row, e.kind as u8);
                                    b.edits.open = None;
                                    b.note_closed(key);
                                    cx.notify()
                                }
                            })),
                        true,
                    )),
            )
            .with_priority(1),
        )
    }

    fn menu_row(
        title: impl Into<gpui::SharedString>,
        id: (&'static str, usize),
        lead: Option<Div>,
    ) -> gpui::Stateful<Div> {
        select_option(id, false)
            .children(lead)
            .child(label(title, FG, 13.).truncate().flex_1().min_w_0())
    }

    fn status_menu(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col();
        let Some(e) = self.edits.open.as_ref() else {
            return list;
        };
        let current = text(self.status_of(&e.item), "name").to_owned();
        match &e.loaded {
            None => {
                list = list.child(loading_lines(3));
            }
            Some(Err(err)) => list = list.child(error_notice(*err)),
            Some(Ok(Loaded::Board(project, item))) => {
                list = list.child(label(project.title.clone(), DIM, 11.).px(px(8.)).py(px(5.)));
                if project.statuses.is_empty() {
                    list =
                        list.child(label("No status field in the project.", MUTED, 12.).p(px(8.)));
                }
                let shared = std::rc::Rc::new(project.clone());
                for (i, (_, name, color)) in project.statuses.iter().enumerate() {
                    let (p, it) = (shared.clone(), item.clone());
                    let act: Act = std::rc::Rc::new(move |b: &mut Board, cx| {
                        b.choose_status((*p).clone(), Some(it.clone()), Some(i), cx)
                    });
                    let lit = self.nav_pick(act.clone());
                    list = list.child(
                        Self::menu_row(
                            name.clone(),
                            ("status-option", i),
                            Some(status_mark(name, status_color(color))),
                        )
                        .when(lit, |el| el.bg(rgb(ACTIVE)))
                        .when(*name == current, |el| {
                            el.child(motion::tick(self.accent.light))
                        })
                        .when(!e.busy, |el| {
                            el.on_click(cx.listener(move |b, _, _, cx| act(b, cx)))
                        }),
                    )
                }
                if !current.is_empty() {
                    let (p, it) = (project.clone(), item.clone());
                    list = list.child(div().h(px(1.)).my(px(4.)).bg(rgb(LINE))).child(
                        Self::menu_row("Remove status", ("status-clear", 0), None).when(
                            !e.busy,
                            |el| {
                                el.on_click(cx.listener(move |b, _, _, cx| {
                                    b.choose_status(p.clone(), Some(it.clone()), None, cx)
                                }))
                            },
                        ),
                    )
                }
            }
            Some(Ok(Loaded::Projects(projects))) => {
                if projects.is_empty() {
                    list = list
                        .child(label("No open project for this repository.", MUTED, 12.).p(px(8.)));
                }
                let mut n = 0;
                for project in projects.iter().filter(|p| !p.statuses.is_empty()) {
                    list = list.child(
                        label(format!("Add to “{}”", project.title), DIM, 11.)
                            .px(px(8.))
                            .pt(px(if n == 0 { 5. } else { 9. }))
                            .pb(px(3.)),
                    );
                    let shared = std::rc::Rc::new(project.clone());
                    for (i, (_, name, color)) in project.statuses.iter().enumerate() {
                        n += 1;
                        let p = shared.clone();
                        let act: Act = std::rc::Rc::new(move |b: &mut Board, cx| {
                            b.choose_status((*p).clone(), None, Some(i), cx)
                        });
                        let lit = self.nav_pick(act.clone());
                        list = list.child(
                            Self::menu_row(
                                name.clone(),
                                ("project-option", n),
                                Some(status_mark(name, status_color(color))),
                            )
                            .when(lit, |el| el.bg(rgb(ACTIVE)))
                            .when(!e.busy, |el| {
                                el.on_click(cx.listener(move |b, _, _, cx| act(b, cx)))
                            }),
                        )
                    }
                }
            }
            Some(Ok(Loaded::Issues(_) | Loaded::People(_) | Loaded::Labels(_))) => {}
        }
        if e.busy {
            list = list.child(label("Saving …", MUTED, 12.).p(px(8.)))
        }
        if let Some(err) = e.error {
            list = list.child(error_notice(err))
        }
        col().child(
            div()
                .id("status-scroll")
                .max_h(px(340.))
                .overflow_y_scroll()
                .child(list),
        )
    }

    fn blocked_menu(&self, cx: &mut Context<Self>) -> Div {
        let mut menu = col().gap(px(2.));
        let Some(e) = self.edits.open.as_ref() else {
            return menu;
        };
        let repo = repo(&e.item).to_owned();
        let current = self.blockers_of(&e.item);
        menu = menu.child(label("Blocked by", DIM, 11.).px(px(8.)).py(px(5.)));
        for (i, b) in current.iter().enumerate() {
            let blocker = b.clone();
            menu = menu.child(
                row()
                    .id(("blocker", i))
                    .flex_none()
                    .gap(px(CONTROL_GAP))
                    .px(px(8.))
                    .h(px(28.))
                    .rounded(px(SMALL_RADIUS))
                    .child(icon("blocked", GOLD).size(px(13.)))
                    .child(
                        label(issue_label(b, &repo), FG, 13.)
                            .truncate()
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        row()
                            .id(("unblock", i))
                            .size(px(20.))
                            .justify_center()
                            .rounded(px(SMALL_RADIUS))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(LINE)))
                            .child(icon("close", MUTED).size(px(12.)))
                            .when(!e.busy, |el| {
                                el.on_click(cx.listener(move |b, _, _, cx| {
                                    b.toggle_blocker(blocker.clone(), false, cx)
                                }))
                            }),
                    ),
            )
        }
        if current.is_empty() {
            menu = menu.child(label("Nothing yet.", MUTED, 12.).px(px(8.)).pb(px(4.)));
        }
        menu = menu.child(
            div()
                .mx(px(4.))
                .my(px(4.))
                .text_size(px(13.))
                .child(self.input(Field::Blocker)),
        );
        let mut results = col();
        match &e.loaded {
            None => results = results.child(loading_lines(3)),
            Some(Err(err)) => results = results.child(error_notice(*err)),
            Some(Ok(Loaded::Issues(list))) => {
                let choices: Vec<_> = list
                    .iter()
                    .filter(|issue| {
                        issue["id"] != e.item["id"]
                            && !current.iter().any(|c| c["id"] == issue["id"])
                    })
                    .cloned()
                    .collect();
                if choices.is_empty() {
                    results = results.child(label("No open issues found.", MUTED, 12.).p(px(8.)));
                } else {
                    let choices = std::rc::Rc::new(choices);
                    let rows = choices.clone();
                    let generation = e.generation;
                    results = results.child(self.virtual_options(
                        "blocker-options",
                        rows.len(),
                        move |i, _| (issue_label(&rows[i], &repo), false, None, None),
                        std::rc::Rc::new(move |i, b, cx| {
                            if b.edits
                                .open
                                .as_ref()
                                .is_some_and(|e| !e.busy && e.generation == generation)
                            {
                                b.toggle_blocker(choices[i].clone(), true, cx);
                            }
                        }),
                        cx,
                    ));
                }
            }
            Some(Ok(_)) => {}
        }
        if e.busy {
            results = results.child(label("Saving …", MUTED, 12.).p(px(8.)))
        }
        if let Some(err) = e.error {
            results = results.child(error_notice(err))
        }
        menu.child(results)
    }
}

#[test]
fn pending_status_survives_refresh_and_rolls_back() {
    let mut b = Board::default();
    let item = json!({"id":"issue","projectItems":{"nodes":[{"status":{"name":"Todo"}}]}});
    b.edits
        .pending_status
        .insert("issue".into(), json!({"name":"Done"}));
    b.edits.settle(0);
    assert_eq!(b.status_of(&item)["name"], "Done");
    b.edits.pending_status.remove("issue");
    assert_eq!(b.status_of(&item)["name"], "Todo");
}
