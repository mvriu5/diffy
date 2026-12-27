use super::*;

#[derive(Clone, Debug)]
struct Entry {
    path: String,
    oid: String,
    folder: bool,
    submodule: bool,
}

fn entries(tree: &V, parent: &str) -> Result<Vec<Entry>> {
    let mut items: Vec<_> = tree["entries"]
        .as_array()
        .ok_or("Could not load folder.")?
        .iter()
        .map(|v| {
            let name = text(v, "name");
            Entry {
                path: if parent.is_empty() {
                    name.into()
                } else {
                    format!("{parent}/{name}")
                },
                oid: text(v, "oid").into(),
                folder: v["type"] == "tree",
                submodule: v["type"] == "commit",
            }
        })
        .collect();
    items.sort_by_cached_key(|e| (!e.folder, e.path.to_lowercase()));
    Ok(items)
}

enum Content {
    Folder(Vec<Entry>),
    Code(Arc<review::Document>),
    Notice(&'static str),
}

fn decode(entry: &Entry, object: &V) -> Result<Content> {
    if entry.folder {
        return entries(object, &entry.path).map(Content::Folder);
    }
    if object["isBinary"] == true {
        return Ok(Content::Notice("Binary file · No text preview"));
    }
    if object["isTruncated"] == true {
        return Ok(Content::Notice("File too large to preview"));
    }
    let source = object["text"].as_str().ok_or("Could not load file.")?;
    if source.is_empty() {
        return Ok(Content::Notice("Empty file"));
    }
    Ok(Content::Code(Arc::new(review::Document::new(
        &entry.path,
        source,
    ))))
}

fn fetch(api: &api::Backend, repo: &str, entry: &Entry) -> Result<Content> {
    let (owner, name) = repo.split_once('/').ok_or("Invalid repository.")?;
    let query = r#"query($owner:String!,$name:String!,$oid:GitObjectID!){
        repository(owner:$owner,name:$name){object(oid:$oid){
            ... on Tree{entries{name type oid}}
            ... on Blob{isBinary isTruncated text}
        }}
    }"#;
    let data = api.json(
        "/graphql",
        Some(json!({"query":query,
        "variables":{"owner":owner,"name":name,"oid":entry.oid}})),
    )?;
    decode(entry, &data["data"]["repository"]["object"])
}

#[derive(Default)]
pub(super) struct Browser {
    root: String,
    folders: HashMap<String, Result<Vec<Entry>>>,
    expanded: HashSet<String>,
    loading: HashSet<String>,
    selected: Option<Entry>,
    preview: Option<Result<Content>>,
    recent: std::collections::VecDeque<(String, Arc<review::Document>)>,
}

pub(super) fn sync_root(page: &mut Page, repo: &V) {
    let tree = &repo["defaultBranchRef"]["target"]["tree"];
    let oid = text(tree, "oid");
    if oid.is_empty() {
        page.files = None;
    } else if page
        .files
        .as_ref()
        .is_none_or(|f| f.root != oid || !matches!(f.folders.get(""), Some(Ok(_))))
    {
        page.files = Some(Box::new(Browser {
            root: oid.into(),
            folders: HashMap::from([(String::new(), entries(tree, ""))]),
            ..Default::default()
        }));
    }
}

impl Browser {
    // Each Browser belongs to one immutable root tree. Paths also determine syntax.
    fn select_file(&mut self, entry: &Entry) -> bool {
        self.selected = Some(entry.clone());
        self.preview = None;
        if entry.submodule {
            self.preview = Some(Ok(Content::Notice("Git submodule")));
            return true;
        }
        if let Some(index) = self.recent.iter().position(|(path, _)| path == &entry.path) {
            let cached = self.recent.remove(index).unwrap();
            self.preview = Some(Ok(Content::Code(cached.1.clone())));
            self.recent.push_front(cached);
            return true;
        }
        false
    }

    fn finish(&mut self, entry: Entry, result: Result<Content>) {
        self.loading.remove(&entry.path);
        if entry.folder {
            self.folders.insert(
                entry.path,
                result.and_then(|c| match c {
                    Content::Folder(items) => Ok(items),
                    _ => Err("Could not load folder."),
                }),
            );
        } else {
            if let Ok(Content::Code(doc)) = &result
                && doc.storage_bytes() <= 512 * 1024
            {
                self.recent.push_front((entry.path.clone(), doc.clone()));
                self.recent.truncate(6);
            }
            if self.selected.as_ref().is_some_and(|s| s.path == entry.path) {
                self.preview = Some(result);
            }
        }
    }

    fn tree(&self, parent: &str, depth: usize, id: usize, cx: &mut Context<Board>) -> Div {
        let mut list = col().flex_none();
        let items = match self.folders.get(parent) {
            Some(Ok(items)) if !items.is_empty() => items,
            other => {
                let message = match other {
                    None => return list.child(loading_lines(2)),
                    Some(Err(_)) => "Could not load folder. Click folder to retry.",
                    _ => "Empty folder",
                };
                return list.child(label(message, MUTED, 12.).whitespace_normal().p(px(12.)));
            }
        };
        for entry in items {
            let open = self.expanded.contains(&entry.path);
            let selected = self.selected.as_ref().is_some_and(|s| s.path == entry.path);
            let target = entry.clone();
            let name = entry.path.rsplit('/').next().unwrap_or_default();
            list = list.child(
                row()
                    .id(gpui::SharedString::from(entry.path.clone()))
                    .flex_none()
                    .h(px(32.))
                    .gap(px(7.))
                    .pr(px(10.))
                    .pl(px(10. + depth as f32 * 14.))
                    .cursor_pointer()
                    .when(selected, |el| el.bg(rgb(ACTIVE)))
                    .hover(|el| el.bg(rgb(HOVER)))
                    .when(entry.folder, |el| el.child(motion::chevron(open, DIM)))
                    .when(!entry.folder, |el| el.child(div().w(px(14.)).flex_none()))
                    .child(icon(
                        if entry.folder {
                            "folder"
                        } else if entry.submodule {
                            "branch"
                        } else {
                            "note"
                        },
                        if entry.folder { FG } else { MUTED },
                    ))
                    .child(label(name.to_owned(), FG, 13.).truncate())
                    .on_click(cx.listener(move |b, _, _, cx| b.open_entry(id, target.clone(), cx))),
            );
            if open {
                list = list.child(self.tree(&entry.path, depth + 1, id, cx));
            }
        }
        list
    }
}

impl Board {
    fn open_entry(&mut self, id: usize, entry: Entry, cx: &mut Context<Self>) {
        let (Some(api), Some(page)) = (self.api.clone(), self.tabs.by_id(id)) else {
            return;
        };
        let Some(files) = page.files.as_mut() else {
            return;
        };
        cx.notify();
        if entry.folder {
            if matches!(files.folders.get(&entry.path), Some(Err(_))) {
                files.folders.remove(&entry.path);
            } else if files.expanded.remove(&entry.path) {
                return;
            }
            files.expanded.insert(entry.path.clone());
            if files.folders.contains_key(&entry.path) {
                return;
            }
        } else if files.select_file(&entry) {
            return;
        }
        if !files.loading.insert(entry.path.clone()) {
            return;
        }
        let root = files.root.clone();
        let repo = page.target.path.clone();
        let client = api.clone();
        let task = cx.background_spawn(async move {
            let result = fetch(&client, &repo, &entry);
            (entry, result)
        });
        cx.spawn(async move |this, cx| {
            let (entry, result) = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api))
                    && let Some(files) = b.tabs.by_id(id).and_then(|p| p.files.as_mut())
                    && files.root == root
                {
                    files.finish(entry, result);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn repository_files(&self, page: &Page, repo: &V, cx: &mut Context<Self>) -> Div {
        let id = page.id;
        let mut header = row()
            .bg(rgb(SURFACE))
            .h(px(40.))
            .px(px(14.))
            .gap(px(10.))
            .child(label("Files", FG, 13.).font_weight(FontWeight::SEMIBOLD));
        let Some(files) = &page.files else {
            if page.loading {
                return card().child(header).child(loading_lines(4));
            }
            let message = if repo["defaultBranchRef"].is_null() {
                "Empty repository"
            } else {
                "Files unavailable"
            };
            return card()
                .child(header)
                .child(label(message, MUTED, 13.).p(px(14.)));
        };
        let selected = files.selected.as_ref();
        let tree = files.tree("", 0, id, cx);
        let mut panel = row().items_start().child(
            col()
                .id(("repo-tree", id))
                .overflow_y_scroll()
                .py(px(4.))
                .when(selected.is_some(), |el| {
                    el.w(gpui::relative(0.29))
                        .max_w(px(320.))
                        .flex_none()
                        .h(px(480.))
                        .border_r_1()
                        .border_color(rgb(LINE))
                })
                .when(selected.is_none(), |el| el.w_full().max_h(px(480.)))
                .child(tree),
        );
        if let Some(entry) = selected {
            header = header
                .child(label(entry.path.clone(), MUTED, 13.).flex_1().truncate())
                .child(
                    ghost()
                        .id("close-file")
                        .child(icon("close", MUTED))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            if let Some(files) = b.tabs.by_id(id).and_then(|p| p.files.as_mut()) {
                                files.selected = None;
                                files.preview = None;
                                cx.notify();
                            }
                        })),
                );
            let view = col().flex_1().min_w_0().overflow_hidden().h(px(480.));
            panel = panel.child(match &files.preview {
                Some(Ok(Content::Code(lines))) => {
                    let lines = lines.clone();
                    view.font_family("Geist Mono")
                        .text_size(px(12.))
                        .text_color(rgb(FG))
                        .child(
                            gpui::uniform_list(
                                gpui::SharedString::from(format!("source-{id}-{}", entry.path)),
                                lines.len(),
                                move |range, _, _| {
                                    range
                                        .map(|i| {
                                            row()
                                                .h(px(20.))
                                                .whitespace_nowrap()
                                                .child(
                                                    label((i + 1).to_string(), DIM, 12.)
                                                        .w(px(68.))
                                                        .flex_none()
                                                        .text_right()
                                                        .pr(px(14.)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .pr(px(16.))
                                                        .child(lines.line(i)),
                                                )
                                        })
                                        .collect()
                                },
                            )
                            .with_horizontal_sizing_behavior(
                                gpui::ListHorizontalSizingBehavior::Unconstrained,
                            )
                            .size_full(),
                        )
                }
                Some(Err(message)) => {
                    let entry = entry.clone();
                    view.child(
                        retry_row("retry-file", *message, cx, move |b, cx| {
                            b.open_entry(id, entry.clone(), cx)
                        })
                        .p(px(12.)),
                    )
                }
                Some(Ok(Content::Notice(message))) => {
                    view.child(label(*message, MUTED, 13.).p(px(12.)))
                }
                _ => view.child(loading_lines(6)),
            });
        }
        card().child(header).child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_first_and_nested_paths_preserve_names() {
        let items = entries(
            &json!({"entries":[
                {"type":"blob","name":"a #1.rs","oid":"a"},
                {"type":"tree","name":"Z","oid":"z"}
            ]}),
            "src",
        )
        .unwrap();
        assert_eq!(items[0].path, "src/Z");
        assert_eq!(items[1].path, "src/a #1.rs");
        let Ok(Content::Code(lines)) = decode(&items[1], &json!({"text":"  let x = 1;\r\n\n"}))
        else {
            panic!()
        };
        assert_eq!(lines.len(), 2);
        assert_eq!(lines.text(0), "  let x = 1;");
        for object in [
            json!({"isBinary":true}),
            json!({"isTruncated":true,"text":"partial"}),
            json!({"text":""}),
        ] {
            assert!(matches!(decode(&items[1], &object), Ok(Content::Notice(_))));
        }
    }

    #[test]
    fn preview_cache_reuses_documents_and_evicts_least_recently_used() {
        let mut browser = Browser::default();
        let file = |i: usize| Entry {
            path: format!("{i}.rs"),
            oid: i.to_string(),
            folder: false,
            submodule: false,
        };
        let doc = Arc::new(review::Document::new("0.rs", "fn main() {}"));
        for i in 0..6 {
            browser.finish(file(i), Ok(Content::Code(doc.clone())));
        }
        assert!(browser.select_file(&file(0)));
        browser.finish(file(6), Ok(Content::Code(doc.clone())));
        assert!(browser.select_file(&file(0)));
        assert!(matches!(&browser.preview, Some(Ok(Content::Code(hit))) if Arc::ptr_eq(hit, &doc)));
        assert!(!browser.select_file(&file(1)));
        browser.finish(file(1), Err("retry"));
        assert!(!browser.select_file(&file(1)));
    }

    #[test]
    fn stale_file_does_not_replace_current_preview() {
        let files = entries(
            &json!({"entries":[{"name":"a","type":"blob"},{"name":"b","type":"blob"}]}),
            "",
        )
        .unwrap();
        let mut browser = Browser {
            selected: Some(files[1].clone()),
            ..Default::default()
        };
        browser.finish(files[1].clone(), Ok(Content::Notice("current")));
        browser.finish(files[0].clone(), Err("late"));
        assert!(matches!(
            browser.preview,
            Some(Ok(Content::Notice("current")))
        ));
    }

    #[test]
    fn returning_collapses_sections_and_tree_changes_clear_cached_folders() {
        let dir = tempfile::tempdir().unwrap();
        let mut tabs = Tabs::load(dir.path().join("tabs.json"));
        let id = tabs
            .push(
                Target::parse("https://github.com/o/r").unwrap(),
                None,
                false,
            )
            .unwrap();
        let page = tabs.current_mut().unwrap();
        assert_eq!(page.expanded, [false; 2]);
        page.expanded = [true; 2];
        let repo =
            |oid: &str| json!({"defaultBranchRef":{"target":{"tree":{"oid":oid,"entries":[]}}}});
        sync_root(page, &repo("first"));
        page.files.as_mut().unwrap().expanded.insert("src".into());
        tabs.visit(None);
        tabs.visit(Some(id));
        let page = tabs.current_mut().unwrap();
        assert_eq!(page.expanded, [false; 2]);
        sync_root(page, &repo("first"));
        assert!(page.files.as_ref().unwrap().expanded.contains("src"));
        sync_root(page, &repo("second"));
        assert!(page.files.as_ref().unwrap().expanded.is_empty());
    }
}
