use super::*;
use std::time::Instant;

pub(super) struct Preview {
    pub source: usize,
    target: usize,
    group: bool,
}
impl Preview {
    pub fn grouping(&self) -> bool {
        self.group
    }
    pub fn highlights(&self, id: usize) -> bool {
        id == self.source || (self.grouping() && id == self.target)
    }
}
pub(super) struct Slide {
    from: f32,
    to: f32,
    start: Instant,
}
impl Slide {
    pub(super) fn at(value: f32, now: Instant) -> Self {
        Self {
            from: value,
            to: value,
            start: now,
        }
    }
    pub(super) fn progress(
        &mut self,
        dest: f32,
        now: Instant,
        ms: u64,
        window: &mut Window,
        cx: &App,
    ) -> f32 {
        if cx.reduce_motion() {
            *self = Self::at(dest, now);
            return dest;
        }
        let t = (now.duration_since(self.start).as_secs_f32() * 1000. / ms as f32).min(1.);
        let value = self.to + (self.from - self.to) * (1. - t).powi(3);
        if self.to != dest {
            *self = Self {
                from: value,
                to: dest,
                start: now,
            };
        }
        if value != dest {
            window.request_animation_frame()
        }
        value
    }
}
pub(super) struct TabMotion {
    position: Slide,
    hover: Slide,
    appear: Slide,
}
pub(super) struct Frame {
    pub position: f32,
    pub hover: f32,
    pub appear: f32,
}

impl Tabs {
    pub(super) fn pair(&self, id: usize) -> Option<[usize; 2]> {
        self.pairs.iter().find(|p| p.contains(&id)).copied()
    }
    pub(crate) fn split(&self) -> Option<[usize; 2]> {
        self.pair(self.active?)
    }
    pub(super) fn partner(&self, id: usize) -> Option<usize> {
        let [a, b] = self.pair(id)?;
        Some(if id == a { b } else { a })
    }
    pub(super) fn unpair(&mut self, id: usize) {
        self.pairs.retain(|pair| !pair.contains(&id));
        self.dirty = true;
    }
    fn swap(&mut self, id: usize) {
        let Some([a, b]) = self.pair(id) else { return };
        if let Some(i) = self
            .pages
            .windows(2)
            .position(|w| w[0].id == a && w[1].id == b)
        {
            self.pages.swap(i, i + 1);
            self.slides.remove(&a);
            self.slides.remove(&b);
            self.unpair(id);
            self.pairs.push([b, a]);
        }
    }
    pub(super) fn group_source(&self, target: usize) -> Option<usize> {
        self.active
            .filter(|&id| id != target && self.pair(id).is_none() && self.pair(target).is_none())
    }
    pub(super) fn join(&mut self, source: usize, target: usize) {
        if source == target || self.pair(source).is_some() || self.pair(target).is_some() {
            return;
        }
        let order = self.group_order(source, target);
        let Some(pair) = order
            .windows(2)
            .find(|p| p.contains(&source) && p.contains(&target))
        else {
            return;
        };
        self.pairs.push([pair[0], pair[1]]);
        self.apply_order(&order);
        self.visit(Some(source));
        self.dirty = true;
    }
    fn group_order(&self, source: usize, target: usize) -> Vec<usize> {
        let mut ids: Vec<_> = self.pages.iter().map(|p| p.id).collect();
        if let (Some(i), Some(j)) = (
            ids.iter().position(|&id| id == source),
            ids.iter().position(|&id| id == target),
        ) && i != j
        {
            ids.remove(i);
            ids.insert(if i < j { j - 1 } else { j + 1 }, source);
        }
        ids
    }
    // Move whole pairs as a unit. Preview and drop use the same insertion order.
    fn order(&self, from: usize, to: usize) -> Vec<usize> {
        let mut ids: Vec<_> = self.pages.iter().map(|p| p.id).collect();
        let a = self.pair(from).unwrap_or([from, from]);
        let b = self.pair(to).unwrap_or([to, to]);
        if a == b {
            return ids;
        }
        let Some(i) = ids.iter().position(|id| *id == a[0]) else {
            return ids;
        };
        let Some(j) = ids.iter().position(|id| *id == b[0]) else {
            return ids;
        };
        let n = 1 + usize::from(a[0] != a[1]);
        if i < j {
            let end = j + 1 + usize::from(b[0] != b[1]);
            ids[i..end].rotate_left(n);
        } else {
            ids[j..i + n].rotate_right(n)
        }
        ids
    }
    pub(super) fn reorder(&mut self, from: usize, to: usize) {
        let ids = self.order(from, to);
        self.apply_order(&ids);
    }
    fn apply_order(&mut self, ids: &[usize]) {
        let ranks: HashMap<_, _> = ids
            .iter()
            .copied()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        self.pages.sort_by_key(|page| ranks[&page.id]);
        self.dirty = true
    }
    pub(super) fn preview(&mut self, source: usize, x: f32, width: f32, gap: f32) {
        self.drag = None;
        let step = width + gap;
        if step <= 0. || x < 0. {
            return;
        }
        let slot = ((x + gap / 2.) / step) as usize;
        let Some(page) = self.pages.get(slot) else {
            return;
        };
        let Some(origin) = self.pages.iter().position(|p| p.id == source) else {
            return;
        };
        let target = page.id;
        let pair = self.pair(target);
        if source == target || pair.is_some_and(|p| p.contains(&source)) {
            return;
        }

        // Measure against the original slots, independent of the animated offsets.
        let first = slot - usize::from(pair.is_some_and(|p| p[1] == target));
        let last = first + usize::from(pair.is_some());
        let left = first as f32 * step;
        let right = last as f32 * step + width;
        let middle = (left + right) / 2.;
        let forward = origin < first;
        let crossed = if forward { x > middle } else { x < middle };
        let group = !crossed
            && (left..=right).contains(&x)
            && pair.is_none()
            && self.pair(source).is_none();
        let target = if crossed || group {
            target
        } else {
            // Keep the last crossed position while approaching the next midpoint.
            self.pages[if forward { first - 1 } else { last + 1 }].id
        };
        self.drag = Some(Preview {
            source,
            target,
            group,
        });
    }
    pub(super) fn drop_tab(&mut self, source: usize) {
        if let Some(d) = self.drag.take().filter(|d| d.source == source) {
            if d.grouping() {
                self.join(source, d.target)
            } else {
                self.reorder(source, d.target)
            }
        }
    }
    pub(super) fn positions(
        &mut self,
        hovered: Option<usize>,
        window: &mut Window,
        cx: &App,
    ) -> HashMap<usize, Frame> {
        if !cx.has_active_drag() {
            self.drag = None
        }
        let now = Instant::now();
        let ids = if let Some(d) = &self.drag {
            if d.grouping() {
                self.group_order(d.source, d.target)
            } else {
                self.order(d.source, d.target)
            }
        } else {
            self.pages.iter().map(|p| p.id).collect()
        };
        ids.into_iter()
            .enumerate()
            .map(|(i, id)| {
                let dest = i as f32;
                let slide = self.slides.entry(id).or_insert_with(|| TabMotion {
                    position: Slide::at(dest, now),
                    hover: Slide::at(0., now),
                    appear: Slide::at(0., now),
                });
                (
                    id,
                    Frame {
                        position: slide
                            .position
                            .progress(dest, now, motion::FOLD_MS, window, cx),
                        hover: slide.hover.progress(
                            if hovered == Some(id) { 1. } else { 0. },
                            now,
                            motion::HOVER_MS,
                            window,
                            cx,
                        ),
                        appear: slide.appear.progress(1., now, motion::FOLD_MS, window, cx),
                    },
                )
            })
            .collect()
    }
}

impl Board {
    pub(super) fn pair_actions(&self, id: usize, size: f32, cx: &mut Context<Self>) -> Div {
        let mut actions = row().flex_none();
        for (glyph, tip) in [("swap-panes", "Swap sides"), ("ungroup", "Ungroup tabs")] {
            actions = actions.child(
                ghost()
                    .size(px(size))
                    .px_0()
                    .id((glyph, id))
                    .child(icon(glyph, self.accent.light).size(px((size - 5.).max(0.))))
                    .side_tip(format!("{glyph}-{id}"), self, cx, move || {
                        tooltip_label(tip, FG)
                    })
                    .on_click(cx.listener(move |b, _, _, cx| {
                        cx.stop_propagation();
                        if glyph == "swap-panes" {
                            b.tabs.swap(id);
                        } else {
                            b.tabs.unpair(id);
                        }
                        cx.notify()
                    })),
            );
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids(t: &Tabs) -> Vec<usize> {
        t.pages.iter().map(|p| p.id).collect()
    }
    #[test]
    fn short_drag_previews_insertion_without_mutating_history_or_session() {
        let mut t = Tabs::default();
        for n in 1..=4 {
            t.open_note(n, n.to_string())
        }
        let before = t.back.clone();
        t.preview(1, 270., 100., 5.);
        assert_eq!(ids(&t), [1, 2, 3, 4]);
        assert_eq!(t.order(1, 3), [2, 3, 1, 4]);
        t.drop_tab(1);
        assert_eq!(ids(&t), [2, 3, 1, 4]);
        assert_eq!(before, t.back);
        assert!(t.pairs.is_empty());
    }
    #[test]
    fn click_groups_with_active_tab_only_when_both_are_free() {
        let mut t = Tabs::default();
        for n in 1..=3 {
            t.open_note(n, n.to_string());
        }
        assert_eq!(t.group_source(3), None);
        let source = t.group_source(1).unwrap();
        t.join(source, 1);
        assert_eq!(t.split(), Some([1, 3]));
        assert_eq!(t.group_source(2), None);
        t.visit(Some(2));
        assert_eq!(t.group_source(1), None);
    }
    #[test]
    fn crossing_midpoint_in_either_direction_switches_from_group_to_reorder() {
        for (source, near, middle, far) in [(1, 106., 155., 156.), (3, 204., 155., 154.)] {
            let mut t = Tabs::default();
            for n in 1..=3 {
                t.open_note(n, n.to_string())
            }
            for x in [near, middle, far, near, far] {
                t.preview(source, x, 100., 5.);
                assert_eq!(t.drag.as_ref().unwrap().grouping(), x != far);
            }
            t.drop_tab(source);
            assert!(t.pairs.is_empty());
            assert_eq!(ids(&t)[1], source);
        }
    }
    #[test]
    fn release_on_approach_groups_only_two() {
        let mut t = Tabs::default();
        for n in 1..=4 {
            t.open_note(n, n.to_string())
        }
        t.preview(1, 235., 100., 5.);
        let preview = t.group_order(1, 3);
        t.drop_tab(1);
        assert_eq!(ids(&t), preview);
        assert_eq!(ids(&t), [2, 1, 3, 4]);
        assert_eq!(t.split(), Some([1, 3]));
        t.join(4, 3);
        t.join(1, 2);
        assert_eq!(t.pairs, [[1, 3]]);
        t.swap(3);
        assert_eq!(t.split(), Some([3, 1]));
        t.reorder(1, 4);
        assert_eq!(ids(&t), [2, 4, 3, 1]);
        t.close(1);
        assert_eq!(t.active, Some(3));
        assert!(t.split().is_none());
    }
    #[test]
    fn paired_session_survives_restart_and_can_be_detached() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("paired.json");
        let mut t = Tabs::load(file.clone());
        t.open_note(17, "Plan".into());
        t.chat(12, "Chat".into());
        t.join(2, 1);
        t.swap(1);
        t.save(0).unwrap();
        let mut t = Tabs::load(file);
        assert_eq!(t.split(), Some([1, 2]));
        assert_eq!(t.chat_id(), Some(12));
        t.unpair(1);
        assert_eq!(t.pages.len(), 2);
        assert!(t.pairs.is_empty())
    }
    #[test]
    fn worktree_changes_stay_visible_for_either_side() {
        let mut t = Tabs::default();
        t.chat(14, "Chat".into());
        t.changes(14, "org/repo".into());
        t.join(1, 2);
        assert_eq!(t.adjacent_thread(), Some((2, 14)));
        assert_eq!(t.visible_changes(14), Some(2));
        t.visit(Some(2));
        assert_eq!(t.adjacent_thread(), Some((1, 14)));
        assert_eq!(t.visible_changes(14), Some(2));
        t.visit(None);
        assert_eq!(t.visible_changes(14), None);
    }
    #[test]
    fn closing_grouped_review_protects_unsent_drafts() {
        let mut t = Tabs::default();
        t.open_note(9, "Note".into());
        t.push(
            Target::parse("https://github.com/o/r/pull/42").unwrap(),
            None,
            true,
        );
        t.review_mut().note = "draft".into();
        t.join(1, 2);
        t.close(2);
        assert_eq!(t.split(), Some([1, 2]));
        assert!(t.review().close_blocked);
    }
}
