use super::*;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Catalog {
    pub items: Vec<Arc<V>>,
    pub loading: bool,
    pub failed: bool,
    updated: Option<Instant>,
}
impl Thread {
    pub(super) fn scope(&self) -> &str {
        self.tree
            .as_ref()
            .map(|t| &t.project)
            .or(self.project.as_ref())
            .map_or("", |p| p.name.as_str())
    }
}
pub(super) fn group(url: &str) -> &'static str {
    if url.starts_with("file:") {
        return "file";
    }
    if let Some((_, tail)) = context::parse(url) {
        if tail.starts_with("pull/") {
            return "chat-pr";
        }
        if tail.starts_with("issues/") {
            return "chat-issue";
        }
    }
    "attached"
}
fn query(scope: &str) -> V {
    let fields = "pullRequests(first:COUNT, states:[OPEN], orderBy:{field:UPDATED_AT,direction:DESC}){nodes{__typename title url}} issues(first:COUNT, states:[OPEN], orderBy:{field:UPDATED_AT,direction:DESC}){nodes{__typename title url}}";
    if let Some((owner, name)) = scope.split_once('/') {
        json!({"query":"query($owner:String!,$name:String!){repository(owner:$owner,name:$name){FIELDS}}".replace("FIELDS",&fields.replace("COUNT","100")),"variables":{"owner":owner,"name":name}})
    } else {
        json!({"query":"query{viewer{repositories(first:30,ownerAffiliations:[OWNER,COLLABORATOR,ORGANIZATION_MEMBER],orderBy:{field:PUSHED_AT,direction:DESC}){nodes{FIELDS}}}}".replace("FIELDS",&fields.replace("COUNT","10"))})
    }
}
fn parse(reply: &V) -> Result<Vec<Arc<V>>> {
    let data = &reply["data"];
    let repos = if data["repository"].is_object() {
        std::slice::from_ref(&data["repository"])
    } else {
        data["viewer"]["repositories"]["nodes"]
            .as_array()
            .ok_or("Could not load repositories.")?
            .as_slice()
    };
    Ok(repos
        .iter()
        .flat_map(|repo| {
            ["pullRequests", "issues"]
                .into_iter()
                .flat_map(move |key| nodes(&repo[key]["nodes"]))
        })
        .filter(|v| v["url"].is_string())
        .cloned()
        .map(Arc::new)
        .collect())
}
impl Board {
    pub(super) fn load_picker(&mut self, cx: &mut Context<Self>) {
        self.load_catalog(self.conversation().scope().to_owned(), cx);
    }

    pub(crate) fn note_candidates(&self) -> impl Iterator<Item = &Arc<V>> {
        self.data
            .assigned
            .iter()
            .chain(&self.data.reviews)
            .chain(self.tabs.items())
            .chain(
                self.chat
                    .catalogs
                    .get("")
                    .into_iter()
                    .flat_map(|c| &c.items),
            )
    }

    pub(crate) fn load_catalog(&mut self, scope: String, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let cache = self.chat.catalogs.entry(scope.clone()).or_default();
        if cache.loading
            || cache
                .updated
                .is_some_and(|at| at.elapsed() < Duration::from_secs(120))
        {
            return;
        }
        cache.loading = true;
        cache.failed = false;
        let client = api.clone();
        let body = query(&scope);
        let work = cx.background_spawn(async move {
            client.json("/graphql", Some(body)).and_then(|v| parse(&v))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                let Some(cache) = b.chat.catalogs.get_mut(&scope) else {
                    return;
                };
                cache.loading = false;
                match result {
                    Ok(items) => {
                        cache.items = items;
                        cache.updated = Some(Instant::now());
                    }
                    Err(_) => cache.failed = true,
                }
                cx.notify()
            });
        })
        .detach();
    }
}
#[test]
fn includes_unassigned_items_and_separates_sources() {
    let repo = json!({"issues":{"nodes":[{"url":"https://github.com/a/b/issues/1"}]},"pullRequests":{"nodes":[{"url":"https://github.com/a/b/pull/2"}]}});
    for reply in [
        json!({"data":{"repository":repo}}),
        json!({"data":{"viewer":{"repositories":{"nodes":[repo]}}}}),
    ] {
        let rows = parse(&reply).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(group(text(&rows[0], "url")), "chat-pr");
        assert_eq!(group(text(&rows[1], "url")), "chat-issue");
    }
    assert_eq!(group("https://github.com/a/b/actions/runs/4"), "attached");
    assert_eq!(group("file:C:/notes.txt"), "file");
    assert!(!query("")["query"].as_str().unwrap().contains("assignee"));
}
