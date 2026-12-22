use super::*;
use review::{Line, ReviewState};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Draft {
    head: String,
    path: String,
    selected: Option<(Line, Line)>,
    note: String,
    summary: String,
    comments: Vec<V>,
    decision: usize,
}
impl Draft {
    pub(super) fn restore(&self, s: &mut ReviewState) {
        s.note.clone_from(&self.note);
        s.summary.clone_from(&self.summary);
        s.drafts.clone_from(&self.comments);
        s.selected = self.selected;
        s.decision = self.decision.min(review::EVENTS.len() - 1);
        s.draft_head.clone_from(&self.head);
        s.draft_path.clone_from(&self.path);
    }
}
impl Tabs {
    /// The pull request and review of a tab, also while another tab is in front.
    pub(crate) fn review_page(&mut self, id: usize) -> Option<(Arc<V>, &mut ReviewState)> {
        let page = self.by_id(id)?;
        Some((page.value.clone()?, page.review.as_deref_mut()?))
    }
}
fn pending(p: &Page) -> Option<&ReviewState> {
    p.review.as_deref().filter(|s| p.target.pull && s.unsaved())
}
fn path(s: &ReviewState) -> &str {
    s.files
        .get(s.file)
        .map_or(&s.draft_path, |f| text(f, "filename"))
}
pub(super) fn unchanged(p: &Page, saved: Option<&Draft>) -> bool {
    match (pending(p), saved) {
        (None, None) => true,
        (Some(s), Some(d)) => {
            d.note == s.note
                && d.summary == s.summary
                && d.comments == s.drafts
                && d.decision == s.decision
                && d.selected == s.selected
                && d.path == path(s)
                && d.head == s.draft_head
        }
        _ => false,
    }
}
pub(super) fn capture(p: &Page) -> Option<Draft> {
    let s = pending(p)?;
    Some(Draft {
        head: s.draft_head.clone(),
        path: path(s).into(),
        selected: s.selected,
        note: s.note.clone(),
        summary: s.summary.clone(),
        comments: s.drafts.clone(),
        decision: s.decision,
    })
}
// Keep the text, but never silently submit comments on another revision.
pub(super) fn reconcile(s: &mut ReviewState, head: &str) {
    let file = s
        .files
        .iter()
        .position(|f| text(f, "filename") == s.draft_path);
    if s.unsaved()
        && (s.draft_head != head
            || (!s.note.is_empty() && (file.is_none() || s.selected.is_none())))
    {
        for c in s.drafts.drain(..) {
            s.summary.push_str(&format!(
                "\n\n{} L{} — {}",
                text(&c, "path"),
                c["line"],
                text(&c, "body")
            ));
        }
        if !s.note.is_empty() {
            s.summary
                .push_str(&format!("\n\n{} — {}", s.draft_path, s.note));
            s.note.clear();
        }
        s.selected = None;
        s.decision = 0;
        s.warning =
            Some("Review context changed. Check recovered text in the summary before sending.");
    } else if let Some(i) = file {
        s.file = i;
        s.reveal_file();
        s.reveal.set(s.selected.is_some());
    }
    s.draft_head = head.into();
}
#[test]
fn new_revision_recovers_comments_without_reusing_lines() {
    let mut s = ReviewState {
        draft_head: "old".into(),
        decision: 1,
        drafts: vec![json!({"body":"fix this","line":2,"path":"a"})],
        ..Default::default()
    };
    reconcile(&mut s, "new");
    assert!(s.summary.contains("fix this") && s.drafts.is_empty());
    assert_eq!(s.decision, 0);
}
