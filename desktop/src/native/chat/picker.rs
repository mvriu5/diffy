use super::*;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Navigation {
    owner: u64,
    menu: &'static str,
    query: String,
    index: Option<usize>,
    actions: Vec<(Option<usize>, Act)>,
    pub(super) scroll: gpui::ScrollHandle,
}

impl Navigation {
    fn matches(&self, t: &Thread) -> bool {
        self.owner == t.id && self.menu == t.menu && self.query == t.search
    }

    fn advance(&mut self, back: bool) {
        let len = self.actions.len();
        if len == 0 {
            return;
        }
        let next = match (self.index.filter(|i| *i < len), back) {
            (Some(i), true) => (i + len - 1) % len,
            (Some(i), false) => (i + 1) % len,
            (None, true) => len - 1,
            (None, false) => 0,
        };
        self.index = Some(next);
        if let Some(row) = self.actions[next].0 {
            self.scroll.scroll_to_item(row);
        }
    }
}

impl Board {
    pub(super) fn begin_chat_picker(&self) {
        let t = self.conversation();
        let mut nav = self.chat.picker.borrow_mut();
        if !nav.matches(t) {
            *nav = Navigation {
                owner: t.id,
                menu: t.menu,
                query: t.search.clone(),
                ..Default::default()
            };
        }
        nav.actions.clear();
    }

    // Register the exact filtered rows in display order. Mouse and keyboard
    // activation share one callback, even when the catalog changes asynchronously.
    pub(super) fn picker_choice(
        &self,
        el: gpui::Stateful<Div>,
        row: Option<usize>,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<Div> {
        let mut nav = self.chat.picker.borrow_mut();
        let highlighted = nav.index == Some(nav.actions.len());
        let action: Act = std::rc::Rc::new(action);
        nav.actions.push((row, action.clone()));
        el.when(highlighted, |el| {
            el.bg(rgb(ACTIVE))
                .border_1()
                .border_color(rgb(self.accent.light))
        })
        .on_click(cx.listener(move |b, _, _, cx| action(b, cx)))
    }

    pub(crate) fn chat_picker_key(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        if !self.panel.is_empty()
            || !self.showing_chat()
            || self.media.viewer.is_some()
            || k.modifiers.control
            || k.modifiers.platform
            || k.modifiers.alt
        {
            return false;
        }
        let t = self.conversation();
        if !matches!(
            t.menu,
            "project"
                | "chat-pr"
                | "chat-issue"
                | "context"
                | "model"
                | "effort"
                | "chat-access"
                | "attached"
        ) {
            return false;
        }
        if k.key == "escape" {
            return self.dismiss_chat_popup(cx);
        }
        let mut nav = self.chat.picker.borrow_mut();
        if !nav.matches(t) {
            return false;
        }
        match k.key.as_str() {
            "tab" | "down" | "up" => {
                nav.advance(k.key == "up" || (k.key == "tab" && k.modifiers.shift));
            }
            "enter" => {
                let choice = nav
                    .index
                    .and_then(|i| nav.actions.get(i))
                    .map(|(_, action)| action.clone());
                drop(nav);
                if let Some(action) = choice {
                    action(self, cx);
                    self.chat.picker.borrow_mut().index = None;
                    if self.conversation().menu.is_empty() && self.panel.is_empty() {
                        self.autofocus = Some(Field::Prompt);
                    }
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    pub items: Vec<Arc<V>>,
    pub repositories: Vec<String>,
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
    let fields = "nameWithOwner pullRequests(first:COUNT, states:[OPEN], orderBy:{field:UPDATED_AT,direction:DESC}){nodes{__typename title url}} issues(first:COUNT, states:[OPEN], orderBy:{field:UPDATED_AT,direction:DESC}){nodes{__typename title url}}";
    if let Some((owner, name)) = scope.split_once('/') {
        json!({"query":"query($owner:String!,$name:String!){repository(owner:$owner,name:$name){FIELDS}}".replace("FIELDS",&fields.replace("COUNT","100")),"variables":{"owner":owner,"name":name}})
    } else {
        json!({"query":"query{viewer{repositories(first:30,ownerAffiliations:[OWNER,COLLABORATOR,ORGANIZATION_MEMBER],orderBy:{field:PUSHED_AT,direction:DESC}){nodes{FIELDS}}}}".replace("FIELDS",&fields.replace("COUNT","10"))})
    }
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    name_with_owner: String,
    issues: Connection,
    pull_requests: Connection,
}
#[derive(serde::Deserialize)]
struct Connection {
    nodes: Vec<Option<CatalogItem>>,
}
#[derive(serde::Deserialize, serde::Serialize)]
struct CatalogItem {
    #[serde(rename = "__typename")]
    kind: String,
    title: String,
    url: String,
}
struct SearchResults {
    items: Vec<Arc<V>>,
    repositories: Vec<String>,
}
fn parse(reply: &V) -> Result<SearchResults> {
    use serde::Deserialize;
    let data = &reply["data"];
    let error = "Could not load repositories.";
    let repos = if data["repository"].is_object() {
        std::slice::from_ref(&data["repository"])
    } else {
        data["viewer"]["repositories"]["nodes"]
            .as_array()
            .ok_or(error)?
            .as_slice()
    };
    let mut results = SearchResults {
        items: Vec::new(),
        repositories: Vec::new(),
    };
    for node in repos.iter().filter(|n| !n.is_null()) {
        let repo = Repository::deserialize(node).map_err(|_| error)?;
        results.repositories.push(repo.name_with_owner);
        results.items.extend(
            repo.pull_requests
                .nodes
                .into_iter()
                .chain(repo.issues.nodes)
                .flatten()
                .map(|item| Arc::new(json!(item))),
        );
    }
    Ok(results)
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
        if api.is_local() {
            return;
        }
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
                    Ok(results) => {
                        cache.items = results.items;
                        cache.repositories = results.repositories;
                        cache.updated = Some(Instant::now());
                    }
                    Err(_) => cache.failed = true,
                }
                if scope.is_empty() && b.panel == "palette" {
                    b.index_palette();
                }
                cx.notify()
            });
        })
        .detach();
    }
}
#[test]
fn catalog_keeps_empty_repos_and_rejects_malformed_data() {
    let reply = json!({"data":{"repository":{"nameWithOwner":"team/empty","issues":{"nodes":[]},"pullRequests":{"nodes":[]}}}});
    let parsed = parse(&reply).unwrap();
    assert_eq!(parsed.repositories, ["team/empty"]);
    assert!(parsed.items.is_empty());
    assert!(parse(&json!({"data":{"repository":{}}})).is_err());
}
#[test]
fn includes_unassigned_items_and_separates_sources() {
    let repo = json!({"nameWithOwner":"a/b","issues":{"nodes":[{"__typename":"Issue","title":"One","url":"https://github.com/a/b/issues/1"}]},"pullRequests":{"nodes":[{"__typename":"PullRequest","title":"Two","url":"https://github.com/a/b/pull/2"}]}});
    for reply in [
        json!({"data":{"repository":repo}}),
        json!({"data":{"viewer":{"repositories":{"nodes":[repo]}}}}),
    ] {
        let results = parse(&reply).unwrap();
        assert_eq!(results.repositories, ["a/b"]);
        let rows = results.items;
        assert_eq!(rows.len(), 2);
        assert_eq!(group(text(&rows[0], "url")), "chat-pr");
        assert_eq!(group(text(&rows[1], "url")), "chat-issue");
    }
    assert_eq!(group("https://github.com/a/b/actions/runs/4"), "attached");
    assert_eq!(group("file:C:/notes.txt"), "file");
    assert!(!query("")["query"].as_str().unwrap().contains("assignee"));
}
