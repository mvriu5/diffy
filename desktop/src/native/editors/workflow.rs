use super::*;

const ISSUE: &str = r#"query($owner:String!,$repo:String!,$number:Int!){
    repository(owner:$owner,name:$repo){
        issue(number:$number){state projectItems(first:1,includeArchived:false){nodes{
            id project{id} status:fieldValueByName(name:"Status"){... on ProjectV2ItemFieldSingleSelectValue{name}}
        }}}
    }
}"#;

const PULLS: &str = r#"query($owner:String!,$repo:String!,$branch:String!){
    repository(owner:$owner,name:$repo){
        pullRequests(first:20,states:[OPEN],headRefName:$branch){nodes{
            id headRepository{nameWithOwner}
        }}
    }
}"#;

fn key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn option(project: &Project, name: &str) -> Option<usize> {
    project
        .statuses
        .iter()
        .position(|(_, title, _)| key(title) == name)
}

pub(crate) fn review_index(project: &Project) -> Option<usize> {
    option(project, "inreview")
}

fn change_issue(
    api: &api::Backend,
    repository: &str,
    n: u64,
    desired: &str,
) -> Result<(Project, String)> {
    let (owner, repo) = repository.split_once('/').ok_or("Invalid repository.")?;
    let result = gql(api, ISSUE, json!({"owner":owner,"repo":repo,"number":n}))?;
    let issue = &result["repository"]["issue"];
    let item = &issue["projectItems"]["nodes"][0];
    let id = text(item, "id");
    if issue["state"] != "OPEN" || id.is_empty() {
        return Err("No active project for this open issue.");
    }
    let project = project_fields(api, text(&item["project"], "id"))?;
    let index = option(&project, desired).ok_or("Missing project status option.")?;
    let option = project.statuses[index].0.clone();
    if key(text(&item["status"], "name")) != desired {
        let field = project.status_field.as_deref().ok_or("No Status field.")?;
        set_field(
            api,
            &project.id,
            id,
            field,
            Some(json!({"singleSelectOptionId": option})),
        )?;
    }
    Ok((project, option))
}

pub(crate) fn started(api: &api::Backend, repository: &str, n: u64) -> Result<()> {
    change_issue(api, repository, n, "inprogress").map(|_| ())
}

pub(crate) fn created(
    api: &api::Backend,
    repository: &str,
    n: u64,
    pull_id: &str,
    placed_in: Option<&str>,
) -> Result<()> {
    let (project, status) = change_issue(api, repository, n, "inreview")?;
    // The full dialog may already have applied this project's status and sprint.
    if placed_in == Some(project.id.as_str()) {
        return Ok(());
    }
    place(api, &project, pull_id, Some(&status), None)
}

fn matching_pull<'a>(rows: &'a V, repository: &str) -> Option<&'a str> {
    let mut ids = nodes(rows)
        .iter()
        .filter(|pr| text(&pr["headRepository"], "nameWithOwner").eq_ignore_ascii_case(repository))
        .map(|pr| text(pr, "id"))
        .filter(|id| !id.is_empty());
    let first = ids.next()?;
    ids.next().is_none().then_some(first)
}

pub(crate) fn pushed(api: &api::Backend, repository: &str, n: u64, branch: &str) -> Result<()> {
    let (project, status) = change_issue(api, repository, n, "inreview")?;
    let (owner, repo) = repository.split_once('/').ok_or("Invalid repository.")?;
    let result = gql(
        api,
        PULLS,
        json!({"owner":owner,"repo":repo,"branch":branch}),
    )?;
    if let Some(id) = matching_pull(&result["repository"]["pullRequests"]["nodes"], repository) {
        place(api, &project, id, Some(&status), None)?;
    }
    Ok(())
}

#[test]
fn status_options_use_names_not_positions() {
    let p = Project {
        statuses: ["Done", "In review", "In-Progress"]
            .map(|s| (s.into(), s.into(), String::new()))
            .to_vec(),
        ..Default::default()
    };
    assert_eq!(review_index(&p), Some(1));
    assert_eq!(option(&p, "inprogress"), Some(2));
    assert_eq!(review_index(&Project::default()), None);
}

#[test]
fn same_named_fork_or_ambiguous_pulls_are_not_updated() {
    let own = json!({"id":"P","headRepository":{"nameWithOwner":"org/repo"}});
    let fork = json!({"id":"F","headRepository":{"nameWithOwner":"fork/repo"}});
    assert_eq!(matching_pull(&json!([fork, own]), "Org/Repo"), Some("P"));
    assert_eq!(matching_pull(&json!([fork]), "org/repo"), None);
    assert_eq!(matching_pull(&json!([own, own]), "org/repo"), None);
}
