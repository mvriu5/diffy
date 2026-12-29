//! A real text field for GPUI: caret, mouse and keyboard selection, clipboard, IME,
//! and for multi-line fields wrapping plus a handle to drag the height.
use super::notes::images::{Images, Placement};
use super::notes::live::{self, Offsets};
use super::ui::{
    BG, CARD_RADIUS, CONTROL_LINE, DIM, FG, FOCUS, INPUT_HEIGHT, fading, is_white, rgb,
};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, GlobalElementId, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine, actions,
    div, fill, point, prelude::*, px, relative, rgba, size,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

actions!(
    text_field,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Newline,
        Paste,
        Cut,
        Copy,
    ]
);

pub fn bind_keys(cx: &mut App) {
    let ctx = Some("TextField");
    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("up", Up, Some("TextField && multiline")),
        KeyBinding::new("down", Down, Some("TextField && multiline")),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("shift-up", SelectUp, Some("TextField && multiline")),
        KeyBinding::new("shift-down", SelectDown, Some("TextField && multiline")),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("shift-home", SelectHome, ctx),
        KeyBinding::new("shift-end", SelectEnd, ctx),
        KeyBinding::new("enter", Newline, Some("TextField && multiline")),
        KeyBinding::new("shift-enter", Newline, Some("TextField && multiline")),
    ];
    for (a, v, c, x) in [
        ("ctrl-a", "ctrl-v", "ctrl-c", "ctrl-x"),
        ("cmd-a", "cmd-v", "cmd-c", "cmd-x"),
    ] {
        bindings.push(KeyBinding::new(a, SelectAll, ctx));
        bindings.push(KeyBinding::new(v, Paste, ctx));
        bindings.push(KeyBinding::new(c, Copy, ctx));
        bindings.push(KeyBinding::new(x, Cut, ctx));
    }
    cx.bind_keys(bindings);
}

const SELECTION: u32 = 0x4493f84d;
const MIN_AREA: f32 = 72.;

pub struct TextField {
    focus: FocusHandle,
    pub(super) chat_prompt: bool,
    blink: Option<gpui::Task<()>>,
    caret_hidden: bool,
    content: String,
    dictated: Vec<(Range<usize>, Instant)>,
    pub(super) meter: Option<([f32; 5], u32)>,
    placeholder: SharedString,
    multiline: bool,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    /// Painted layout.
    layout: Lines,
    shaped: Rc<RefCell<Vec<Shaped>>>,
    line_height: Pixels,
    bounds: Option<Bounds<Pixels>>,
    scroll_x: Pixels,
    pub max_height: Option<Pixels>,
    vertical: gpui::ScrollHandle,
    last_cursor: usize,
    selecting: bool,
    pressed_link: Option<String>,
    hovering_link: bool,
    /// Height the user dragged a multi-line field to.
    pub height: Option<Pixels>,
    resizing: Option<(Pixels, Pixels)>,
    pub disabled: bool,
    /// Smallest height of a multi-line field before the user drags it.
    pub min_height: f32,
    /// No box of its own: the caller draws the frame.
    pub plain: bool,
    pub markdown: bool,
    pub(super) images: Images,
    pub(super) image_error: Option<&'static str>,
    image_drag: Option<(Placement, Pixels)>,
    offsets: Rc<Offsets>,
    pub(super) popup_bounds: Option<Bounds<Pixels>>,
}

impl TextField {
    pub fn new(placeholder: &str, multiline: bool, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            chat_prompt: false,
            blink: None,
            caret_hidden: false,
            content: String::new(),
            placeholder: placeholder.to_owned().into(),
            multiline,
            selected: 0..0,
            reversed: false,
            marked: None,
            layout: Default::default(),
            shaped: Default::default(),
            line_height: px(20.),
            bounds: None,
            scroll_x: px(0.),
            max_height: None,
            vertical: Default::default(),
            last_cursor: 0,
            selecting: false,
            pressed_link: None,
            hovering_link: false,
            height: None,
            resizing: None,
            disabled: false,
            min_height: MIN_AREA,
            plain: false,
            markdown: false,
            images: Images::default(),
            image_error: None,
            image_drag: None,
            dictated: Vec::new(),
            meter: None,
            offsets: Default::default(),
            popup_bounds: None,
        }
    }
    /// Lets Tab reach the field, for dialogs that cycle the focus.
    pub fn tab_stop(mut self) -> Self {
        self.focus = self.focus.tab_stop(true);
        self
    }
    pub fn text(&self) -> &str {
        &self.content
    }
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = if self.multiline {
            text.to_owned()
        } else {
            text.replace(['\r', '\n'], " ")
        };
        if text != self.content {
            self.reset_blink();
            self.dictated.clear();
            self.content = text;
            self.vertical.set_offset(point(px(0.), px(0.)));
            self.last_cursor = self.content.len();
            self.selected = self.content.len()..self.content.len();
            self.reversed = false;
            self.marked = None;
            cx.notify()
        }
    }

    #[cfg(windows)]
    pub(super) fn set_meter(&mut self, meter: Option<([f32; 5], u32)>, cx: &mut Context<Self>) {
        if self.meter.is_some() != meter.is_some() {
            self.last_cursor = usize::MAX;
            self.reset_blink();
        }
        self.meter = meter;
        cx.notify();
    }

    #[cfg(windows)]
    pub(super) fn set_dictated(&mut self, text: &str, animate: bool, cx: &mut Context<Self>) {
        if !animate || self.content == text {
            self.set_text(text, cx);
            self.last_cursor = usize::MAX;
            return;
        }
        let now = Instant::now();
        let mut words = std::mem::take(&mut self.dictated);
        let shared = text
            .bytes()
            .zip(self.content.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        words.retain(|(range, start)| {
            range.end <= shared && now.saturating_duration_since(*start).as_millis() < 200
        });
        let mut offset = 0;
        let mut delay = 0;
        for token in text.split_inclusive(char::is_whitespace) {
            let end = offset + token.trim_end().len();
            if end > shared && end > offset {
                words.push((offset..end, now + std::time::Duration::from_millis(delay)));
                delay = (delay + 12).min(48);
            }
            offset += token.len();
        }
        self.set_text(text, cx);
        self.dictated = words;
        self.last_cursor = usize::MAX;
    }

    pub(super) fn insertion_point(&self) -> Option<usize> {
        (self.selected.is_empty() && self.marked.is_none()).then(|| self.cursor())
    }
    pub(super) fn at_prompt_edge(&self, down: bool) -> bool {
        let Some(cursor) = self.insertion_point() else {
            return false;
        };
        let edge = if down { self.content.len() } else { 0 };
        cursor == edge
            || self
                .position(cursor)
                .zip(self.position(edge))
                .is_some_and(|(here, end)| here.y == end.y)
    }
    pub(super) fn selection(&self) -> Option<Range<usize>> {
        (!self.selected.is_empty()
            && self.marked.is_none()
            && !self.selecting
            && !self.offsets.images.iter().any(|img| {
                img.range.start < self.selected.end && img.range.end > self.selected.start
            }))
        .then(|| self.selected.clone())
    }
    pub(super) fn format_selection(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(range) = self.selection() else {
            return;
        };
        let (replace, text, select) = live::format_selection(&self.content, range, action);
        self.complete(replace, &text, window, cx);
        self.selected = select;
        self.reversed = false;
        cx.notify();
    }
    pub(super) fn complete(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = range;
        self.replace_text_in_range(None, text, window, cx);
    }
    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }
    fn prev(&self, offset: usize) -> usize {
        if let Some(img) = self
            .offsets
            .images
            .iter()
            .find(|img| img.range.end == offset)
        {
            return img.range.start;
        }
        self.content[..offset]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn next(&self, offset: usize) -> usize {
        if let Some(img) = self
            .offsets
            .images
            .iter()
            .find(|img| img.range.start == offset)
        {
            return img.range.end;
        }
        self.content[offset..]
            .chars()
            .next()
            .map_or(self.content.len(), |c| offset + c.len_utf8())
    }
    fn reset_blink(&mut self) {
        self.blink = None;
        self.caret_hidden = false;
    }
    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.reset_blink();
        self.selected = offset..offset;
        self.reversed = false;
        cx.notify()
    }
    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset
        } else {
            self.selected.end = offset
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        cx.notify()
    }
    fn word_at(&self, offset: usize) -> Range<usize> {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let start = self.content[..offset]
            .char_indices()
            .rev()
            .take_while(|(_, c)| word(*c))
            .last()
            .map_or(offset, |(i, _)| i);
        let end = self.content[offset..]
            .char_indices()
            .find(|(_, c)| !word(*c))
            .map_or(self.content.len(), |(i, _)| offset + i);
        start..end
    }
    fn line_bounds(&self, offset: usize) -> Range<usize> {
        let start = self.content[..offset].rfind('\n').map_or(0, |i| i + 1);
        let end = self.content[offset..]
            .find('\n')
            .map_or(self.content.len(), |i| offset + i);
        start..end
    }

    /// Position of a byte offset inside the element (top-left of the caret).
    fn position(&self, offset: usize) -> Option<Point<Pixels>> {
        let offset = self.offsets.display(offset);
        let (start, line, top) = self
            .layout
            .iter()
            .rev()
            .find(|(start, _, _)| *start <= offset)?;
        let p = line.position_for_index(offset - start, self.line_height)?;
        Some(point(p.x - self.scroll_x, p.y + *top))
    }
    fn link_at(&self, position: Point<Pixels>) -> Option<&str> {
        let bounds = self.bounds?;
        if self.offsets.links.is_empty() || !bounds.contains(&position) {
            return None;
        }
        let mut local = position - bounds.origin;
        local.x += self.scroll_x;
        let (start, line, top) = self.layout.iter().rev().find(|(_, _, y)| *y <= local.y)?;
        local.y -= *top;
        let index = line.index_for_position(local, self.line_height).ok()?;
        self.offsets.link_at(start + index)
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        let Some(bounds) = self.bounds else { return 0 };
        if self.content.is_empty() {
            return 0;
        }
        let local = point(
            position.x - bounds.left() + self.scroll_x,
            position.y - bounds.top(),
        );
        for img in &self.offsets.images {
            if local.y >= img.bounds.top() - px(4.) && local.y < img.bounds.bottom() + px(4.) {
                return if local.x < img.bounds.size.width * 0.5 {
                    img.range.start
                } else {
                    img.range.end
                };
            }
        }
        if local.y < px(0.) {
            return 0;
        }
        for (start, line, top) in self.layout.iter() {
            let height = line.size(self.line_height).height.max(self.line_height);
            if local.y < *top + height {
                let p = point(local.x.max(px(0.)), local.y - *top);
                let display = start
                    + match line.closest_index_for_position(p, self.line_height) {
                        Ok(i) | Err(i) => i,
                    };
                let end = self.selecting && display > self.offsets.display(self.selected.start);
                return self.offsets.source(display, end).min(self.content.len());
            }
        }
        self.content.len()
    }
    fn vertical(&self, offset: usize, down: bool) -> usize {
        let Some(p) = self.position(offset) else {
            return offset;
        };
        let Some(bounds) = self.bounds else {
            return offset;
        };
        let y = if down
            && let Some(img) = self
                .offsets
                .images
                .iter()
                .find(|i| i.range.contains(&offset) || offset == i.range.end)
        {
            img.bounds.bottom() + px(5.)
        } else {
            p.y + self.line_height * if down { 1.5 } else { -0.5 }
        };
        if y < px(0.) {
            return 0;
        }
        self.index_at(point(
            bounds.left() + p.x - self.scroll_x + self.scroll_x,
            bounds.top() + y,
        ))
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.prev(self.cursor()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }
    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.next(self.cursor()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }
    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected.is_empty() {
            self.prev(self.cursor())
        } else {
            self.selected.start
        };
        self.move_to(to, cx)
    }
    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected.is_empty() {
            self.next(self.cursor())
        } else {
            self.selected.end
        };
        self.move_to(to, cx)
    }
    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let to = self.vertical(self.cursor(), false);
        self.move_to(to, cx)
    }
    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let to = self.vertical(self.cursor(), true);
        self.move_to(to, cx)
    }
    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.prev(self.cursor()), cx)
    }
    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next(self.cursor()), cx)
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.vertical(self.cursor(), false), cx)
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.vertical(self.cursor(), true), cx)
    }
    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = 0..self.content.len();
        self.reversed = false;
        cx.notify()
    }
    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_bounds(self.cursor()).start, cx)
    }
    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_bounds(self.cursor()).end, cx)
    }
    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_bounds(self.cursor()).start, cx)
    }
    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_bounds(self.cursor()).end, cx)
    }
    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx)
    }
    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        if self.markdown
            && !self.disabled
            && let Some(result) = self.images.clipboard(&item)
        {
            match result {
                Ok(token) => self.replace_text_in_range(None, &format!("{token}\n"), window, cx),
                Err(message) => {
                    self.image_error = Some(message);
                    cx.notify();
                }
            }
            return;
        }
        if let Some(text) = item.text() {
            let text = text.replace("\r\n", "\n");
            let text = if self.markdown {
                self.images.compact(&text)
            } else {
                text
            };
            let text = if self.plain && self.multiline && !self.markdown {
                crate::chat::flow::code(&text).unwrap_or(text)
            } else if self.multiline {
                text
            } else {
                text.replace('\n', " ")
            };
            self.replace_text_in_range(None, &text, window, cx)
        }
    }
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.images.expand(&self.content[self.selected.clone()]),
            ))
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.images.expand(&self.content[self.selected.clone()]),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }
    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.pressed_link = None;
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        if let Some(bounds) = self.bounds {
            let local = e.position - bounds.origin;
            if let Some(img) = self
                .offsets
                .images
                .iter()
                .find(|i| i.bounds.contains(&local))
            {
                self.selecting = false;
                if img.handle().contains(&local) {
                    self.image_drag = Some((img.clone(), e.position.x));
                } else {
                    self.selected = img.range.clone();
                    self.reversed = false;
                }
                cx.notify();
                return;
            }
        }
        let at = self.index_at(e.position);
        match e.click_count {
            2 => {
                self.selected = self.word_at(at);
                self.reversed = false;
                cx.notify()
            }
            n if n >= 3 => {
                self.selected = if self.multiline {
                    self.line_bounds(at)
                } else {
                    0..self.content.len()
                };
                self.reversed = false;
                cx.notify()
            }
            _ => {
                self.selecting = true;
                if e.modifiers.shift {
                    self.select_to(at, cx)
                } else {
                    if e.click_count == 1 {
                        self.pressed_link = self.link_at(e.position).map(str::to_owned);
                    }
                    self.move_to(at, cx)
                }
            }
        }
    }

    fn utf16_to(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for c in self.content.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += c.len_utf16();
            utf8 += c.len_utf8();
        }
        utf8
    }
    fn to_utf16(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())]
            .chars()
            .map(char::len_utf16)
            .sum()
    }
    fn range_from16(&self, r: &Range<usize>) -> Range<usize> {
        self.utf16_to(r.start)..self.utf16_to(r.end)
    }
    fn range_to16(&self, r: &Range<usize>) -> Range<usize> {
        self.to_utf16(r.start)..self.to_utf16(r.end)
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.range_from16(&range);
        actual.replace(self.range_to16(&r));
        Some(self.content[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to16(&self.selected),
            reversed: self.reversed,
        })
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = self.range_from16(&range);
        self.reversed = false;
        cx.notify()
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify()
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let text = if self.multiline {
            text.replace('\r', "")
        } else {
            text.replace(['\r', '\n'], " ")
        };
        let r = range
            .as_ref()
            .map(|r| self.range_from16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.dictated.clear();
        self.image_error = None;
        let caret = if self.markdown {
            let (updated, caret) = self.images.edit(&self.content, r, &text);
            self.content = updated;
            caret
        } else {
            let caret = r.start + text.len();
            self.content.replace_range(r, &text);
            caret
        };
        self.reset_blink();
        self.selected = caret..caret;
        self.reversed = false;
        self.marked = None;
        cx.notify()
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        new_selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let r = range
            .as_ref()
            .map(|r| self.range_from16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.dictated.clear();
        self.content = format!(
            "{}{}{}",
            &self.content[..r.start],
            text,
            &self.content[r.end..]
        );
        self.marked = (!text.is_empty()).then(|| r.start..r.start + text.len());
        let start16 = self.to_utf16(r.start);
        let len16 = text.encode_utf16().count();
        self.selected = new_selected
            .map(|s| self.range_from16(&(start16 + s.start.min(len16)..start16 + s.end.min(len16))))
            .unwrap_or(r.start + text.len()..r.start + text.len());
        self.reversed = false;
        cx.notify()
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.range_from16(&range);
        let a = self.position(r.start)?;
        let b = self.position(r.end).unwrap_or(a);
        Some(Bounds::from_corners(
            bounds.origin + a,
            bounds.origin + point(b.x, b.y + self.line_height),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.to_utf16(self.index_at(p)))
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        if self.chat_prompt {
            if self.meter.is_some()
                || !focused
                || !self.selected.is_empty()
                || self.marked.is_some()
            {
                self.reset_blink();
            } else if self.blink.is_none() {
                let timer = cx
                    .background_executor()
                    .timer(std::time::Duration::from_millis(530));
                self.blink = Some(cx.spawn_in(window, async move |this, cx| {
                    timer.await;
                    let _ = this.update_in(cx, |field, window, cx| {
                        field.blink = None;
                        field.caret_hidden = field.focus.is_focused(window) && !field.caret_hidden;
                        cx.notify();
                    });
                }));
            }
        }
        let multiline = self.multiline;
        let me = cx.entity();
        div()
            .key_context(if multiline {
                "TextField multiline"
            } else {
                "TextField"
            })
            .track_focus(&self.focus)
            .relative()
            .w_full()
            .when(!self.plain, |el| {
                el.px(px(10.))
                    .py(px(7.)).when(!multiline,|el|el.h(px(INPUT_HEIGHT)))
                    .bg(rgb(BG))
                    .border_1()
                    .border_color(rgb(CONTROL_LINE))
                    .rounded(px(CARD_RADIUS))
                    .hover(|s| s.border_color(rgb(DIM)))
                    .when(focused,|el|{use gpui::AnimationExt;el.child(div().absolute().inset_0().rounded(px(CARD_RADIUS)).border_1().border_color(rgb(FOCUS)).with_animation("focus-in",gpui::Animation::new(std::time::Duration::from_millis(180)),|el,t|el.opacity(t)))})
            })
            .cursor(if self.hovering_link && !self.selecting {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            })
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .child(
                div()
                    .w_full()
                    .when(multiline, |el| {
                        el.min_h(self.height.unwrap_or(px(self.min_height)))
                    })
                    .id("text-content")
                    .when_some(self.max_height, |el, max| el.max_h(max).overflow_y_scroll().track_scroll(&self.vertical))
                    .child(FieldText { input: me }),
            )
            .when(multiline && !self.plain, |el| {
                el.child(
                    div()
                        .id("resize")
                        .absolute()
                        .right(px(2.))
                        .bottom(px(2.))
                        .size(px(12.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::ResizeUpDown)
                        .child(
                            gpui::svg()
                                .size(px(10.))
                                .text_color(rgb(DIM))
                                .data(
                                    br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10" stroke="black" stroke-width="1.2" stroke-linecap="round"><path d="M9 3 3 9M9 6 6 9"/></svg>"#
                                        .as_slice(),
                                ),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|f, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let current = f
                                    .bounds
                                    .map_or(px(f.min_height), |b| b.size.height)
                                    .max(f.height.unwrap_or(px(f.min_height)));
                                f.resizing = Some((e.position.y, current));
                            }),
                        ),
                )
            })
    }
}

struct FieldText {
    input: Entity<TextField>,
}

struct Prepaint {
    offsets: Rc<Offsets>,
    lines: Lines,
    selection: Vec<PaintQuad>,
    caret: Option<PaintQuad>,
    meter: Option<Point<Pixels>>,
}

/// (byte offset of the paragraph, its wrapped line, top in the element)
type Lines = Rc<Vec<(usize, Rc<WrappedLine>, Pixels)>>;

#[derive(Clone, PartialEq)]
struct ShapeKey {
    text: String,
    placeholder: bool,
    width: Option<Pixels>,
    marked: Option<Range<usize>>,
    caret: Option<usize>,
    style: gpui::TextStyle,
    rem: Pixels,
    white: bool,
}

struct Paragraph {
    text: SharedString,
    runs: Vec<TextRun>,
    size: Pixels,
    line: Rc<WrappedLine>,
}

/// A shaped text. GPUI forgets every line that a frame did not ask for, so the
/// paragraphs are kept here: an edit then only shapes the one it touched.
struct Shaped {
    key: ShapeKey,
    paragraphs: Vec<Paragraph>,
    lines: Lines,
    height: Pixels,
    offsets: Rc<Offsets>,
}

#[allow(clippy::too_many_arguments)]
fn shape(
    cache: &RefCell<Vec<Shaped>>,
    style: &gpui::TextStyle,
    text: &str,
    placeholder: bool,
    width: Option<Pixels>,
    window: &mut Window,
    marked: Option<Range<usize>>,
    markdown_caret: Option<usize>,
    chat_prompt: bool,
    images: &Images,
    dictated: &[(Range<usize>, Instant)],
) -> (Lines, Pixels, Rc<Offsets>) {
    let mut cache = cache.borrow_mut();
    let rem = window.rem_size();
    // Colors and words that still fade in change without a new key.
    let dictating = dictated
        .iter()
        .any(|(_, start)| start.elapsed().as_millis() < 200);
    let settled = !dictating && !fading();
    if settled
        && let Some(at) = cache.iter().position(|s| {
            let k = &s.key;
            k.text == text
                && k.placeholder == placeholder
                && k.width == width
                && k.marked == marked
                && k.caret == markdown_caret
                && k.white == is_white()
                && k.rem == rem
                && k.style == *style
        })
    {
        let s = &cache[at];
        return (s.lines.clone(), s.height, s.offsets.clone());
    }
    let key = ShapeKey {
        text: text.to_owned(),
        placeholder,
        width,
        marked: marked.clone(),
        caret: markdown_caret,
        style: style.clone(),
        rem,
        white: is_white(),
    };
    let old = cache
        .iter()
        .position(|s| s.key.width == width)
        .map(|at| cache.remove(at).paragraphs)
        .unwrap_or_default();
    let font_size = style.font_size.to_pixels(rem);
    let line_height = style.line_height_in_pixels(rem);
    let color = if placeholder {
        rgb(DIM).into()
    } else {
        style.color
    };
    let run = |len: usize| TextRun {
        len,
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut out = vec![];
    let mut paragraphs = vec![];
    let mut top = px(0.);
    let mut start = 0;
    let markdown = markdown_caret.is_some();
    let mut projection = if placeholder || marked.is_some() {
        None
    } else if markdown {
        Some(live::project_editor(
            text,
            markdown_caret,
            Some(images),
            width,
        ))
    } else {
        (chat_prompt && !dictating).then(|| live::project_prompt(text))
    };
    let mut offsets = projection.as_mut().map(|p| std::mem::take(&mut p.offsets));
    let mut picture_index = 0;
    let (text, runs) = if let Some(view) = &projection {
        (view.text.as_str(), view.runs.as_slice())
    } else {
        (text, &[][..])
    };
    let mut spans = runs.iter().peekable();
    let count = text.split('\n').count();
    for (i, para) in text.split('\n').enumerate() {
        let mut runs = vec![];
        let mut heading = 0;
        match marked.clone() {
            Some(m) if m.start >= start && m.end <= start + para.len() => {
                runs.push(run(m.start - start));
                runs.push(TextRun {
                    underline: Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run(m.end - m.start)
                });
                runs.push(run(start + para.len() - m.end));
            }
            _ if projection.is_some() => {
                let mut at = start;
                let end = start + para.len();
                while let Some((range, style)) = spans.peek() {
                    if range.start >= end {
                        break;
                    }
                    if range.end > at {
                        let from = range.start.max(at);
                        runs.push(run(from - at));
                        at = end.min(range.end);
                        let mut part = run(at - from);
                        heading = heading.max(style.heading);
                        style.apply(&mut part);
                        runs.push(part);
                    }
                    if range.end > end {
                        break;
                    }
                    spans.next();
                }
                runs.push(run(end - at));
            }
            _ if !dictated.is_empty() => {
                let mut at = start;
                let now = Instant::now();
                for (range, begin) in dictated {
                    if range.start < start || range.end > start + para.len() {
                        continue;
                    }
                    let t = now.saturating_duration_since(*begin).as_secs_f32() / 0.20;
                    if t < 1. {
                        window.request_animation_frame();
                        runs.push(run(range.start - at));
                        let mut word = run(range.len());
                        word.color.a *= 1. - (1. - t).powi(3);
                        runs.push(word);
                        at = range.end;
                    }
                }
                runs.push(run(start + para.len() - at));
            }
            _ => runs.push(run(para.len())),
        }
        let runs: Vec<_> = runs.into_iter().filter(|r| r.len > 0).collect();
        let font_size = match heading {
            0 => font_size,
            1 => px(23.),
            2 => px(20.),
            _ => px(18.),
        };
        // Lines before an edit keep their index, lines after it their distance to the end.
        let same = [Some(i), (old.len() + i).checked_sub(count)]
            .into_iter()
            .flatten()
            .filter_map(|i| old.get(i))
            .find(|p| p.text == para && p.size == font_size && p.runs == runs);
        let (text, line) = match same {
            Some(p) => (p.text.clone(), p.line.clone()),
            None => {
                let text = SharedString::from(para.to_owned());
                let line = window
                    .text_system()
                    .shape_text(text.clone(), font_size, &runs, width, None)
                    .ok()
                    .and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)))
                    .unwrap_or_default();
                (text, Rc::new(line))
            }
        };
        paragraphs.push(Paragraph {
            text,
            runs,
            size: font_size,
            line: line.clone(),
        });
        let height = line.size(line_height).height.max(line_height);
        out.push((start, line, top));
        if let Some(offsets) = offsets.as_mut()
            && let Some(img) = offsets.images.get(picture_index)
            && offsets.display(img.range.start) == start
        {
            let img = &mut offsets.images[picture_index];
            img.bounds.origin.y += top;
            top += (img.bounds.size.height + px(8.)).max(height);
            picture_index += 1;
        } else {
            top += height;
        }
        start += para.len() + 1;
    }
    let lines = Rc::new(out);
    let height = top.max(line_height);
    let offsets = Rc::new(offsets.unwrap_or_default());
    // Layout can ask for a second width before the final one.
    cache.truncate(1);
    cache.insert(
        0,
        Shaped {
            key,
            paragraphs,
            lines: lines.clone(),
            height,
            offsets: offsets.clone(),
        },
    );
    (lines, height, offsets)
}

const METER_BAR: f32 = 3.5;
const METER_STEP: f32 = METER_BAR + 2.;
const METER_WIDTH: f32 = 4. * METER_STEP + METER_BAR;

fn meter_height(level: f32, line_height: Pixels) -> Pixels {
    // Lift quiet speech while keeping headroom for louder syllables.
    let peak = (line_height - px(1.)).min(px(20.));
    px(4.) + (peak - px(4.)) * level.powf(0.75)
}

// The meter is painted after the final glyph, never inserted into the draft.
fn meter_position(end: Point<Pixels>, width: Pixels, line_height: Pixels) -> Point<Pixels> {
    let x = if end.x > px(0.) {
        end.x + px(5.)
    } else {
        px(0.)
    };
    if x + px(METER_WIDTH) > width && x > px(0.) {
        point(px(0.), end.y + line_height)
    } else {
        point(x, end.y)
    }
}

fn meter_origin(lines: &Lines, width: Pixels, line_height: Pixels) -> Point<Pixels> {
    let end = lines
        .last()
        .and_then(|(_, line, top)| {
            line.position_for_index(line.len(), line_height)
                .map(|p| point(p.x, p.y + *top))
        })
        .unwrap_or_default();
    meter_position(end, width, line_height)
}

#[test]
fn meter_starts_at_left_and_wraps_only_if_needed() {
    let position = |x| meter_position(point(px(x), px(20.)), px(100.), px(20.));
    assert_eq!(position(0.), point(px(0.), px(20.)));
    assert_eq!(position(69.5), point(px(74.5), px(20.)));
    assert_eq!(position(70.), point(px(0.), px(40.)));
}

#[test]
fn meter_lifts_speech_and_keeps_peaks_inside_the_line() {
    let height = |level| meter_height(level, px(20.));
    assert_eq!(height(0.), px(4.));
    assert!(height(0.5) > px(12.));
    assert_eq!(height(1.), px(19.));
}

impl Element for FieldText {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let input = self.input.read(cx);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if !input.multiline {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }
        let metering = input.meter.is_some();
        let text = if input.content.is_empty() && !metering {
            input.placeholder.to_string()
        } else {
            input.content.clone()
        };
        let placeholder = input.content.is_empty() && input.meter.is_none();
        let markdown_caret = input.markdown.then(|| input.cursor());
        let chat_prompt = input.chat_prompt;
        let marked = input.marked.clone();
        let cache = input.shaped.clone();
        let images = input.images.clone();
        // Layout runs later, when the window no longer has this field's text style.
        let text_style = window.text_style();
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                gpui::AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let (lines, mut height, _) = shape(
                &cache,
                &text_style,
                &text,
                placeholder,
                width,
                window,
                marked.clone(),
                markdown_caret,
                chat_prompt,
                &images,
                &[],
            );
            if metering && let Some(width) = width {
                let lh = text_style.line_height_in_pixels(window.rem_size());
                height = height.max(meter_origin(&lines, width, lh).y + lh);
            }
            size(width.unwrap_or(px(0.)), height)
        });
        (layout, ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let input = self.input.read(cx);
        let placeholder = input.content.is_empty() && input.meter.is_none();
        let text = if placeholder {
            input.placeholder.to_string()
        } else {
            input.content.clone()
        };
        let multiline = input.multiline;
        let (lines, _, offsets) = shape(
            &input.shaped,
            &window.text_style(),
            &text,
            placeholder,
            multiline.then_some(bounds.size.width),
            window,
            input.marked.clone(),
            input.markdown.then(|| input.cursor()),
            input.chat_prompt,
            &input.images,
            &input.dictated,
        );
        let line_height = window.line_height();
        let selected = input.selected.clone();
        let cursor = input.cursor();
        let pos = |offset: usize, scroll: Pixels| -> Point<Pixels> {
            let offset = offsets.display(offset);
            lines
                .iter()
                .rev()
                .find(|(s, _, _)| *s <= offset)
                .and_then(|(s, l, top)| {
                    l.position_for_index(offset - s, line_height)
                        .map(|p| point(p.x - scroll, p.y + *top))
                })
                .unwrap_or_default()
        };
        // Single-line fields scroll sideways to keep the caret in view.
        let mut scroll = input.scroll_x;
        if !multiline && !placeholder {
            let x = pos(cursor, px(0.)).x;
            let width = bounds.size.width - px(2.);
            if x - scroll > width {
                scroll = x - width
            }
            if x < scroll {
                scroll = x
            }
        } else {
            scroll = px(0.)
        }
        let mut selection = vec![];
        if !selected.is_empty() && !placeholder {
            let a = pos(selected.start, scroll);
            let b = pos(selected.end, scroll);
            let o = bounds.origin;
            if a.y == b.y {
                selection.push(fill(
                    Bounds::from_corners(o + a, o + point(b.x, b.y + line_height)),
                    rgba(SELECTION),
                ))
            } else {
                selection.push(fill(
                    Bounds::from_corners(o + a, o + point(bounds.size.width, a.y + line_height)),
                    rgba(SELECTION),
                ));
                if b.y > a.y + line_height {
                    selection.push(fill(
                        Bounds::from_corners(
                            o + point(px(0.), a.y + line_height),
                            o + point(bounds.size.width, b.y),
                        ),
                        rgba(SELECTION),
                    ))
                }
                selection.push(fill(
                    Bounds::from_corners(o + point(px(0.), b.y), o + point(b.x, b.y + line_height)),
                    rgba(SELECTION),
                ))
            }
        }
        let c = if placeholder {
            point(px(0.), px(0.))
        } else {
            pos(cursor, scroll)
        };
        let meter = input
            .meter
            .map(|_| meter_origin(&lines, bounds.size.width, line_height));
        let caret = (meter.is_none() && selected.is_empty() && !input.caret_hidden).then(|| {
            fill(
                Bounds::new(
                    bounds.origin + point(c.x, c.y + px(2.)),
                    size(px(1.5), line_height - px(4.)),
                ),
                rgb(FG),
            )
        });
        let c = meter.unwrap_or(c);
        self.input.update(cx, |f, cx| {
            f.scroll_x = scroll;
            if f.max_height.is_some() && cursor != f.last_cursor {
                f.last_cursor = cursor;
                let height = f.vertical.bounds().size.height;
                let offset = f.vertical.offset().y;
                if height > px(0.) && (c.y + offset < px(0.) || c.y + line_height + offset > height)
                {
                    let top = if c.y + offset < px(0.) {
                        c.y
                    } else {
                        c.y + line_height - height
                    };
                    f.vertical.set_offset(point(px(0.), -top));
                    cx.notify();
                }
            }
        });
        Prepaint {
            offsets,
            lines,
            selection,
            caret,
            meter,
        }
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.input.read(cx).focus.clone();
        let scroll = self.input.read(cx).scroll_x;
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let line_height = window.line_height();
        window.with_content_mask(
            Some(gpui::ContentMask {
                bounds: Bounds::new(
                    bounds.origin - point(px(0.), px(0.)),
                    size(bounds.size.width + px(2.), bounds.size.height),
                ),
            }),
            |window| {
                let view = window.content_mask().bounds;
                let visible = |line: &WrappedLine, top: Pixels| {
                    let top = bounds.top() + top;
                    let height = line.size(line_height).height.max(line_height);
                    // Headings and accents may reach a little over their line.
                    top + height + line_height >= view.top() && top - line_height <= view.bottom()
                };
                let lines = prepaint.lines.iter().filter(|(_, l, top)| visible(l, *top));
                if self.input.read(cx).markdown {
                    for (_, line, top) in lines.clone() {
                        let _ = line.paint_background(
                            bounds.origin + point(-scroll, *top),
                            line_height,
                            gpui::TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
                for q in prepaint.selection.drain(..) {
                    window.paint_quad(q)
                }
                for (_, line, top) in lines {
                    let _ = line.paint(
                        bounds.origin + point(-scroll, *top),
                        line_height,
                        gpui::TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                for image in &prepaint.offsets.images {
                    let rect = Bounds::new(bounds.origin + image.bounds.origin, image.bounds.size);
                    if !rect.intersects(&view) {
                        continue;
                    }
                    let _ = window.paint_image(
                        rect,
                        rect,
                        Default::default(),
                        image.pixels.clone(),
                        0,
                        false,
                    );
                    let input = self.input.read(cx);
                    if input.selected.start <= image.range.start
                        && input.selected.end >= image.range.end
                    {
                        window.paint_quad(fill(rect, rgba(SELECTION)));
                    }
                    let handle = image.handle();
                    let grip = Bounds::new(bounds.origin + handle.origin, handle.size);
                    window.paint_quad(fill(grip, rgb(BG)));
                    window.paint_quad(fill(grip.inset(px(2.)), rgb(FOCUS)));
                    if grip.contains(&window.mouse_position()) || input.image_drag.is_some() {
                        window.set_window_cursor_style(CursorStyle::ResizeUpLeftDownRight);
                    }
                }
                if let Some(origin) = prepaint.meter
                    && let Some((levels, color)) = self.input.read(cx).meter
                {
                    let center = bounds.origin + origin + point(px(0.), line_height * 0.5);
                    for (i, level) in levels.into_iter().enumerate() {
                        let height = meter_height(level, line_height);
                        let bar = Bounds::new(
                            center + point(px(i as f32 * METER_STEP), -height * 0.5),
                            size(px(METER_BAR), height),
                        );
                        window.paint_quad(fill(bar, rgb(color)).corner_radii(px(METER_BAR * 0.5)));
                    }
                }
                if focus.is_focused(window)
                    && let Some(caret) = prepaint.caret.take()
                {
                    window.paint_quad(caret)
                }
            },
        );
        let lines = std::mem::take(&mut prepaint.lines);
        self.input.update(cx, |f, cx| {
            f.offsets = std::mem::take(&mut prepaint.offsets);
            f.layout = lines;
            f.line_height = line_height;
            f.bounds = Some(bounds);
            if f.markdown {
                let anchor = f.position(f.selected.start).and_then(|start| {
                    let end = f.position(f.selected.end).unwrap_or(start);
                    popup_anchor(
                        f.vertical.bounds(),
                        bounds.origin + start,
                        bounds.origin + end,
                        line_height,
                    )
                });
                if anchor != f.popup_bounds {
                    f.popup_bounds = anchor;
                    cx.notify();
                }
            }
        });
        // Dragging a selection or the resize handle keeps working outside the field.
        let input = self.input.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            input.update(cx, |f, cx| {
                let hovering_link = f.link_at(e.position).is_some();
                if hovering_link != f.hovering_link {
                    f.hovering_link = hovering_link;
                    cx.notify();
                }
                if let Some((img, start)) = &f.image_drag
                    && e.pressed_button == Some(MouseButton::Left)
                {
                    let width = img.bounds.size.width + e.position.x - *start;
                    let max = f.bounds.map_or(px(9999.), |b| b.size.width);
                    img.resize(&mut f.content, f32::from(width.min(max)));
                    cx.notify();
                } else if let Some((start, height)) = f.resizing {
                    f.height = Some(
                        (height + e.position.y - start)
                            .max(px(MIN_AREA.min(f.min_height)))
                            .min(f.max_height.unwrap_or(px(f32::MAX))),
                    );
                    cx.notify()
                } else if f.selecting && e.pressed_button == Some(MouseButton::Left) {
                    let at = f.index_at(e.position);
                    f.select_to(at, cx);
                    if !f.selected.is_empty() {
                        f.pressed_link = None;
                    }
                }
            })
        });
        let input = self.input.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                input.update(cx, |f, cx| {
                    if let Some(url) = f.pressed_link.take()
                        && e.button == MouseButton::Left
                        && f.selecting
                        && f.selected.is_empty()
                        && f.link_at(e.position) == Some(url.as_str())
                    {
                        cx.open_url(&url);
                    }
                    if f.markdown && f.selecting {
                        cx.notify();
                    }
                    f.selecting = false;
                    f.image_drag = None;
                    f.resizing = None;
                })
            }
        });
    }
}

// Text positions already include wrapping. The painted origin accounts for scrolling.
fn popup_anchor(
    view: Bounds<Pixels>,
    start: Point<Pixels>,
    end: Point<Pixels>,
    height: Pixels,
) -> Option<Bounds<Pixels>> {
    if end.y + height <= view.top() || start.y >= view.bottom() {
        return None;
    }
    let mut origin = start;
    if start.y == end.y {
        origin.x += (end.x - start.x) * 0.5;
    } else if start.y < view.top() {
        origin = if end.y + height <= view.bottom() {
            end
        } else {
            view.origin
        };
    }
    Some(Bounds::new(origin, size(px(1.), height)))
}

#[test]
fn editor_popups_follow_caret_and_visible_selection() {
    let p = |x, y| point(px(x), px(y));
    let view = Bounds::new(p(70., 120.), size(px(600.), px(300.)));
    let anchor = |a, b| popup_anchor(view, a, b, px(26.)).map(|r| r.origin);
    assert_eq!(anchor(p(345., 302.), p(345., 302.)), Some(p(345., 302.)));
    assert_eq!(anchor(p(100., 180.), p(260., 180.)), Some(p(180., 180.)));
    assert_eq!(anchor(p(100., 40.), p(300., 250.)), Some(p(300., 250.)));
    assert_eq!(anchor(p(245., 60.), p(245., 60.)), None);
    assert_eq!(anchor(p(245., 440.), p(245., 440.)), None);
}

#[cfg(test)]
mod shape_tests {
    use super::*;

    fn plain(lines: &Lines) -> Vec<(usize, String, Pixels)> {
        lines
            .iter()
            .map(|(start, line, top)| (*start, line.text.to_string(), *top))
            .collect()
    }

    #[test]
    #[ignore = "opens a window"]
    fn edits_reuse_untouched_paragraphs() {
        gpui_platform::application().run(|cx| {
            cx.open_window(
                gpui::WindowOptions {
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                |window, cx| {
                    let width = Some(px(200.));
                    let kept = RefCell::default();
                    let images = Images::default();
                    let item = ClipboardItem::new_image(&gpui::Image::from_bytes(gpui::ImageFormat::Png,crate::notes::images::sample_png()));
                    let token = images.clipboard(&item).unwrap().unwrap();
                    let mut note = format!("**Before**\n{token}\nAfter");
                    for expected in [200.,100.] {
                        let (lines,_,offsets) = shape(&kept,&window.text_style(),&note,false,width,window,None,Some(note.len()),false,&images,&[]);
                        let img = &offsets.images[0];
                        assert_eq!(img.bounds.size,size(px(expected),px(expected/2.)));
                        assert_eq!(lines[2].2-lines[1].2,px(expected/2.+8.));
                        assert!(img.handle().contains(&(img.bounds.bottom_right()-point(px(3.),px(3.)))));
                        img.resize(&mut note,100.);
                    }
                    let base = "# Title\n\nfirst **bold** text that has to wrap in the field\n- [ ] task\nlast";
                    let run = |cache: &RefCell<Vec<Shaped>>, text: &str, at, window: &mut Window| {
                        shape(cache, &window.text_style(), text, false, width, window, None, Some(at), false, &Images::default(), &[])
                    };
                    let (first, ..) = run(&kept, base, 0, window);
                    for (text, at) in [
                        (base.to_owned(), 12),
                        (base.replace("first", "new line\nfirst"), 20),
                        (base.replace("\n\n", "\n"), 9),
                        (base.replace("last", "last!"), 3),
                        (String::new(), 0),
                    ] {
                        let (reused, height, _) = run(&kept, &text, at, window);
                        let (fresh, expected, _) = run(&RefCell::default(), &text, at, window);
                        assert_eq!(plain(&reused), plain(&fresh));
                        assert_eq!(height, expected);
                    }
                    let kept = RefCell::default();
                    let (before, ..) = run(&kept, base, 0, window);
                    let (after, ..) = run(&kept, &base.replace("last", "last!"), 0, window);
                    assert!(Rc::ptr_eq(&before[2].1, &after[2].1));
                    assert!(!Rc::ptr_eq(&before[4].1, &after[4].1));
                    assert_eq!(first.len(), before.len());
                    cx.quit();
                    cx.new(|_| gpui::EmptyView)
                },
            )
            .detach();
        });
    }
}
