//! The window's independently animated areas.
//!
//! An animation redraws the view it runs in and that view's parents. With everything drawn
//! by `Board`, a blinking mascot would build the whole page again.
use super::*;
use gpui::{Entity, StyleRefinement, WeakEntity};

#[derive(Clone, Copy)]
enum Kind {
    Strip,
    /// Other systems show it in the sidebar.
    #[cfg(windows)]
    Mascot,
    Sidebar,
    Overlay,
    /// The page, or one side of a split.
    Page(usize),
}

pub(super) struct Part {
    board: WeakEntity<Board>,
    kind: Kind,
}

impl Render for Part {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = self.kind;
        self.board
            .update(cx, |b, cx| match kind {
                Kind::Strip => b.tab_strip(window, cx).unwrap_or_else(div),
                #[cfg(windows)]
                Kind::Mascot => b.mascot(window, cx),
                Kind::Sidebar => b.sidebar(window, cx),
                Kind::Overlay => b.overlays(window, cx),
                Kind::Page(slot) => b.pane(slot, window, cx),
            })
            .unwrap_or_else(|_| div())
    }
}

#[derive(Clone)]
pub(super) struct Parts {
    pub(super) strip: Entity<Part>,
    #[cfg(windows)]
    pub(super) mascot: Entity<Part>,
    pub(super) sidebar: Entity<Part>,
    pub(super) overlay: Entity<Part>,
    pages: [Entity<Part>; 2],
    backdrops: [Entity<ambient::Backdrop>; 2],
}

impl Parts {
    fn new(cx: &mut Context<Board>) -> Self {
        let board = cx.entity();
        let mut part = |kind| {
            cx.new(|cx| {
                // Everything a part shows is board state.
                cx.observe(&board, |_, _, cx| cx.notify()).detach();
                Part {
                    board: board.downgrade(),
                    kind,
                }
            })
        };
        Self {
            strip: part(Kind::Strip),
            #[cfg(windows)]
            mascot: part(Kind::Mascot),
            sidebar: part(Kind::Sidebar),
            overlay: part(Kind::Overlay),
            pages: [part(Kind::Page(0)), part(Kind::Page(1))],
            backdrops: [
                cx.new(|_| Default::default()),
                cx.new(|_| Default::default()),
            ],
        }
    }

    pub(super) fn redraw_chat(&self, cx: &mut App) {
        self.pages[0].update(cx, |_, cx| cx.notify());
    }

    #[cfg(test)]
    pub(super) fn animate(&self, page: bool, cx: &mut App) {
        let part = if page { &self.pages[0] } else { &self.sidebar };
        part.update(cx, |_, cx| cx.notify())
    }
}

impl Board {
    pub(super) fn parts(&mut self, cx: &mut Context<Self>) -> Parts {
        self.parts.get_or_insert_with(|| Parts::new(cx)).clone()
    }

    /// The frame of a page. A reused page keeps the pixels and handlers of its last frame, so
    /// `reuse` has to be false while other code expects the page to be built on every frame.
    pub(super) fn page_view(&mut self, slot: usize, reuse: bool, cx: &mut Context<Self>) -> Div {
        let parts = self.parts(cx);
        let page = self.tabs.current();
        let id = page.map_or(self.tab, |t| t.id + 7);
        let look = ambient::Look {
            wide: self.tabs.factory_open()
                || self.tabs.review_item().is_some()
                || self.tabs.changes_id().is_some(),
            accent: self.accent,
            white: is_white(),
            page: self.tabs.rendering.is_none().then_some(id),
        };
        let backdrop = parts.backdrops[slot].clone();
        let changed = backdrop.update(cx, |b, _| b.set(look)) || fading();
        let full = StyleRefinement::default().size_full();
        let layer = || div().absolute().inset_0();
        let view = parts.pages[slot].clone();
        self.page_frame()
            .child(if changed {
                layer().child(backdrop)
            } else {
                layer().child(backdrop.cached(full.clone()))
            })
            .child(if reuse {
                layer().child(view.cached(full))
            } else {
                layer().child(view)
            })
            .child(ambient::page_corners())
    }

    fn pane(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if slot == 0 {
            // Only the page registers rows and previews, so both follow its frames.
            self.media.next_frame();
            self.rows.get_mut().clear();
        }
        let mut width = content_width(window) - self.visible_chat_width(window);
        if let Some(pair) = self.tabs.split() {
            width = (width - 8.) / 2.;
            let id = pair.into_iter().nth(slot);
            if id.is_some() && self.tabs.current().map(|p| p.id) != id {
                self.tabs.rendering = id;
                self.sync_note(window, cx);
            }
        }
        let scale = window.scale_factor().to_bits();
        lazy::layout((width.to_bits(), scale, self.compact));
        let page = self.page_content(width, window, cx);
        self.tabs.rendering = None;
        page
    }
}
