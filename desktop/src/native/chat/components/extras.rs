use super::*;
mod inputs;
pub(super) use inputs::*;

fn get(b: &Board, key: &str, default: &str) -> String {
    let s = &b.conversation().tools;
    if s.editing == key {
        s.input.clone()
    } else {
        s.values.get(key).cloned().unwrap_or_else(|| default.into())
    }
}
fn set(b: &mut Board, key: &str, v: String) {
    let s = &mut b.chat_mut().tools;
    if s.editing == key {
        s.input = v.clone()
    }
    s.values.insert(key.into(), v);
    #[cfg(windows)]
    b.refresh_card_style(key);
}
fn option(
    key: &str,
    suffix: &str,
    label_text: &str,
    value: String,
    active: bool,
    cx: &mut Context<Board>,
) -> impl IntoElement + use<> {
    let k = key.to_string();
    ghost()
        .id(element_id(&format!("{key}-{suffix}")))
        .max_w_full()
        .when(active, |e| e.bg(rgb(ACTIVE)))
        .child(label(label_text.to_string(), if active { FG } else { MUTED }, 12.).truncate())
        .on_click(cx.listener(move |b, _, _, cx| {
            set(b, &k, value.clone());
            cx.notify()
        }))
}
fn input(b: &Board, key: &str, default: &str, hint: &str, cx: &mut Context<Board>) -> Div {
    let value = get(b, key, default);
    let k = key.to_string();
    let active = b.conversation().tools.editing == k;
    let mut r = line().child(caption(hint.to_owned()));
    if active {
        r = r.child(div().flex_1().min_w_0().child(b.input(Field::CardValue)))
    }
    let name = if active {
        "Done"
    } else if value.is_empty() {
        "Edit"
    } else {
        &value
    };
    r.child(
        ghost()
            .id(element_id(key))
            .max_w_full()
            .child(label(name.to_owned(), FG, 12.).truncate())
            .on_click(cx.listener(move |b, _, _, cx| {
                let s = &mut b.chat_mut().tools;
                if !s.editing.is_empty() {
                    s.values
                        .insert(std::mem::take(&mut s.editing), std::mem::take(&mut s.input));
                }
                if !active {
                    s.editing = k.clone();
                    s.input = value.clone();
                    b.autofocus = Some(Field::CardValue)
                }
                cx.notify()
            })),
    )
}
#[derive(Deserialize)]
pub(super) struct MapCard {
    items: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    label: String,
    detail: String,
    #[serde(default)]
    links: Vec<usize>,
    path: Option<String>,
    line: Option<usize>,
}
impl MapCard {
    pub(super) fn valid(&self, code: bool) -> bool {
        valid_items(&self.items, |n| {
            named(&n.label)
                && named(&n.detail)
                && n.links.len() <= 16
                && n.links.iter().all(|i| *i < self.items.len())
                && if code {
                    n.path.as_ref().is_some_and(|p| {
                        named(p)
                            && p.split(['/', '\\'])
                                .all(|v| named(v) && !matches!(v, "." | "..") && !v.contains(':'))
                    }) && n.line.is_some_and(|l| l > 0)
                } else {
                    n.path.is_none()
                }
        })
    }
    pub(super) fn render(&self, b: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        let mut out = tile();
        let selected = get(b, key, "0");
        for (i, n) in self.items.iter().enumerate() {
            let k = format!("{key}-{i}");
            if let Some(path) = &n.path {
                let at = n.line.unwrap_or(1);
                let file = path.clone();
                let mut body = stack().child(caption(n.detail.clone()));
                let id = format!("{k}-source");
                let source = get(b, &id, "");
                body = body.child(
                    ghost()
                        .id(element_id(&id))
                        .child(label(format!("{path}:{at} ↗"), b.accent.light, 12.))
                        .on_click(cx.listener(move |b, _, _, cx| {
                            let t = b.conversation();
                            let result = t
                                .tree
                                .as_ref()
                                .map(|x| &x.path)
                                .or_else(|| t.project.as_ref().map(|x| &x.path))
                                .and_then(|root| {
                                    let root = root.canonicalize().ok()?;
                                    let p = root.join(&file).canonicalize().ok()?;
                                    if !p.starts_with(&root)
                                        || !p.is_file()
                                        || p.metadata().ok()?.len() > 2_000_000
                                    {
                                        return None;
                                    }
                                    let text = std::fs::read_to_string(p).ok()?;
                                    Some(
                                        text.lines()
                                            .enumerate()
                                            .skip(at.saturating_sub(4))
                                            .take(14)
                                            .map(|(i, l)| {
                                                format!(
                                                    "{} {:4}  {}",
                                                    if i + 1 == at { "›" } else { " " },
                                                    i + 1,
                                                    l.chars().take(200).collect::<String>()
                                                )
                                            })
                                            .collect::<Vec<_>>()
                                            .join("\n"),
                                    )
                                })
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "Source unavailable.".into());
                            set(b, &id, result);
                            cx.notify()
                        })),
                );
                if !source.is_empty() {
                    body = body.child(caption(source).font_family("Geist Mono"))
                }
                out = out.child(fold(k, line().child(title(n.label.clone())), body, b, cx));
            } else {
                let active = selected == i.to_string();
                let mut r =
                    line()
                        .flex_wrap()
                        .child(option(key, &k, &n.label, i.to_string(), active, cx));
                for (j, &to) in n.links.iter().enumerate() {
                    r = r.child(label("→", DIM, 12.)).child(option(
                        key,
                        &format!("{k}-{j}"),
                        &self.items[to].label,
                        to.to_string(),
                        selected == to.to_string(),
                        cx,
                    ))
                }
                out = out.child(r);
                if active {
                    out = out.child(caption(n.detail.clone()).pl(px(10.)))
                }
            }
        }
        out
    }
}
#[derive(Deserialize)]
pub(super) struct Grid {
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
}
#[test]
fn csv_quotes_delimiters_and_formula_prefixes() {
    assert_eq!(csv_cell("a,\"b\""), "\"a,\"\"b\"\"\"");
    assert_eq!(csv_cell(" =1+1"), "\"' =1+1\"");
}
fn csv_cell(v: &str) -> String {
    let prefix =
        if v.trim_start().starts_with(['=', '+', '-', '@']) || v.starts_with(['\t', '\r', '\n']) {
            "'"
        } else {
            ""
        };
    format!("\"{prefix}{}\"", v.replace('"', "\"\""))
}
impl Grid {
    pub(super) fn valid(&self) -> bool {
        (1..=8).contains(&self.columns.len())
            && self.columns.iter().all(|s| named(s))
            && self.rows.len() <= 64
            && self
                .rows
                .iter()
                .all(|r| r.len() == self.columns.len() && r.iter().all(scalar))
    }
    pub(super) fn render(&self, b: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        let filter = format!("{key}-filter");
        let q = get(b, &filter, "").to_lowercase();
        let mut rows: Vec<_> = self
            .rows
            .iter()
            .filter(|r| q.is_empty() || r.iter().any(|v| display(v).to_lowercase().contains(&q)))
            .collect();
        let sort = get(b, key, "");
        let mut header = line().flex_wrap().child(caption("Sort"));
        for (i, c) in self.columns.iter().enumerate() {
            let asc = sort == format!("+{i}");
            let desc = sort == format!("-{i}");
            if asc || desc {
                rows.sort_by(|a, b| {
                    let ord = match (a[i].as_f64(), b[i].as_f64()) {
                        (Some(a), Some(b)) => a.total_cmp(&b),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        _ => display(&a[i]).cmp(&display(&b[i])),
                    };
                    if asc { ord } else { ord.reverse() }
                })
            }
            let arrow = if asc {
                " ↑"
            } else if desc {
                " ↓"
            } else {
                ""
            };
            header = header.child(option(
                key,
                &i.to_string(),
                &format!("{c}{arrow}"),
                format!("{}{i}", if asc { "-" } else { "+" }),
                asc || desc,
                cx,
            ))
        }
        let data: Vec<Vec<String>> = rows
            .iter()
            .map(|r| r.iter().map(display).collect())
            .collect();
        let csv = std::iter::once(&self.columns)
            .chain(data.iter())
            .map(|r| r.iter().map(|s| csv_cell(s)).collect::<Vec<_>>().join(","))
            .collect::<Vec<_>>()
            .join("\r\n");
        tile()
            .child(input(b, &filter, "", "Filter", cx))
            .child(header)
            .child(interface::component_table(
                b,
                key,
                &self.columns,
                data.into_iter(),
                cx,
            ))
            .child(
                line().child(caption(format!("{} rows", rows.len()))).child(
                    button("Export CSV")
                        .id(element_id(&format!("{key}-csv")))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
                                return;
                            };
                            let pick = cx.prompt_for_new_path(&dir, Some("diffy.csv"));
                            let csv = csv.clone();
                            cx.spawn(async move |this, cx| {
                                if let Ok(Ok(Some(path))) = pick.await
                                    && std::fs::write(path, csv).is_err()
                                {
                                    let _ = this.update(cx, |b, cx| {
                                        b.error = Some("Could not export CSV.");
                                        cx.notify()
                                    });
                                }
                            })
                            .detach()
                        })),
                ),
            )
    }
}
#[derive(Deserialize)]
pub(super) struct Database {
    tables: Vec<DbTable>,
    #[serde(default)]
    relations: Vec<Relation>,
}
#[derive(Deserialize)]
struct DbTable {
    name: String,
    #[serde(flatten)]
    grid: Grid,
}
#[derive(Deserialize)]
struct Relation {
    from: usize,
    to: usize,
    label: String,
}
impl Database {
    pub(super) fn valid(&self) -> bool {
        (1..=8).contains(&self.tables.len())
            && self.tables.iter().all(|t| named(&t.name) && t.grid.valid())
            && self.relations.len() <= 32
            && self
                .relations
                .iter()
                .all(|r| named(&r.label) && r.from < self.tables.len() && r.to < self.tables.len())
    }
    pub(super) fn render(&self, b: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        let i = get(b, key, "0")
            .parse::<usize>()
            .unwrap_or(0)
            .min(self.tables.len() - 1);
        let mut out = stack();
        let mut tabs = line().flex_wrap();
        for (j, t) in self.tables.iter().enumerate() {
            tabs = tabs.child(option(
                key,
                &j.to_string(),
                &t.name,
                j.to_string(),
                i == j,
                cx,
            ))
        }
        for (j, r) in self.relations.iter().enumerate() {
            out = out.child(
                line()
                    .flex_wrap()
                    .child(option(
                        key,
                        &format!("from-{j}"),
                        &self.tables[r.from].name,
                        r.from.to_string(),
                        i == r.from,
                        cx,
                    ))
                    .child(caption(format!("── {} →", r.label)))
                    .child(option(
                        key,
                        &format!("to-{j}"),
                        &self.tables[r.to].name,
                        r.to.to_string(),
                        i == r.to,
                        cx,
                    )),
            )
        }
        out.child(tabs).child(
            self.tables[i]
                .grid
                .render(b, &format!("{key}-table-{i}"), cx),
        )
    }
}
