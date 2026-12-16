use super::*;

// Only start work once GPUI opens the tooltip. Reopens share the same in-flight query.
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

pub(super) enum Popup {
    Panel(Div),
    Command(String),
}
impl From<Div> for Popup {
    fn from(panel: Div) -> Self {
        Self::Panel(panel)
    }
}
fn command_width(
    button: Bounds<gpui::Pixels>,
    viewport: gpui::Size<gpui::Pixels>,
    measured: gpui::Pixels,
) -> gpui::Pixels {
    let space = button.left().max(viewport.width - button.right()) - px(24.);
    // The panel has 10px padding and a 1px border on either side.
    (measured + px(24.))
        .min(px(640.))
        .min(space.max(px(120.)))
        .min(viewport.width - px(16.))
}
impl Popup {
    fn panel(self, bounds: Bounds<gpui::Pixels>, window: &Window) -> Div {
        match self {
            Self::Panel(panel) => panel.max_w(px(420.)),
            Self::Command(command) => {
                let text = command.replace('\t', "    ");
                let font = gpui::font("Geist Mono");
                let width = text
                    .lines()
                    .map(|line| {
                        let run = gpui::TextRun {
                            len: line.len(),
                            font: font.clone(),
                            color: rgb(FG).into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        window
                            .text_system()
                            .shape_line(line.to_owned().into(), px(12.), &[run], None)
                            .width
                    })
                    .max()
                    .unwrap_or_default();
                let viewport = window.viewport_size();
                let outer = command_width(bounds, viewport, width);
                tooltip_panel()
                    .w(outer)
                    .max_h(viewport.height - px(16.))
                    .overflow_hidden()
                    .child(
                        label(text, FG, 12.)
                            .font_family("Geist Mono")
                            .line_height(px(18.))
                            .w(outer - px(22.))
                            .min_w_0()
                            .whitespace_normal(),
                    )
            }
        }
    }
}
pub(super) trait SideTip {
    fn side_tip<T: Into<Popup>>(
        self,
        key: impl Into<String>,
        board: &Board,
        cx: &mut Context<Board>,
        content: impl FnOnce() -> T,
    ) -> Self;
}
impl SideTip for gpui::Stateful<Div> {
    fn side_tip<T: Into<Popup>>(
        self,
        key: impl Into<String>,
        board: &Board,
        cx: &mut Context<Board>,
        content: impl FnOnce() -> T,
    ) -> Self {
        let key = key.into();
        let visible = board.active_tip.as_ref() == Some(&key);
        self.on_hover(cx.listener(move |b, inside: &bool, _, cx| b.hover_tip(&key, *inside, cx)))
            .when(visible, |el| {
                let content: Popup = content().into();
                el.child(
                    gpui::deferred(
                        gpui::canvas(
                            move |bounds, window, cx| {
                                let mut tip = content.panel(bounds, window).into_any_element();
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
                    .with_priority(5),
                )
            })
    }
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
    let x = if right + tip.width + edge <= viewport.width || left < edge {
        right
    } else {
        left
    };
    let y = button.center().y - tip.height / 2.;
    gpui::point(
        x.min(viewport.width - tip.width - edge).max(edge),
        y.min(viewport.height - tip.height - edge).max(edge),
    )
}
impl Board {
    pub(super) fn hover_tip(&mut self, key: &str, inside: bool, cx: &mut Context<Self>) {
        if !inside && !self.tip_hover.as_ref().is_some_and(|(k, _)| k == key) {
            return;
        }
        self.tip_hover = None;
        self.active_tip = None;
        if inside {
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(500));
            let task = cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |b, cx| {
                    b.active_tip = b.tip_hover.as_ref().map(|(key, _)| key.clone());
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
fn command_tooltip_fits_content_and_available_side() {
    let button = Bounds::new(gpui::point(px(100.), px(10.)), size(px(120.), px(18.)));
    let width =
        |viewport, measured| command_width(button, size(px(viewport), px(600.)), px(measured));
    assert_eq!(width(1000., 80.), px(104.));
    assert_eq!(width(1000., 900.), px(640.));
    assert_eq!(width(520., 900.), px(276.));
}
