//! Leaves out content far from the viewport and keeps its last height instead.
use super::*;
use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
    time::Instant,
};

/// Built above and below the viewport, so scrolling reveals finished content.
const OVERDRAW: f32 = 600.;
/// Parts to remember before the ones that are no longer drawn are forgotten.
const LIMIT: usize = 8192;

#[derive(Clone, Copy)]
struct Slot {
    content: u64,
    layout: u64,
    /// Unknown until the content was drawn at its current width.
    height: Option<f32>,
    width: f32,
    near: bool,
    /// When it came back into view. Entrance animations do not run again then.
    returned: Option<Instant>,
    used: u64,
}

#[derive(Default)]
struct State {
    slots: HashMap<u64, Slot>,
    layout: u64,
    clock: u64,
    /// Gaps drawn since the last look, and how many of them the reader could see.
    #[cfg(test)]
    gaps: [usize; 2],
}
#[cfg(test)]
pub(crate) fn take_gaps() -> [usize; 2] {
    STATE.with_borrow_mut(|s| std::mem::take(&mut s.gaps))
}
thread_local! { static STATE: RefCell<State> = RefCell::default(); }

fn digest(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Everything outside the content that changes heights, such as the width of the page.
pub(crate) fn layout(value: impl Hash) {
    STATE.with_borrow_mut(|s| s.layout = digest(value));
}

fn near(bounds: Bounds<gpui::Pixels>, view: Bounds<gpui::Pixels>) -> bool {
    bounds.bottom() >= view.top() - px(OVERDRAW) && bounds.top() <= view.bottom() + px(OVERDRAW)
}

impl State {
    /// The height to keep free, or None when the content has to be built.
    fn reserve(&mut self, key: u64, content: u64) -> Option<f32> {
        self.clock += 1;
        if self.slots.len() > LIMIT {
            let oldest = self.clock.saturating_sub(LIMIT as u64 / 2);
            self.slots.retain(|_, slot| slot.used >= oldest);
        }
        let slot = self.slots.get_mut(&key)?;
        slot.used = self.clock;
        if slot.content != content || slot.layout != self.layout {
            return None;
        }
        slot.height.filter(|_| !slot.near)
    }
}

/// `key` names the part within the window. A part with the same `content` keeps its height.
pub(crate) fn lazily(
    key: impl Hash,
    content: impl Hash,
    build: impl FnOnce() -> gpui::AnyElement,
) -> Div {
    let (key, content) = (digest(key), digest(content));
    let (reserved, returned, layout) = STATE.with_borrow_mut(|s| {
        let reserved = s.reserve(key, content);
        let returned = s.slots.get(&key).and_then(|slot| slot.returned);
        (reserved, returned, s.layout)
    });
    let built = reserved.is_none();
    let probe = gpui::canvas(
        move |bounds, window, _| {
            let view = window.content_mask().bounds;
            let near = near(bounds, view);
            let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let missing = STATE.with_borrow_mut(|s| {
                #[cfg(test)]
                if !built {
                    s.gaps[0] += 1;
                    s.gaps[1] += usize::from(bounds.intersects(&view));
                }
                let used = s.clock;
                let slot = s.slots.entry(key).or_insert(Slot {
                    content,
                    layout,
                    height: None,
                    width,
                    near,
                    returned: None,
                    used,
                });
                if built {
                    slot.height = Some(height);
                    (slot.content, slot.layout, slot.width) = (content, layout, width);
                } else if (slot.width - width).abs() > 0.5 {
                    slot.height = None;
                } else if near {
                    slot.returned = Some(Instant::now());
                }
                slot.near = near;
                !built && (near || slot.height.is_none())
            });
            if missing {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();
    let view = col().relative().flex_none().min_w_0().w_full();
    match reserved {
        Some(height) => view.h(px(height)),
        None => {
            let settled = returned.is_some_and(|at| at.elapsed().as_millis() < 700);
            view.child(motion::settled(settled, build))
        }
    }
    .child(probe)
}

#[test]
fn only_known_heights_far_from_the_viewport_are_reserved() {
    let mut state = State::default();
    assert_eq!(state.reserve(1, 1), None, "never drawn");
    let slot = Slot {
        content: 1,
        layout: 0,
        height: Some(40.),
        width: 100.,
        near: false,
        returned: None,
        used: 0,
    };
    state.slots.insert(1, slot);
    assert_eq!(state.reserve(1, 1), Some(40.));
    assert_eq!(state.reserve(1, 2), None, "other content");
    state.layout = 5;
    assert_eq!(state.reserve(1, 1), None, "other page width");
    state.layout = 0;
    state.slots.insert(1, Slot { near: true, ..slot });
    assert_eq!(state.reserve(1, 1), None, "close to the viewport");
    for key in 2..LIMIT as u64 + 10 {
        state.slots.insert(key, slot);
    }
    state.clock = LIMIT as u64;
    let used = state.clock;
    state.slots.insert(1, Slot { used, ..slot });
    state.reserve(1, 1);
    assert_eq!(
        state.slots.len(),
        1,
        "forgets parts that are no longer drawn"
    );
}
