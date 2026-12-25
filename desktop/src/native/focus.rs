//! Keyboard access for dialogs, inline editors and searchable pickers.
use super::*;
use gpui::{Entity, ScrollHandle};
use textfield::TextField;

#[derive(Default)]
pub(super) struct State {
    trap: Option<FocusHandle>,
    pending: Option<FocusHandle>,
    pub search: Option<Entity<TextField>>,
    pub scroll: ScrollHandle,
    /// Comment edits by comment id. They outlive a closed editor or a failed save.
    pub drafts: HashMap<String, details::Draft>,
    pub reacting: Option<String>,
}

/// Makes a plain clickable row reachable with Tab.
pub(super) fn reachable<E: InteractiveElement>(el: E) -> E {
    el.tab_index(0).focus_visible(|s| {
        s.shadow(vec![gpui::BoxShadow {
            inset: false,
            color: rgb(FOCUS).into(),
            offset: Default::default(),
            blur_radius: px(0.),
            spread_radius: px(1.),
        }])
    })
}

pub(super) fn checkbox(accent: settings::Accent, on: bool) -> Div {
    row()
        .flex_none()
        .size(px(16.))
        .justify_center()
        .rounded(px(SMALL_RADIUS))
        .border_1()
        .border_color(rgb(if on { accent.light } else { DIM }))
        .bg(rgb(if on { accent.dark } else { BG }))
        .when(on, |el| el.child(icon("check", accent.light).size(px(11.))))
}

impl Board {
    pub(super) fn text_entry(
        &self,
        placeholder: &str,
        multiline: bool,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Entity<TextField> {
        let entity = cx.new(|cx| {
            let mut field = TextField::new(placeholder, multiline, cx).tab_stop();
            field.max_height = multiline.then_some(px(260.));
            field.min_height = 96.;
            field.set_text(text, cx);
            field
        });
        cx.observe(&entity, |_, _, cx| cx.notify()).detach();
        entity
    }

    /// Focuses a field that is first drawn in the next frame.
    pub(super) fn focus_soon(&mut self, field: &Entity<TextField>, cx: &mut Context<Self>) {
        self.edits.flow.pending = Some(field.read(cx).focus_handle().clone());
        cx.notify()
    }

    pub(super) fn apply_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let flow = &mut self.edits.flow;
        flow.trap.get_or_insert_with(|| cx.focus_handle());
        let Some(handle) = flow.pending.take() else {
            return false;
        };
        handle.focus(window, cx);
        true
    }

    fn traps_focus(&self) -> bool {
        matches!(self.panel.as_str(), "item-action" | "comment")
    }

    pub(super) fn trap_focus(&self, view: Div) -> Div {
        match &self.edits.flow.trap {
            Some(trap) if self.traps_focus() => view.track_focus(trap),
            _ => view,
        }
    }

    // Tab stops behind the dialog stay registered, so step over them.
    fn cycle_focus(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(trap) = self.edits.flow.trap.clone() else {
            return;
        };
        for _ in 0..1000 {
            if back {
                window.focus_prev(cx)
            } else {
                window.focus_next(cx)
            }
            if !trap.is_focused(window) && trap.contains_focused(window, cx) {
                return;
            }
        }
        trap.focus(window, cx)
    }

    fn picker_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.nav_key(key, cx) {
            if self.nav.borrow().list.is_some() {
                return;
            }
            let index = self.nav.borrow().index;
            if let Some(index) = index {
                self.edits.flow.scroll.scroll_to_item(index)
            }
        }
    }

    /// Handles keys for the views of this module; true when nothing else may react to them.
    pub(super) fn flow_key(
        &mut self,
        k: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.media.viewer.is_some() {
            return false;
        }
        let command = k.modifiers.control || k.modifiers.platform;
        if self.traps_focus() {
            if k.key == "tab" && !command {
                self.cycle_focus(k.modifiers.shift, window, cx);
                cx.stop_propagation();
                return true;
            }
            if self.panel == "item-action" {
                if self.item_action.picking() {
                    match k.key.as_str() {
                        "escape" => self.item_action.close_picker(),
                        key => self.picker_key(key, cx),
                    }
                    cx.notify();
                    cx.stop_propagation();
                    return true;
                }
                if k.key == "enter" && self.dispatch_ref_focused(window, cx) {
                    self.load_dispatch(cx);
                    cx.stop_propagation();
                }
                return k.key != "escape";
            }
            return k.key != "escape"
                && self.field_focused(window, cx).is_none()
                && !self.focus.as_ref().is_some_and(|f| f.is_focused(window));
        }
        if !self.panel.is_empty() {
            return false;
        }
        if self
            .edits
            .open
            .as_ref()
            .is_some_and(|e| matches!(e.kind, editors::Kind::Labels | editors::Kind::Assignees))
        {
            match k.key.as_str() {
                "escape" | "tab" => {
                    self.edits.open = None;
                    if let Some(root) = &self.focus {
                        root.focus(window, cx)
                    }
                    cx.notify();
                    cx.stop_propagation();
                }
                "up" | "down" | "enter" => {
                    self.picker_key(&k.key, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
            return true;
        }
        let Some(id) = self.focused_draft(window, cx) else {
            return false;
        };
        match k.key.as_str() {
            "escape" => {
                self.close_comment_edit(&id, cx);
                if let Some(root) = &self.focus {
                    root.focus(window, cx)
                }
            }
            "enter" if command => self.save_comment_edit(&id, cx),
            "tab" if !command && k.modifiers.shift => window.focus_prev(cx),
            "tab" if !command => window.focus_next(cx),
            _ => {
                if command {
                    let height = content_size(window).height;
                    let _ = self.palette_key(k, height, cx) || self.tab_key(k, cx);
                }
                return true;
            }
        }
        cx.stop_propagation();
        true
    }
}
