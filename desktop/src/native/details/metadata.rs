//! Labels and assignees. Every change is a single addition or removal.
use super::*;
use gpui::SharedString;

pub(super) type Request = (&'static str, String, Option<V>);

fn field(kind: editors::Kind) -> (&'static str, &'static str) {
    if kind == editors::Kind::Labels {
        ("labels", "name")
    } else {
        ("assignees", "login")
    }
}

fn segment(name: &str) -> Result<String> {
    if matches!(name, "" | "." | "..") {
        return Err("This label cannot be changed here.");
    }
    Ok(name
        .bytes()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.') {
                char::from(c).to_string()
            } else {
                format!("%{c:02X}")
            }
        })
        .collect())
}

fn request(kind: editors::Kind, repo: &str, n: u64, name: &str, on: bool) -> Result<Request> {
    let path = format!("/repos/{repo}/issues/{n}/{}", field(kind).0);
    Ok(match (kind == editors::Kind::Labels, on) {
        (true, true) => ("POST", path, Some(json!({"labels":[name]}))),
        (true, false) => ("DELETE", format!("{path}/{}", segment(name)?), None),
        (false, on) => (
            if on { "POST" } else { "DELETE" },
            path,
            Some(json!({"assignees":[name]})),
        ),
    })
}

fn contains(rows: &V, key: &str, name: &str) -> bool {
    nodes(rows)
        .iter()
        .any(|v| text(v, key).eq_ignore_ascii_case(name))
}

/// GitHub answers with the resulting labels, or with the issue for assignees.
fn applied(kind: editors::Kind, reply: &V, name: &str, on: bool) -> bool {
    let (list, key) = field(kind);
    let rows = if kind == editors::Kind::Labels {
        reply
    } else {
        &reply[list]
    };
    contains(rows, key, name) == on
}

fn set_member(extra: &mut V, kind: editors::Kind, value: &V, on: bool) {
    let (list, key) = field(kind);
    let rows = &mut extra[list]["nodes"];
    if !rows.is_array() {
        *rows = json!([]);
    }
    let name = text(value, key);
    let present = contains(rows, key, name);
    let rows = rows.as_array_mut().unwrap();
    if on && !present {
        rows.push(value.clone())
    } else if !on {
        rows.retain(|v| !text(v, key).eq_ignore_ascii_case(name))
    }
}

/// Chosen entries first, then the rest in alphabetical order.
fn options(kind: editors::Kind, current: &V, all: &[V], query: &str) -> Vec<(V, bool)> {
    let key = field(kind).1;
    let query = query.trim().trim_start_matches('@').to_lowercase();
    let mut seen = HashSet::new();
    let mut rows: Vec<_> = nodes(current)
        .iter()
        .map(|v| (v.clone(), true))
        .chain(all.iter().map(|v| (v.clone(), false)))
        .filter(|(v, _)| {
            let name = text(v, key).to_lowercase();
            !name.is_empty() && name.contains(&query) && seen.insert(name)
        })
        .collect();
    rows.sort_by_cached_key(|(v, chosen)| (!chosen, text(v, key).to_lowercase()));
    rows
}

impl Board {
    fn toggle_member(
        &mut self,
        item: &V,
        kind: editors::Kind,
        value: V,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.api.clone() else { return };
        let key = text(item, "id").to_owned();
        let name = text(&value, field(kind).1).to_owned();
        let pending = format!("{}:{}", field(kind).0, name.to_lowercase());
        let (method, path, body) = match request(kind, repo(item), number(item), &name, on) {
            Ok(request) => request,
            Err(e) => {
                self.set_editor_error(Some(e));
                return cx.notify();
            }
        };
        let Some(d) = self.details.get_mut(&key) else {
            return;
        };
        let Some(extra) = &mut d.extra else { return };
        if !d.changing.insert(pending.clone()) {
            return;
        }
        set_member(extra, kind, &value, on);
        self.set_editor_error(None);
        cx.notify();
        let client = api.clone();
        let task = cx.background_spawn(async move {
            let reply = client.send(method, &path, body)?;
            if applied(kind, &reply, &name, on) {
                Ok(())
            } else if kind == editors::Kind::Labels {
                Err("GitHub did not change the label. Check your permissions.")
            } else {
                Err("GitHub did not change the assignee. The person may not have access.")
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if !b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &api)) {
                    return;
                }
                if let Some(d) = b.details.get_mut(&key) {
                    d.changing.remove(&pending);
                    if let Some(extra) = &mut d.extra {
                        set_member(extra, kind, &value, if result.is_ok() { on } else { !on });
                    }
                }
                // Reload once the last change of a series is done.
                let settled = b.details.get(&key).is_some_and(|d| d.changing.is_empty());
                b.changed_detail(&key, settled, cx);
                if settled && kind == editors::Kind::Assignees && result.is_ok() {
                    b.refresh(cx);
                }
                if let Err(e) = result
                    && !b.set_editor_error(Some(e))
                {
                    b.error = Some(e);
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn metadata(&self, item: &V, d: &Detail, cx: &mut Context<Self>) -> Div {
        let extra = d.extra.as_ref().unwrap_or(&V::Null);
        let list = |name: &str| {
            let rows = &extra[name]["nodes"];
            if rows.is_array() {
                nodes(rows)
            } else {
                nodes(&item[name]["nodes"])
            }
        };
        let id = text(item, "id");
        let mut labels = row().flex_wrap().min_w_0().gap(px(5.));
        let entries = list("labels");
        for entry in entries {
            let tint = u32::from_str_radix(text(entry, "color"), 16).unwrap_or(DIM);
            labels = labels.child(
                row()
                    .h(px(20.))
                    .px(px(7.))
                    .gap(px(5.))
                    .max_w(px(220.))
                    .rounded_full()
                    .bg(rgb(ACTIVE))
                    .child(dot(tint).size(px(7.)))
                    .child(label(text(entry, "name").to_owned(), FG, 11.).truncate()),
            );
        }
        if entries.is_empty() && d.extra.is_some() {
            labels = labels.child(label("None", MUTED, 12.));
        }
        let mut people = row().flex_wrap().min_w_0().gap(px(6.));
        let users = list("assignees");
        for user in users {
            people = people.child(row().gap(px(5.)).child(self.avatar(user)).child(label(
                text(user, "login").to_owned(),
                FG,
                12.,
            )));
        }
        if users.is_empty() {
            people = people.child(label("Unassigned", MUTED, 12.));
        }
        let group = |title: &'static str, content: Div, control: Option<Div>| {
            row()
                .min_w_0()
                .gap(px(6.))
                .child(label(title, MUTED, 12.).flex_none())
                .child(content)
                .children(control)
        };
        let label_button = (extra["viewerCanLabel"] == true)
            .then(|| self.member_button(item, id, editors::Kind::Labels, cx));
        let people_button = (extra["viewerCanAssign"] == true)
            .then(|| self.member_button(item, id, editors::Kind::Assignees, cx));
        row()
            .flex_wrap()
            .gap_x(px(20.))
            .gap_y(px(6.))
            .child(group("Labels:", labels, label_button))
            .child(group("Assignees:", people, people_button))
    }

    fn member_button(
        &self,
        item: &V,
        id: &str,
        kind: editors::Kind,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = format!("{}-{id}", field(kind).0);
        let open = self.editing(&key, kind);
        let target = item.clone();
        let title = if kind == editors::Kind::Labels {
            "Edit labels"
        } else {
            "Edit assignees"
        };
        let trigger = ghost()
            .size(px(22.))
            .px_0()
            .id(SharedString::from(key.clone()))
            .child(icon("pencil", if open { self.accent.light } else { MUTED }).size(px(12.)))
            .when(!open, |el| {
                el.side_tip(key.clone(), self, cx, || tooltip_label(title, FG))
            })
            .on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                b.open_editor(kind, key.clone(), target.clone(), cx)
            }));
        div()
            .relative()
            .flex_none()
            .child(trigger)
            .when(open, |el| {
                el.child(self.popover(self.member_menu(item, kind, cx), cx))
            })
    }

    fn member_menu(&self, item: &V, kind: editors::Kind, cx: &mut Context<Self>) -> Div {
        let mut menu = col().gap(px(5.)).p(px(4.));
        let Some(editor) = &self.edits.open else {
            return menu;
        };
        let query = self
            .edits
            .flow
            .search
            .as_ref()
            .map(|f| f.read(cx).text().to_owned())
            .unwrap_or_default();
        menu = menu.children(self.edits.flow.search.clone());
        let all: &[V] = match &editor.loaded {
            Some(Ok(editors::Loaded::Labels(rows) | editors::Loaded::People(rows))) => rows,
            Some(Err(e)) => return menu.child(error_notice(*e)),
            _ => return menu.child(loading_lines(3)),
        };
        let Some(d) = self.details.get(text(item, "id")) else {
            return menu;
        };
        let (list, key) = field(kind);
        let current = d.extra.as_ref().map_or(&V::Null, |v| &v[list]["nodes"]);
        let mut rows = col()
            .id("member-options")
            .max_h(px(250.))
            .overflow_y_scroll()
            .track_scroll(&self.edits.flow.scroll);
        let choices = options(kind, current, all, &query);
        if choices.is_empty() {
            rows = rows.child(label("Nothing found.", MUTED, 12.).p(px(8.)));
        }
        for (i, (value, chosen)) in choices.into_iter().enumerate() {
            let name = text(&value, key).to_owned();
            let busy = d
                .changing
                .contains(&format!("{list}:{}", name.to_lowercase()));
            let lead = if kind == editors::Kind::Labels {
                dot(u32::from_str_radix(text(&value, "color"), 16).unwrap_or(DIM))
            } else {
                self.avatar(&value)
            };
            let target = item.clone();
            let act: Act = std::rc::Rc::new(move |b: &mut Board, cx| {
                b.toggle_member(&target, kind, value.clone(), !chosen, cx)
            });
            let lit = self.nav_pick(act.clone());
            rows = rows.child(
                select_option(("member", i), false)
                    .when(lit, |el| el.bg(rgb(ACTIVE)))
                    .when(busy, |el| el.opacity(0.5))
                    .child(lead)
                    .child(label(name, FG, 13.).truncate().flex_1().min_w_0())
                    .when(chosen, |el| el.child(motion::tick(self.accent.light)))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        act(b, cx)
                    })),
            );
        }
        menu.child(rows)
            .when_some(editor.error, |el, e| el.child(error_notice(e)))
    }
}

#[test]
fn metadata_changes_are_sent_as_single_deltas() {
    use editors::Kind::{Assignees, Labels};
    assert_eq!(
        request(Labels, "o/r", 7, "good first", true).unwrap(),
        (
            "POST",
            "/repos/o/r/issues/7/labels".into(),
            Some(json!({"labels":["good first"]}))
        )
    );
    assert_eq!(
        request(Labels, "o/r", 7, "area/ui #1", false).unwrap(),
        (
            "DELETE",
            "/repos/o/r/issues/7/labels/area%2Fui%20%231".into(),
            None
        )
    );
    assert!(request(Labels, "o/r", 7, "..", false).is_err());
    let (method, path, body) = request(Assignees, "o/r", 7, "ada", false).unwrap();
    assert_eq!(
        (method, path.as_str()),
        ("DELETE", "/repos/o/r/issues/7/assignees")
    );
    assert_eq!(body, Some(json!({"assignees":["ada"]})));
}

#[test]
fn failed_changes_restore_only_their_own_entry() {
    use editors::Kind::Labels;
    let mut extra = json!({"labels":{"nodes":[{"name":"bug"}]}});
    set_member(&mut extra, Labels, &json!({"name":"ui"}), true);
    set_member(&mut extra, Labels, &json!({"name":"bug"}), false);
    // Rolling back "ui" must not bring "bug" back.
    set_member(&mut extra, Labels, &json!({"name":"ui"}), false);
    assert_eq!(extra["labels"]["nodes"], json!([]));
}

#[test]
fn github_must_confirm_the_change() {
    use editors::Kind::{Assignees, Labels};
    assert!(applied(Labels, &json!([{"name":"Bug"}]), "bug", true));
    assert!(!applied(Labels, &json!([{"name":"Bug"}]), "bug", false));
    assert!(!applied(Assignees, &json!({"assignees":[]}), "ada", true));
}

#[test]
fn picker_lists_current_entries_first_and_filters() {
    use editors::Kind::Assignees;
    let current = json!([{"login":"Zoe"}]);
    let all = ["bob", "zoe", "Ada"].map(|login| json!({"login":login}));
    let names = |query: &str| {
        options(Assignees, &current, &all, query)
            .into_iter()
            .map(|(v, on)| (text(&v, "login").to_owned(), on))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(""),
        [
            ("Zoe".into(), true),
            ("Ada".into(), false),
            ("bob".into(), false)
        ]
    );
    assert_eq!(names("@ad"), [("Ada".into(), false)]);
}
