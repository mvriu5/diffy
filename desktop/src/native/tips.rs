use super::*;

// Only start work once GPUI opens the tooltip. Reopens share the same in-flight query.
fn load_tip(
    board: &gpui::WeakEntity<Board>,
    key: &str,
    title: String,
    initial: String,
    color: u32,
    fetch: impl FnOnce(&api::Backend) -> Result<String> + Send + 'static,
    cx: &mut App,
) -> gpui::AnyView {
    let load = board.upgrade().and_then(|b| {
        b.update(cx, |b, _| {
            let api = b.api.clone()?;
            Some(b.lookups.tips.loader(key, move || fetch(&api)))
        })
    });
    cx.new(|cx: &mut Context<ReviewTip>| {
        if let Some(load) = load {
            let task = cx.background_spawn(async move { load() });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |tip, cx| {
                    tip.1 = match result {
                        Ok(text) => text,
                        Err(e) => format!("{}\n\n{e}", tip.1.trim_end_matches("Loading …").trim())
                            .trim()
                            .to_owned(),
                    };
                    cx.notify()
                });
            })
            .detach();
        }
        ReviewTip(title, initial, color)
    })
    .into()
}
impl Board {
    pub(super) fn conflict_badge(
        &self,
        item: &V,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let board = cx.weak_entity();
        let source = repo(item).to_owned();
        let base = text(item, "baseRefOid").to_owned();
        let head = text(item, "headRefOid").to_owned();
        let branch = text(item, "baseRefName");
        let title = if branch.is_empty() {
            "Merge conflicts".to_owned()
        } else {
            format!("Merge conflicts with {branch}")
        };
        let key = format!("conflict:{source}:{base}:{head}");
        row()
            .size(px(18.))
            .mx(px(-3.))
            .justify_center()
            .id("merge-conflict")
            .child(label("⚠", GOLD, 12.))
            .hoverable_tooltip(move |_, cx| {
                let (repo, base, head) = (source.clone(), base.clone(), head.clone());
                load_tip(
                    &board,
                    &key,
                    title.clone(),
                    "Loading …".into(),
                    GOLD,
                    move |api| api.conflict_paths(&repo, &base, &head),
                    cx,
                )
            })
    }
}
pub(super) fn reviewer_tooltip(
    board: &gpui::WeakEntity<Board>,
    title: String,
    color: u32,
    problem: String,
    review: Option<&V>,
    cx: &mut App,
) -> gpui::AnyView {
    let Some(review) =
        review.filter(|r| color == RED && r["comments"]["pageInfo"]["hasNextPage"] == true)
    else {
        return cx.new(|_| ReviewTip(title, problem, color)).into();
    };
    let mut review = review.clone();
    let key = format!(
        "review:{}:{}",
        review["id"], review["comments"]["totalCount"]
    );
    load_tip(
        board,
        &key,
        title,
        format!("{problem}\n\nLoading …"),
        color,
        move |api| {
            let mut cursor = review["comments"]["pageInfo"]["endCursor"].clone();
            while cursor.is_string() {
                let res=api.json("/graphql",Some(json!({"query":"query($id:ID!,$cursor:String!){node(id:$id){... on PullRequestReview{comments(first:100,after:$cursor){nodes{path body} pageInfo{hasNextPage endCursor}}}}}","variables":{"id":review["id"],"cursor":cursor}})))?;
                let comments = &res["data"]["node"]["comments"];
                let more = comments["nodes"]
                    .as_array()
                    .ok_or("More comments unavailable.")?;
                review["comments"]["nodes"]
                    .as_array_mut()
                    .ok_or("More comments unavailable.")?
                    .extend(more.iter().cloned());
                if comments["pageInfo"]["hasNextPage"] != true {
                    break;
                }
                let next = &comments["pageInfo"]["endCursor"];
                if next == &cursor {
                    return Err("More comments unavailable.");
                }
                cursor = next.clone();
            }
            Ok(review_problem(&review))
        },
        cx,
    )
}
