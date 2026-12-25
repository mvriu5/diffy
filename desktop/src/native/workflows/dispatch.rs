//! Starting a workflow by hand: repository, branch or tag, workflow and its inputs.
use super::*;
use gpui::Entity;
use textfield::TextField;
use yaml_rust2::{Yaml, YamlLoader};

const QUERY: &str = r#"query($owner:String!,$name:String!,$tree:String!,$ref:String!){repository(owner:$owner,name:$name){
 viewerPermission defaultBranchRef{name} ref(qualifiedName:$ref){name}
 base:object(expression:"HEAD:.github/workflows"){... on Tree{entries{name}}}
 tree:object(expression:$tree){... on Tree{entries{name object{... on Blob{text isTruncated}}}}}
 heads:refs(refPrefix:"refs/heads/",first:100,orderBy:{field:TAG_COMMIT_DATE,direction:DESC}){nodes{name} pageInfo{hasNextPage endCursor}}
 tags:refs(refPrefix:"refs/tags/",first:50,orderBy:{field:TAG_COMMIT_DATE,direction:DESC}){nodes{name} pageInfo{hasNextPage endCursor}}
}}"#;

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Text,
    Number,
    Flag,
    Choice(Vec<String>),
    Environment,
}

#[derive(Clone, Debug, PartialEq)]
struct Input {
    name: String,
    description: String,
    required: bool,
    default: String,
    kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
struct Workflow {
    id: u64,
    name: String,
    file: String,
    inputs: Vec<Input>,
}

struct Catalog {
    reference: String,
    refs: Vec<String>,
    workflows: Vec<Workflow>,
    environments: Vec<String>,
}

enum Value {
    Text(Entity<TextField>),
    Flag(bool),
    Choice(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Picker {
    Repo,
    Ref,
    Workflow,
    Input(usize),
}

pub(crate) struct Dispatch {
    token: Arc<()>,
    repo: String,
    repos: Vec<String>,
    reference: Entity<TextField>,
    loaded: Option<Result<Catalog>>,
    workflow: usize,
    values: Vec<Value>,
    picker: Option<Picker>,
    invalid: Option<(usize, &'static str)>,
}
impl Dispatch {
    pub fn picking(&self) -> bool {
        self.picker.is_some()
    }
    pub fn close_picker(&mut self) {
        self.picker = None
    }
    fn catalog(&self) -> Option<&Catalog> {
        self.loaded.as_ref()?.as_ref().ok()
    }
    fn chosen(&self) -> Option<&Workflow> {
        self.catalog()?.workflows.get(self.workflow)
    }
}

fn scalar(v: &Yaml) -> String {
    match v {
        Yaml::String(s) | Yaml::Real(s) => s.clone(),
        Yaml::Integer(n) => n.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        _ => String::new(),
    }
}

/// Name and inputs of a workflow, or None when it has no manual trigger.
fn parse(source: &str) -> Option<(String, Vec<Input>)> {
    const TRIGGER: &str = "workflow_dispatch";
    let docs = YamlLoader::load_from_str(source).ok()?;
    let doc = docs.first()?;
    let inputs = match &doc["on"] {
        Yaml::String(s) if s == TRIGGER => &Yaml::Null,
        Yaml::Array(events) if events.iter().any(|e| e.as_str() == Some(TRIGGER)) => &Yaml::Null,
        Yaml::Hash(events) => &events.get(&Yaml::String(TRIGGER.into()))?["inputs"],
        _ => return None,
    };
    let mut rows = vec![];
    for (name, spec) in inputs.as_hash().into_iter().flatten() {
        let options: Vec<_> = spec["options"]
            .as_vec()
            .into_iter()
            .flatten()
            .map(scalar)
            .collect();
        rows.push(Input {
            name: scalar(name),
            description: scalar(&spec["description"]),
            required: spec["required"].as_bool().unwrap_or(false),
            default: scalar(&spec["default"]),
            kind: match spec["type"].as_str() {
                Some("boolean") => Kind::Flag,
                Some("number") => Kind::Number,
                Some("environment") => Kind::Environment,
                Some("choice") if !options.is_empty() => Kind::Choice(options),
                _ => Kind::Text,
            },
        });
    }
    Some((scalar(&doc["name"]), rows))
}

/// GitHub only starts workflows whose file also exists on the default branch.
fn startable(repository: &V, states: &[V]) -> Vec<Workflow> {
    let base = nodes(&repository["base"]["entries"]);
    let mut rows: Vec<_> = nodes(&repository["tree"]["entries"])
        .iter()
        .filter_map(|entry| {
            let file = text(entry, "name");
            let known = states.iter().find(|w| {
                w["state"] == "active" && text(w, "path") == format!(".github/workflows/{file}")
            })?;
            if !base.iter().any(|b| b["name"] == file) || entry["object"]["isTruncated"] == true {
                return None;
            }
            let (name, inputs) = parse(text(&entry["object"], "text"))?;
            Some(Workflow {
                id: known["id"].as_u64()?,
                name: if name.is_empty() { file.into() } else { name },
                file: file.into(),
                inputs,
            })
        })
        .collect();
    rows.sort_by_cached_key(|w| w.name.to_lowercase());
    rows
}

const REFS: &str = r#"query($owner:String!,$name:String!,$prefix:String!,$cursor:String!){
 repository(owner:$owner,name:$name){
 refs(refPrefix:$prefix,first:100,after:$cursor,orderBy:{field:TAG_COMMIT_DATE,direction:DESC}){
 nodes{name} pageInfo{hasNextPage endCursor}
 }}}"#;

fn names(rows: &V) -> Vec<String> {
    nodes(rows)
        .iter()
        .map(|v| text(v, "name").to_owned())
        .collect()
}

fn load(
    request: &dyn Fn(&str, Option<V>) -> Result<V>,
    repo: &str,
    reference: &str,
) -> Result<Catalog> {
    if reference.contains(':') {
        return Err("This branch or tag does not exist.");
    }
    let (owner, name) = repo.split_once('/').ok_or("Choose a repository.")?;
    let asked = if reference.is_empty() {
        "HEAD"
    } else {
        reference
    };
    let reply = request(
        "/graphql",
        Some(json!({"query":QUERY,"variables":{
            "owner":owner,"name":name,"ref":asked,"tree":format!("{asked}:.github/workflows")
        }})),
    )?;
    let repository = &reply["data"]["repository"];
    if !repository.is_object() {
        return Err("Could not load this repository.");
    }
    if !matches!(
        text(repository, "viewerPermission"),
        "WRITE" | "MAINTAIN" | "ADMIN"
    ) {
        return Err("You need write access to this repository to start its workflows.");
    }
    if !reference.is_empty() && repository["ref"].is_null() {
        return Err("This branch or tag does not exist.");
    }
    let collection = |path: &str, key| {
        pagination::list(&format!("/repos/{repo}/{path}"), Some(key), |url| {
            request(url, None)
        })
    };
    let states = collection("actions/workflows", "workflows")?;
    let workflows = startable(repository, nodes(&states));
    let wants_environment = workflows
        .iter()
        .flat_map(|w| &w.inputs)
        .any(|i| i.kind == Kind::Environment);
    // Without this list the field accepts free text.
    let environments = if wants_environment {
        collection("environments", "environments").unwrap_or(V::Null)
    } else {
        V::Null
    };
    let mut refs = vec![];
    for kind in ["heads", "tags"] {
        if repository[kind].is_null() {
            continue;
        }
        let rows = pagination::connection(repository[kind].clone(), |cursor| {
            let mut next = request(
                "/graphql",
                Some(json!({
                    "query":REFS,
                    "variables":{"owner":owner,"name":name,"prefix":format!("refs/{kind}/"),"cursor":cursor}
                })),
            )?;
            Ok(next["data"]["repository"]["refs"].take())
        })?;
        refs.extend(names(&rows));
    }
    Ok(Catalog {
        reference: if reference.is_empty() {
            text(&repository["defaultBranchRef"], "name").into()
        } else {
            reference.into()
        },
        refs,
        workflows,
        environments: names(&environments),
    })
}

/// Validates the form. Errors name the input they belong to.
fn payload(
    reference: &str,
    inputs: &[Input],
    values: &[String],
) -> std::result::Result<V, (usize, &'static str)> {
    let mut filled = serde_json::Map::new();
    for (i, (input, value)) in inputs.iter().zip(values).enumerate() {
        let blank = value.trim().is_empty();
        if input.required && blank {
            return Err((i, "This input is required."));
        }
        if input.kind == Kind::Number
            && !blank
            && !value.trim().parse::<f64>().is_ok_and(f64::is_finite)
        {
            return Err((i, "Enter a number."));
        }
        // Leaving an input out applies its default, so a cleared one is sent as empty.
        if blank && input.default.is_empty() {
            continue;
        }
        let value = if input.kind == Kind::Number {
            value.trim()
        } else {
            value
        };
        filled.insert(input.name.clone(), value.into());
    }
    Ok(json!({"ref":reference,"inputs":filled}))
}

impl Board {
    pub(crate) fn open_dispatch(
        &mut self,
        repo: String,
        repos: Vec<String>,
        reference: String,
        cx: &mut Context<Self>,
    ) {
        if self.item_action.busy() {
            return;
        }
        let reference = self.text_entry("Default branch", false, &reference, cx);
        self.item_action = item_action::Action::run_workflow(Dispatch {
            token: Arc::new(()),
            repo,
            repos,
            reference,
            loaded: None,
            workflow: 0,
            values: vec![],
            picker: None,
            invalid: None,
        });
        self.panel = "item-action".into();
        self.load_dispatch(cx)
    }

    /// The Actions page starts with the repository of the open or newest run.
    pub(crate) fn dispatch_from_feed(&mut self, cx: &mut Context<Self>) {
        let repos = self.feed.writable();
        let name = |r: &V| text(&r["repository"], "full_name").to_owned();
        let open = self.runs.iter().find(|r| self.jobs.run == r["id"].as_u64());
        let first = open
            .into_iter()
            .chain(&self.runs)
            .map(name)
            .find(|n| repos.contains(n))
            .or_else(|| repos.first().cloned());
        if let Some(repo) = first {
            self.open_dispatch(repo, repos, String::new(), cx)
        }
    }

    pub(crate) fn dispatch_ref_focused(&self, window: &Window, cx: &App) -> bool {
        self.item_action
            .dispatch
            .as_ref()
            .is_some_and(|d| d.reference.read(cx).focus_handle().is_focused(window))
    }

    pub(crate) fn load_dispatch(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if self.item_action.busy() {
            return;
        }
        self.item_action.set_error(None);
        let Some(form) = &mut self.item_action.dispatch else {
            return;
        };
        let previous = form.chosen().map(|w| w.file.clone());
        form.token = Arc::new(());
        let token = Arc::downgrade(&form.token);
        form.loaded = None;
        form.values.clear();
        form.invalid = None;
        form.picker = None;
        let repo = form.repo.clone();
        let reference = form.reference.read(cx).text().trim().to_owned();
        cx.notify();
        let active = token.clone();
        let task = cx.background_spawn(async move {
            load(
                &|path, body| {
                    if active.upgrade().is_none() {
                        return Err("Stopped.");
                    }
                    api.json(path, body)
                },
                &repo,
                &reference,
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                let Some(form) = &mut b.item_action.dispatch else {
                    return;
                };
                if !token.ptr_eq(&Arc::downgrade(&form.token)) {
                    return;
                }
                if let Ok(catalog) = &result {
                    let name = catalog.reference.clone();
                    form.reference.update(cx, |f, cx| {
                        if f.text().trim().is_empty() {
                            f.set_text(&name, cx)
                        }
                    });
                    form.workflow = catalog
                        .workflows
                        .iter()
                        .position(|w| Some(&w.file) == previous.as_ref())
                        .unwrap_or_default();
                }
                form.loaded = Some(result);
                b.fill_inputs(cx)
            });
        })
        .detach();
    }

    fn fill_inputs(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.item_action.dispatch else {
            return;
        };
        let environments = form.catalog().map_or(vec![], |c| c.environments.clone());
        let inputs = form.chosen().map_or(vec![], |w| w.inputs.clone());
        let values = inputs
            .into_iter()
            .map(|input| {
                let pick = |options: &[String]| {
                    Value::Choice(
                        options
                            .iter()
                            .position(|o| *o == input.default)
                            .unwrap_or_default(),
                    )
                };
                match &input.kind {
                    Kind::Flag => Value::Flag(input.default == "true"),
                    Kind::Choice(options) => pick(options),
                    Kind::Environment if !environments.is_empty() => pick(&environments),
                    Kind::Number => Value::Text(self.text_entry("0", false, &input.default, cx)),
                    _ => Value::Text(self.text_entry("", false, &input.default, cx)),
                }
            })
            .collect();
        if let Some(form) = &mut self.item_action.dispatch {
            form.values = values;
            form.invalid = None;
        }
        cx.notify()
    }

    fn start_dispatch(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if self.item_action.busy() || self.panel != "item-action" {
            return;
        }
        let Some(form) = &mut self.item_action.dispatch else {
            return;
        };
        let Some((workflow, catalog)) = form.chosen().zip(form.catalog()) else {
            return;
        };
        let values: Vec<_> = workflow
            .inputs
            .iter()
            .zip(&form.values)
            .map(|(input, value)| match value {
                Value::Text(field) => field.read(cx).text().to_owned(),
                Value::Flag(on) => on.to_string(),
                Value::Choice(i) => match &input.kind {
                    Kind::Choice(options) => options.get(*i),
                    _ => catalog.environments.get(*i),
                }
                .cloned()
                .unwrap_or_default(),
            })
            .collect();
        let body = match payload(&catalog.reference, &workflow.inputs, &values) {
            Ok(body) => body,
            Err(invalid) => {
                form.invalid = Some(invalid);
                if let Some(Value::Text(field)) = form.values.get(invalid.0) {
                    let field = field.clone();
                    self.focus_soon(&field, cx);
                }
                return cx.notify();
            }
        };
        let path = format!(
            "/repos/{}/actions/workflows/{}/dispatches",
            form.repo, workflow.id
        );
        form.invalid = None;
        self.item_action.set_busy(true);
        self.item_action.set_error(None);
        cx.notify();
        let owner = api.clone();
        let task = cx.background_spawn(async move { api.send("POST", &path, Some(body)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let started = this.update(cx, |b, cx| {
                b.item_action.set_busy(false);
                cx.notify();
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    return false;
                }
                if let Err(e) = result {
                    b.item_action.set_error(Some(e));
                    return false;
                }
                if b.panel == "item-action" {
                    b.panel.clear();
                }
                b.pulse.confirm("Workflow started");
                true
            });
            if !started.unwrap_or(false) {
                return;
            }
            // The new run appears in GitHub's list with a short delay.
            cx.background_executor()
                .timer(std::time::Duration::from_secs(3))
                .await;
            let _ = this.update(cx, |b, cx| {
                if b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    b.load_runs(cx)
                }
            });
        })
        .detach();
    }

    fn dispatch_pick(&mut self, picker: Picker, index: usize, cx: &mut Context<Self>) {
        let Some(form) = &mut self.item_action.dispatch else {
            return;
        };
        form.picker = None;
        match picker {
            Picker::Repo => {
                let Some(repo) = form.repos.get(index).cloned() else {
                    return;
                };
                if form.repo != repo {
                    form.repo = repo;
                    form.reference.update(cx, |f, cx| f.set_text("", cx));
                    self.load_dispatch(cx)
                }
            }
            Picker::Ref => {
                let Some(name) = form.catalog().and_then(|c| c.refs.get(index)).cloned() else {
                    return;
                };
                form.reference.update(cx, |f, cx| f.set_text(&name, cx));
                self.load_dispatch(cx)
            }
            Picker::Workflow => {
                form.workflow = index;
                self.fill_inputs(cx)
            }
            Picker::Input(i) => {
                if let Some(value) = form.values.get_mut(i) {
                    *value = Value::Choice(index)
                }
            }
        }
        cx.notify()
    }

    fn dispatch_select(
        &self,
        picker: Picker,
        value: String,
        options: impl FnOnce() -> Vec<(usize, String)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let form = self.item_action.dispatch.as_ref();
        let open = form.is_some_and(|d| d.picker == Some(picker));
        let id = match picker {
            Picker::Repo => 0,
            Picker::Ref => 1,
            Picker::Workflow => 2,
            Picker::Input(i) => i + 3,
        };
        let busy = self.item_action.busy();
        let face = focus::reachable(select_box(("dispatch-select", id), open, busy))
            .child(label(value.clone(), FG, 13.).truncate().flex_1().min_w_0())
            .child(motion::dropdown(open))
            .when(!busy, |el| {
                el.on_click(cx.listener(move |b, _, _, cx| {
                    let closed = b.just_closed("dispatch-select");
                    if let Some(form) = &mut b.item_action.dispatch {
                        form.picker = (!closed && !open).then_some(picker);
                    }
                    b.nav.get_mut().index = Some(0);
                    b.nav
                        .get_mut()
                        .scroll
                        .scroll_to_item(0, gpui::ScrollStrategy::Top);
                    cx.notify()
                }))
            });
        let mut field = col().min_w_0().child(face);
        if open {
            let options = std::rc::Rc::new(options());
            let mut list = select_list("dispatch-options", 320.).on_mouse_down_out(cx.listener(
                |b, _, _, cx| {
                    b.item_action.close_picker();
                    b.note_closed("dispatch-select".into());
                    cx.notify()
                },
            ));
            if options.is_empty() {
                list = list.child(label("Nothing to choose from.", MUTED, 12.).p(px(8.)));
            }
            if !options.is_empty() {
                let rows = options.clone();
                list = list.child(self.virtual_options(
                    "dispatch-items",
                    rows.len(),
                    move |i, _| {
                        let name = &rows[i].1;
                        (name.clone(), *name == value, None, None)
                    },
                    std::rc::Rc::new(move |i, b, cx| {
                        b.note_closed("dispatch-select".into());
                        b.dispatch_pick(picker, options[i].0, cx);
                    }),
                    cx,
                ));
            }
            field = field.child(floating(list));
        }
        field
    }

    fn dispatch_input(
        &self,
        i: usize,
        input: &Input,
        value: &Value,
        catalog: &Catalog,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = if input.description.is_empty() {
            input.name.clone()
        } else {
            input.description.clone()
        };
        let caption = row()
            .gap(px(4.))
            .child(label(name, MUTED, 13.).whitespace_normal().min_w_0())
            .when(input.required, |el| el.child(label("*", RED, 13.)));
        match value {
            Value::Flag(on) => row().child(
                focus::reachable(row())
                    .gap(px(10.))
                    .min_w_0()
                    .rounded(px(SMALL_RADIUS))
                    .cursor_pointer()
                    .id(("dispatch-flag", i))
                    .child(focus::checkbox(self.accent, *on))
                    .child(caption)
                    .when(!self.item_action.busy(), |el| {
                        el.on_click(cx.listener(move |b, _, _, cx| {
                            if let Some(Value::Flag(on)) = b
                                .item_action
                                .dispatch
                                .as_mut()
                                .and_then(|d| d.values.get_mut(i))
                            {
                                *on = !*on;
                            }
                            cx.notify()
                        }))
                    }),
            ),
            Value::Text(field) => col()
                .gap(px(ICON_GAP))
                .child(caption)
                .child(div().text_size(px(13.)).child(field.clone())),
            Value::Choice(at) => {
                let options = match &input.kind {
                    Kind::Choice(options) => options,
                    _ => &catalog.environments,
                };
                col()
                    .gap(px(ICON_GAP))
                    .child(caption)
                    .child(self.dispatch_select(
                        Picker::Input(i),
                        options.get(*at).cloned().unwrap_or_default(),
                        || options.iter().cloned().enumerate().collect(),
                        cx,
                    ))
            }
        }
    }

    pub(crate) fn dispatch_panel(&self, form: &Dispatch, cx: &mut Context<Self>) -> Div {
        let caption = |name: &'static str| label(name, MUTED, 13.);
        let typed = form.reference.read(cx).text().trim().to_owned();
        let busy = self.item_action.busy();
        let mut body = col().gap(px(GROUP_GAP));
        body = if form.repos.len() > 1 {
            body.child(col().gap(px(ICON_GAP)).child(caption("Repository")).child(
                self.dispatch_select(
                    Picker::Repo,
                    form.repo.clone(),
                    || form.repos.iter().cloned().enumerate().collect(),
                    cx,
                ),
            ))
        } else {
            body.child(label(form.repo.clone(), MUTED, 13.).truncate())
        };
        let stale = form.catalog().is_some_and(|c| c.reference != typed);
        let mut reference = row()
            .gap(px(CONTROL_GAP))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .child(form.reference.clone()),
            )
            .when(stale || matches!(form.loaded, Some(Err(_))), |el| {
                el.child(
                    button("Load")
                        .id("load-ref")
                        .on_click(cx.listener(|b, _, _, cx| b.load_dispatch(cx))),
                )
            });
        if let Some(catalog) = form.catalog() {
            // Typing narrows the list; an unchanged name shows all of it.
            let query = if stale {
                typed.to_lowercase()
            } else {
                String::new()
            };
            let options = || {
                catalog
                    .refs
                    .iter()
                    .enumerate()
                    .filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(&query))
                    .map(|(i, name)| (i, name.clone()))
                    .collect()
            };
            reference = reference.child(
                self.dispatch_select(Picker::Ref, "Browse".into(), options, cx)
                    .w(px(110.))
                    .flex_none(),
            );
        }
        body = body.child(
            col()
                .gap(px(ICON_GAP))
                .child(caption("Branch or tag"))
                .child(reference),
        );
        match &form.loaded {
            None => body = body.child(loading_lines(3)),
            Some(Err(e)) => body = body.child(error_notice(*e)),
            Some(Ok(catalog)) if catalog.workflows.is_empty() => {
                body = body.child(
                    label(
                        "No active workflow on this branch can be started manually. It needs a workflow_dispatch trigger and must also exist on the default branch.",
                        MUTED,
                        13.,
                    )
                    .whitespace_normal(),
                )
            }
            Some(Ok(catalog)) if !stale => {
                let title = |w: &Workflow| {
                    if w.name == w.file {
                        w.file.clone()
                    } else {
                        format!("{} · {}", w.name, w.file)
                    }
                };
                body = body.child(
                    col()
                        .gap(px(ICON_GAP))
                        .child(caption("Workflow"))
                        .child(self.dispatch_select(
                            Picker::Workflow,
                            form.chosen().map(title).unwrap_or_default(),
                            || catalog.workflows.iter().map(title).enumerate().collect(),
                            cx,
                        )),
                );
                let inputs = form.chosen().map_or(&[][..], |w| &w.inputs);
                for (i, (input, value)) in inputs.iter().zip(&form.values).enumerate() {
                    let error = form.invalid.filter(|(at, _)| *at == i);
                    body = body.child(
                        self.dispatch_input(i, input, value, catalog, cx)
                            .when_some(error, |el, (_, e)| el.child(label(e, RED, 12.))),
                    );
                }
            }
            _ => {
                body = body.child(label(
                    "Load this branch or tag to see its workflows.",
                    MUTED,
                    13.,
                ))
            }
        }
        let ready = !busy && !stale && form.chosen().is_some();
        let panel = dialog_card()
            .w(px(560.))
            .max_h_full()
            .child(heading("Run workflow"))
            .child(
                div()
                    .id("dispatch-form")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
            .when_some(self.item_action.error(), |el, e| el.child(error_notice(e)))
            .child(
                dialog_footer()
                    .child(
                        ghost()
                            .child("Cancel")
                            .id("cancel")
                            .on_click(cx.listener(|b, _, _, cx| b.action("close", cx))),
                    )
                    .child(
                        submit(
                            if busy { "Starting …" } else { "Run workflow" },
                            self.accent,
                            !ready,
                        )
                        .id("confirm")
                        .when(ready, |el| {
                            el.on_click(cx.listener(|b, _, _, cx| b.start_dispatch(cx)))
                        }),
                    ),
            );
        centered_dialog(panel, cx)
    }
}

#[cfg(test)]
const SAMPLE: &str = r#"
name: Deploy
on:
  push:
  workflow_dispatch:
    inputs:
      note: {description: What changed, required: true}
      dry: {type: boolean, default: true}
      level: {type: choice, options: [low, 2, high], default: 2}
      count: {type: number, default: 1.5}
      target: {type: environment, required: true}
jobs: {}
"#;

#[test]
fn manual_triggers_and_typed_inputs_are_read() {
    let (name, inputs) = parse(SAMPLE).unwrap();
    assert_eq!(name, "Deploy");
    assert_eq!(
        inputs.iter().map(|i| i.kind.clone()).collect::<Vec<_>>(),
        [
            Kind::Text,
            Kind::Flag,
            Kind::Choice(vec!["low".into(), "2".into(), "high".into()]),
            Kind::Number,
            Kind::Environment
        ]
    );
    assert_eq!(
        inputs.iter().map(|i| &*i.default).collect::<Vec<_>>(),
        ["", "true", "2", "1.5", ""]
    );
    assert!(inputs[0].required && !inputs[1].required);
    assert_eq!(inputs[0].description, "What changed");
    for source in [
        "on: workflow_dispatch",
        "on: [push, workflow_dispatch]",
        "\"on\":\n  workflow_dispatch:",
    ] {
        assert_eq!(parse(source), Some((String::new(), vec![])), "{source}");
    }
    for source in ["on: push", "on:\n  push:", "name: x", "a: [", ""] {
        assert_eq!(parse(source), None, "{source}");
    }
}

#[test]
fn only_active_workflows_known_to_the_default_branch_are_offered() {
    let entry = |name: &str| json!({"name":name,"object":{"text":SAMPLE,"isTruncated":false}});
    let repository = json!({
        "base":{"entries":[{"name":"a.yml"},{"name":"off.yml"}]},
        "tree":{"entries":[entry("a.yml"),entry("off.yml"),entry("new.yml")]}
    });
    let state = |id: u64, name: &str, state: &str| json!({"id":id,"path":format!(".github/workflows/{name}"),"state":state});
    let states = [
        state(1, "a.yml", "active"),
        state(2, "off.yml", "disabled_manually"),
        state(3, "new.yml", "active"),
    ];
    let rows = startable(&repository, &states);
    assert_eq!(rows.iter().map(|w| w.id).collect::<Vec<_>>(), [1]);
}

#[test]
fn inputs_are_validated_before_sending() {
    let inputs = parse(SAMPLE).unwrap().1;
    let fill = |values: [&str; 5]| payload("main", &inputs, &values.map(String::from));
    assert_eq!(
        fill(["fix", "false", "high", " 3 ", "prod"]).unwrap(),
        json!({"ref":"main","inputs":{"note":"fix","dry":"false","level":"high","count":"3","target":"prod"}})
    );
    assert_eq!(
        fill([" ", "true", "low", "1", "prod"]),
        Err((0, "This input is required."))
    );
    assert_eq!(
        fill(["x", "true", "low", "many", "prod"]),
        Err((3, "Enter a number."))
    );
    assert_eq!(
        fill(["x", "true", "low", "1", ""]),
        Err((4, "This input is required."))
    );
    // A cleared input must not fall back to its default.
    assert_eq!(
        fill(["x", "true", "low", "", "prod"]).unwrap()["inputs"]["count"],
        ""
    );
}

#[test]
fn loading_explains_missing_refs_and_permissions() {
    let run = |permission: &str, found: bool, reference: &str| {
        load(
            &|path, _| {
                Ok(if path == "/graphql" {
                    json!({"data":{"repository":{"viewerPermission":permission,"defaultBranchRef":{"name":"main"},
                        "ref":if found { json!({"name":"x"}) } else { V::Null },"heads":{"nodes":[{"name":"main"}]}}}})
                } else {
                    json!({"workflows":[]})
                })
            },
            "o/r",
            reference,
        )
        .map(|c| c.reference)
    };
    assert_eq!(run("WRITE", false, ""), Ok("main".into()));
    assert_eq!(run("WRITE", true, "x"), Ok("x".into()));
    assert!(run("WRITE", false, "x").is_err());
    assert!(run("READ", true, "x").unwrap_err().contains("write access"));
    assert!(run("WRITE", true, "x:y").is_err());
}

#[test]
fn catalog_includes_workflows_and_branches_from_later_pages() {
    let catalog = load(&|path, body| {
        if let Some(query) = body {
            if query["query"] == REFS {
                assert_eq!(query["variables"]["cursor"], "next");
                assert_eq!(query["variables"]["prefix"], "refs/heads/");
                return Ok(json!({"data":{"repository":{"refs":{"nodes":[{"name":"release"}],"pageInfo":{"hasNextPage":false}}}}}));
            }
            return Ok(json!({"data":{"repository":{
                "viewerPermission":"WRITE",
                "defaultBranchRef":{"name":"main"},
                "base":{"entries":[{"name":"deploy.yml"}]},
                "tree":{"entries":[{"name":"deploy.yml","object":{"text":"on: workflow_dispatch"}}]},
                "heads":{"nodes":[{"name":"main"}],"pageInfo":{"hasNextPage":true,"endCursor":"next"}}
            }}}));
        }
        match path {
            "/repos/o/r/actions/workflows?per_page=100&page=1" => Ok(json!({"workflows":vec![V::Null;100],"total_count":101})),
            "/repos/o/r/actions/workflows?per_page=100&page=2" => Ok(json!({"workflows":[{"id":101,"path":".github/workflows/deploy.yml","state":"active"}]})),
            _ => Err("Unexpected request"),
        }
    }, "o/r", "").unwrap();
    assert_eq!(catalog.refs, ["main", "release"]);
    assert_eq!(catalog.workflows[0].id, 101);
}
