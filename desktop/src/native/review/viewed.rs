//! GitHub's own "viewed" marks. A file that changes afterwards becomes unviewed there.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mark {
    Seen,
    Unseen,
    /// Viewed once, but changed since.
    Changed,
}
#[derive(Default)]
pub(crate) struct Viewed {
    known: HashMap<String, Mark>,
    /// What the user asked for while a request is running.
    wanted: HashMap<String, bool>,
    /// Saved while the list was loading, which may not include them yet.
    fresh: HashSet<String>,
}
impl Viewed {
    pub fn get(&self, path: &str) -> Option<Mark> {
        match self.wanted.get(path) {
            Some(true) => Some(Mark::Seen),
            Some(false) => Some(Mark::Unseen),
            None => self.known.get(path).copied(),
        }
    }
    /// Returns whether a request has to start. A running one picks up the newest choice.
    fn want(&mut self, path: &str, seen: bool) -> bool {
        self.wanted.insert(path.into(), seen).is_none()
    }
    /// Returns the choice to send next if it changed while the request was running.
    fn finish(&mut self, path: &str, sent: bool, done: bool) -> Option<bool> {
        let wanted = self.wanted.remove(path)?;
        if !done {
            return None;
        }
        let mark = if sent { Mark::Seen } else { Mark::Unseen };
        self.known.insert(path.into(), mark);
        self.fresh.insert(path.into());
        (wanted != sent).then(|| {
            self.wanted.insert(path.into(), wanted);
            wanted
        })
    }
    fn merge(&mut self, marks: Vec<(String, Mark)>) {
        let fresh = &self.fresh;
        self.known.retain(|path, _| fresh.contains(path));
        for (path, mark) in marks {
            self.known.entry(path).or_insert(mark);
        }
    }
    fn progress(&self, files: &[V]) -> Option<(usize, usize)> {
        let marks = files.iter().map(|f| self.get(text(f, "filename")));
        (!self.known.is_empty()).then(|| {
            (
                marks.filter(|m| *m == Some(Mark::Seen)).count(),
                files.len(),
            )
        })
    }
}

fn load(api: &api::Backend, id: &V) -> Result<Vec<(String, Mark)>> {
    const ERROR: &str = "Viewed files could not be loaded.";
    let query = "query($id:ID!,$cursor:String){node(id:$id){...on PullRequest{files(first:100,after:$cursor){nodes{path viewerViewedState} pageInfo{hasNextPage endCursor}}}}}";
    let mut all = vec![];
    let mut cursor = V::Null;
    for _ in 0..30 {
        let result = api.json(
            "/graphql",
            Some(json!({"query":query,"variables":{"id":id,"cursor":cursor}})),
        )?;
        let files = &result["data"]["node"]["files"];
        all.extend(files["nodes"].as_array().ok_or(ERROR)?.iter().map(|f| {
            let mark = match text(f, "viewerViewedState") {
                "VIEWED" => Mark::Seen,
                "DISMISSED" => Mark::Changed,
                _ => Mark::Unseen,
            };
            (text(f, "path").to_owned(), mark)
        }));
        let page = &files["pageInfo"];
        if page["hasNextPage"] != true || page["endCursor"] == cursor {
            break;
        }
        cursor = page["endCursor"].clone();
    }
    Ok(all)
}

fn send(api: &api::Backend, id: &V, path: &str, seen: bool) -> Result<()> {
    let name = if seen {
        "markFileAsViewed"
    } else {
        "unmarkFileAsViewed"
    };
    let query = format!(
        "mutation($id:ID!,$path:String!){{{name}(input:{{pullRequestId:$id,path:$path}}){{clientMutationId}}}}"
    );
    let result = api.json(
        "/graphql",
        Some(json!({"query":query,"variables":{"id":id,"path":path}})),
    )?;
    if result["errors"].is_null() && result["data"][name].is_object() {
        Ok(())
    } else {
        Err("GitHub did not save the viewed mark.")
    }
}

impl ReviewState {
    fn next_unviewed(&self) -> Option<usize> {
        let count = self.files.len();
        (1..count)
            .map(|n| (self.file + n) % count)
            .find(|i| self.viewed.get(text(&self.files[*i], "filename")) != Some(Mark::Seen))
    }
}

impl Board {
    pub(crate) fn load_viewed(
        &mut self,
        page: usize,
        item: &V,
        api: &Arc<api::Backend>,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.tabs.review_by_id(page) else {
            return;
        };
        state.viewed.fresh.clear();
        let id = item["id"].clone();
        let (client, owner) = (api.clone(), api.clone());
        let task = cx.background_spawn(async move { load(&client, &id) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                let Some(state) = b.tabs.review_by_id(page) else {
                    return;
                };
                match result {
                    Ok(marks) => state.viewed.merge(marks),
                    Err(e) => state.warning = state.warning.or(Some(e)),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn mark_viewed(
        &mut self,
        path: &str,
        seen: bool,
        advance: bool,
        cx: &mut Context<Self>,
    ) {
        let (Some(page), Some(item)) = (
            self.tabs.current().map(|p| p.id),
            self.tabs.review_item().map(|item| item["id"].clone()),
        ) else {
            return;
        };
        let state = self.tabs.review_mut();
        if state.viewed.get(path).is_none() {
            return;
        }
        let start = state.viewed.want(path, seen);
        if seen
            && advance
            && let Some(next) = state.next_unviewed()
        {
            state.change_file(next);
        }
        if start {
            self.send_viewed(page, item, path.to_owned(), seen, cx);
        }
        cx.notify();
    }

    fn send_viewed(
        &mut self,
        page: usize,
        item: V,
        path: String,
        seen: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        let owner = api.clone();
        let (id, name) = (item.clone(), path.clone());
        let task = cx.background_spawn(async move { send(&api, &id, &name, seen) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return;
                }
                let Some(state) = b.tabs.review_by_id(page) else {
                    return;
                };
                let next = state.viewed.finish(&path, seen, result.is_ok());
                if let Err(e) = result {
                    state.warning = Some(e);
                }
                if let Some(next) = next {
                    b.send_viewed(page, item, path, next, cx);
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(crate) fn viewed_box(
        &self,
        id: impl Into<gpui::ElementId>,
        path: &str,
        header: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<Div>> {
        let mark = self.tabs.review().viewed.get(path)?;
        let seen = mark == Mark::Seen;
        let path = path.to_owned();
        let tip = match (mark, header) {
            (Mark::Changed, _) => "Changed since you viewed it",
            (Mark::Seen, _) => "Mark as not viewed",
            (_, true) => "Mark as viewed and open the next file (V)",
            _ => "Mark as viewed",
        };
        let key = format!("viewed-{header}-{path}");
        let check = row()
            .size(px(14.))
            .flex_none()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(rgb(match mark {
                Mark::Seen => self.accent.base,
                Mark::Changed => GOLD,
                Mark::Unseen => DIM,
            }))
            .when(seen, |el| {
                el.bg(rgb(self.accent.base))
                    .child(icon("check", self.accent.foreground()).size(px(10.)))
            });
        Some(
            row()
                .id(id)
                .flex_none()
                .gap(px(ICON_GAP))
                .h(px(24.))
                .px(px(5.))
                .rounded(px(BUTTON_RADIUS))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(HOVER)))
                .when(header, |el| {
                    el.tab_index(0)
                        .border_1()
                        .border_color(gpui::rgba(0))
                        .focus_visible(|s| s.border_color(rgb(FOCUS)))
                })
                .child(check)
                .when(header, |el| {
                    el.child(label("Viewed", if seen { FG } else { MUTED }, 12.))
                })
                .side_tip(key, self, cx, move || tooltip_label(tip, FG))
                .on_click(cx.listener(move |b, _, _, cx| {
                    cx.stop_propagation();
                    b.mark_viewed(&path, !seen, header, cx)
                })),
        )
    }

    pub(crate) fn viewed_progress(&self) -> Option<Div> {
        let state = self.tabs.review();
        let (seen, total) = state.viewed.progress(state.pull_files())?;
        let share = seen as f32 / total.max(1) as f32;
        Some(
            row()
                .flex_none()
                .gap(px(CONTROL_GAP))
                .child(label(format!("{seen} / {total} viewed"), MUTED, 13.))
                .child(
                    div()
                        .w(px(64.))
                        .h(px(4.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(rgb(ACTIVE))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(share))
                                .bg(rgb(if seen == total {
                                    GREEN
                                } else {
                                    self.accent.base
                                })),
                        ),
                ),
        )
    }
}

#[test]
fn marks_change_at_once_and_roll_back_after_errors() {
    let mut v = Viewed::default();
    v.known.insert("a".into(), Mark::Changed);
    assert!(v.want("a", true));
    assert_eq!(v.get("a"), Some(Mark::Seen));
    assert_eq!(v.finish("a", true, false), None);
    assert_eq!(v.get("a"), Some(Mark::Changed));
    assert!(v.want("a", true));
    assert!(!v.want("a", false));
    assert_eq!(v.finish("a", true, true), Some(false));
    assert_eq!(v.get("a"), Some(Mark::Unseen));
    assert_eq!(v.finish("a", false, true), None);
    assert_eq!(v.get("a"), Some(Mark::Unseen));
    assert_eq!(v.get("missing"), None);
    // A list requested before the last change does not undo it, but updates the rest.
    v.known.insert("b".into(), Mark::Seen);
    v.merge(vec![
        ("a".into(), Mark::Changed),
        ("b".into(), Mark::Changed),
    ]);
    assert_eq!(v.get("a"), Some(Mark::Unseen));
    assert_eq!(v.get("b"), Some(Mark::Changed));
}

#[test]
fn progress_and_next_file_skip_viewed_ones() {
    let mut state = ReviewState::default();
    state.set_files(["a", "b", "c"].map(|f| json!({"filename":f})).to_vec());
    assert_eq!(state.viewed.progress(&state.files), None);
    for (path, mark) in [("a", Mark::Unseen), ("b", Mark::Seen), ("c", Mark::Changed)] {
        state.viewed.known.insert(path.into(), mark);
    }
    assert_eq!(state.viewed.progress(&state.files), Some((1, 3)));
    assert_eq!(state.next_unviewed(), Some(2));
    state.file = 2;
    assert_eq!(state.next_unviewed(), Some(0));
    state.viewed.want("a", true);
    state.viewed.want("c", true);
    assert_eq!(state.next_unviewed(), None);
}
