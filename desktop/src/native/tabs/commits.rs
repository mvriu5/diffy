use super::*;

const QUERY: &str = r#"query($id:ID!, $after:String){
  node(id:$id){... on Commit{
    history(first:25,after:$after){
      nodes{oid messageHeadline committedDate author{name user{login}}}
      pageInfo{hasNextPage endCursor}
    }
  }}
}"#;

pub(super) fn head(repo: &V) -> &str {
    text(&repo["defaultBranchRef"]["target"], "id")
}

fn local_date(raw: &str) -> String {
    raw.parse::<jiff::Timestamp>()
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%d %b %Y, %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| "Date unavailable".into())
}

#[derive(Default)]
pub(super) struct History {
    pub(super) collapsed: bool,
    rows: Vec<V>,
    cursor: Option<String>,
    pending: Option<Arc<()>>,
    failed: bool,
}

impl History {
    fn append(&mut self, mut result: V) -> Result<()> {
        let history = &mut result["data"]["node"]["history"];
        let info = &history["pageInfo"];
        let error = "Could not load commits.";
        let next = if info["hasNextPage"].as_bool().ok_or(error)? {
            Some(info["endCursor"].as_str().ok_or(error)?.to_owned())
        } else {
            None
        };
        let rows = history["nodes"].as_array_mut().ok_or(error)?;
        if rows.is_empty() || rows.iter().any(|r| text(r, "oid").is_empty()) {
            return Err(error);
        }
        self.rows.append(rows);
        self.cursor = next;
        Ok(())
    }
}

impl Board {
    fn load_commits(&mut self, id: usize, cx: &mut Context<Self>) {
        let (Some(api), Some(page)) = (self.api.clone(), self.tabs.by_id(id)) else {
            return;
        };
        let Some(repo) = page.value.as_ref() else {
            return;
        };
        let history = page.commits.get_or_insert_with(Default::default);
        if history.pending.is_some() {
            return;
        }
        let request = Arc::new(());
        history.pending = Some(request.clone());
        let body = json!({"query":QUERY,"variables":{"id":head(repo),"after":history.cursor}});
        cx.notify();
        let client = api.clone();
        let task = cx.background_spawn(async move { client.json("/graphql", Some(body)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api))
                    && let Some(history) = b.tabs.by_id(id).and_then(|p| p.commits.as_mut())
                    && history
                        .pending
                        .as_ref()
                        .is_some_and(|r| Arc::ptr_eq(r, &request))
                {
                    history.pending = None;
                    history.failed = result.and_then(|v| history.append(v)).is_err();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn repository_commits(&self, page: &Page, repo: &V, cx: &mut Context<Self>) -> Div {
        if head(repo).is_empty() {
            return div().when(!page.loading, |el| {
                el.child(label(
                    if repo["defaultBranchRef"].is_null() {
                        "No commits yet"
                    } else {
                        "Commit history unavailable"
                    },
                    MUTED,
                    13.,
                ))
            });
        }
        let raw = text(&repo["defaultBranchRef"]["target"], "committedDate");
        let date = local_date(raw);
        let last = match notifications::ago(raw) {
            age if !age.is_empty() && !self.compact => format!("Last commit {age} · {date}"),
            _ => format!("Last commit {date}"),
        };
        let id = page.id;
        let mut list = card().child(
            row()
                .id("commit-history")
                .bg(rgb(SURFACE))
                .px(px(14.))
                .py(px(10.))
                .gap(px(8.))
                .flex_wrap()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(HOVER)))
                .child(label("Commit history", FG, 13.).font_weight(FontWeight::SEMIBOLD))
                .child(div().flex_1())
                .child(label(last, MUTED, 12.))
                .child(motion::chevron(
                    page.commits.as_ref().is_some_and(|h| !h.collapsed),
                    MUTED,
                ))
                .on_click(cx.listener(move |b, _, _, cx| {
                    if let Some(page) = b.tabs.by_id(id) {
                        if let Some(history) = &mut page.commits {
                            history.collapsed = !history.collapsed;
                            cx.notify();
                        } else {
                            b.load_commits(id, cx);
                        }
                    }
                })),
        );
        let Some(history) = page.commits.as_ref().filter(|h| !h.collapsed) else {
            return list;
        };
        for commit in &history.rows {
            let oid = text(commit, "oid");
            let url = format!("{}/commit/{oid}", page.target.url());
            let author = &commit["author"];
            let name = author["user"]["login"]
                .as_str()
                .unwrap_or_else(|| text(author, "name"));
            let subtitle = format!("{} · {}", name, local_date(text(commit, "committedDate")));
            list = list.child(
                row()
                    .id(gpui::SharedString::from(oid.to_owned()))
                    .on_drag(chat::flow::Source::Link(url.clone()), chat::flow::drag)
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(10.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                label(text(commit, "messageHeadline").to_owned(), FG, 13.)
                                    .truncate(),
                            )
                            .child(label(subtitle, MUTED, 12.).truncate()),
                    )
                    .child(label(oid.chars().take(7).collect::<String>(), MUTED, 12.))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        if history.pending.is_some() {
            list = list.child(label("Loading commits…", MUTED, 13.).p(px(14.)));
        } else if history.failed || history.cursor.is_some() {
            list = list.child(
                row()
                    .p(px(12.))
                    .gap(px(8.))
                    .when(history.failed, |el| {
                        el.child(label("Could not load commits.", MUTED, 13.))
                    })
                    .child(
                        button(if history.failed {
                            "Retry"
                        } else {
                            "Load older commits"
                        })
                        .id("older-commits")
                        .on_click(cx.listener(move |b, _, _, cx| b.load_commits(id, cx))),
                    ),
            );
        }
        list
    }
}

#[test]
fn returning_to_repository_keeps_loaded_commit_pages_collapsed() {
    let mut tabs = Tabs::default();
    let id = tabs
        .push(
            Target::parse("https://github.com/o/r").unwrap(),
            None,
            false,
        )
        .unwrap();
    let history = tabs
        .current_mut()
        .unwrap()
        .commits
        .get_or_insert_with(Default::default);
    history.rows.push(json!({"oid":"a"}));
    history.cursor = Some("next".into());
    tabs.visit(None);
    tabs.visit(Some(id));
    let history = tabs.current().unwrap().commits.as_ref().unwrap();
    assert!(history.collapsed);
    assert_eq!(history.rows.len(), 1);
    assert_eq!(history.cursor.as_deref(), Some("next"));
}

#[test]
fn history_keeps_previous_page_on_failure_and_stops_at_end() {
    let mut history = History::default();
    let page = |oid: &str, more: bool| {
        json!({"data":{"node":{"history":{
            "nodes":[{"oid":oid}], "pageInfo":{"hasNextPage":more,"endCursor":oid}
        }}}})
    };
    history.append(page("new", true)).unwrap();
    assert!(history.append(json!({"data":{"node":null}})).is_err());
    assert_eq!(history.cursor.as_deref(), Some("new"));
    history.append(page("old", false)).unwrap();
    assert_eq!(
        history.rows,
        vec![json!({"oid":"new"}), json!({"oid":"old"})]
    );
    assert!(history.cursor.is_none());
}
