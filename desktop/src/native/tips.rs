use super::*;

// Only start work once the hover delay opens the tooltip. Reopens share the same in-flight query.
pub(super) fn load_tip(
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
        row_id: &str,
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
            .side_view(format!("conflict-{row_id}"), self, cx, move |cx| {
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

type TipBuilder = std::rc::Rc<dyn Fn(&mut App) -> gpui::AnyView>;

pub(super) trait SideTip {
    fn side_view(
        self,
        key: String,
        board: &Board,
        cx: &mut Context<Board>,
        build: impl Fn(&mut App) -> gpui::AnyView + 'static,
    ) -> Self;
    fn side_tip(
        self,
        key: impl Into<String>,
        board: &Board,
        cx: &mut Context<Board>,
        content: impl FnOnce() -> Div,
    ) -> Self;
}
impl SideTip for gpui::Stateful<Div> {
    fn side_view(
        self,
        key: String,
        board: &Board,
        cx: &mut Context<Board>,
        build: impl Fn(&mut App) -> gpui::AnyView + 'static,
    ) -> Self {
        let view = board
            .active_tip
            .as_ref()
            .filter(|(active, _)| active == &key)
            .and_then(|(_, view)| view.clone());
        let build: TipBuilder = std::rc::Rc::new(build);
        self.on_hover(cx.listener(move |b, inside: &bool, _, cx| {
            b.set_tip_hover(&key, *inside, Some(build.clone()), cx)
        }))
        .when_some(view, |el, view| el.child(side_panel(div().child(view))))
    }
    fn side_tip(
        self,
        key: impl Into<String>,
        board: &Board,
        cx: &mut Context<Board>,
        content: impl FnOnce() -> Div,
    ) -> Self {
        let key = key.into();
        let visible = board
            .active_tip
            .as_ref()
            .is_some_and(|(active, _)| active == &key);
        self.on_hover(cx.listener(move |b, inside: &bool, _, cx| b.hover_tip(&key, *inside, cx)))
            .when(visible, |el| {
                el.child(side_panel(content().max_w(px(420.))))
            })
    }
}
fn side_panel(content: Div) -> impl IntoElement {
    gpui::deferred(
        gpui::canvas(
            move |bounds, window, cx| {
                let mut tip = motion::tooltip(content).into_any_element();
                let space = gpui::AvailableSpace::MaxContent;
                let extent = tip.layout_as_root(size(space, space), window, cx);
                let origin = tip_origin(bounds, extent, window.viewport_size());
                tip.prepaint_at(origin, window, cx);
                tip
            },
            |_, mut tip, window, cx| tip.paint(window, cx),
        )
        .absolute()
        .inset_0(),
    )
    .with_priority(5)
}
fn tip_origin(
    button: Bounds<gpui::Pixels>,
    tip: gpui::Size<gpui::Pixels>,
    viewport: gpui::Size<gpui::Pixels>,
) -> gpui::Point<gpui::Pixels> {
    let edge = px(8.);
    let gap = px(16.);
    let right = button.right() + gap;
    let left = button.left() - gap - tip.width;
    let x = if right + tip.width + edge <= viewport.width {
        right
    } else if left >= edge {
        left
    } else {
        // When neither side fits, keep the trigger clear vertically.
        let below = button.bottom() + gap;
        let above = button.top() - gap - tip.height;
        let y = if below + tip.height + edge <= viewport.height
            || above < edge && button.center().y < viewport.height / 2.
        {
            below
        } else {
            above
        };
        return gpui::point(
            (button.center().x - tip.width / 2.)
                .min(viewport.width - tip.width - edge)
                .max(edge),
            y.min(viewport.height - tip.height - edge).max(edge),
        );
    };
    let y = button.center().y - tip.height / 2.;
    gpui::point(
        x.min(viewport.width - tip.width - edge).max(edge),
        y.min(viewport.height - tip.height - edge).max(edge),
    )
}
impl Board {
    pub(super) fn hover_tip(&mut self, key: &str, inside: bool, cx: &mut Context<Self>) {
        self.set_tip_hover(key, inside, None, cx)
    }

    fn set_tip_hover(
        &mut self,
        key: &str,
        inside: bool,
        build: Option<TipBuilder>,
        cx: &mut Context<Self>,
    ) {
        if !inside && !self.tip_hover.as_ref().is_some_and(|(k, _)| k == key) {
            return;
        }
        if inside
            && let Some(index) = match key {
                "home" => Some(0),
                "chat" => Some(4),
                "notes" => Some(5),
                "actions" => Some(2),
                "docker" => Some(docker::PAGE),
                "settings" => Some(7),
                "profile" => Some(profile::PAGE),
                _ => None,
            }
        {
            self.pulse.lift = Some((index, std::time::Instant::now()));
        }
        self.tip_hover = None;
        self.active_tip = None;
        if inside && key.starts_with("chat-map-") {
            self.tip_hover = Some((key.to_owned(), gpui::Task::ready(())));
            self.active_tip = Some((key.to_owned(), None));
        } else if inside {
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(
                    if key.starts_with("peek-") { 400 } else { 500 },
                ));
            let task = cx.spawn(async move |this, cx| {
                timer.await;
                let view = build.map(|build| cx.update(|cx| build(cx)));
                let _ = this.update(cx, |b, cx| {
                    b.active_tip = b.tip_hover.as_ref().map(|(key, _)| (key.clone(), view));
                    cx.notify()
                });
            });
            self.tip_hover = Some((key.to_owned(), task));
        }
        cx.notify();
    }
}
#[test]
fn button_tips_center_and_flip_at_window_edges() {
    let viewport = size(px(600.), px(400.));
    let pos = |x, y, h| {
        tip_origin(
            Bounds::new(gpui::point(px(x), px(y)), size(px(32.), px(32.))),
            size(px(100.), px(h)),
            viewport,
        )
    };
    assert_eq!(pos(12., 60., 30.), gpui::point(px(60.), px(61.)));
    assert_eq!(pos(550., 350., 150.), gpui::point(px(434.), px(242.)));
}

#[test]
fn wide_tips_clear_the_trigger_in_narrow_windows() {
    let viewport = size(px(400.), px(500.));
    for y in [20., 440.] {
        let button = Bounds::new(gpui::point(px(240.), px(y)), size(px(20.), px(20.)));
        let tip = size(px(332.), px(180.));
        let origin = tip_origin(button, tip, viewport);
        assert!(origin.y >= button.bottom() || origin.y + tip.height <= button.top());
        assert!(origin.x >= px(8.) && origin.x + tip.width <= viewport.width - px(8.));
    }
}
