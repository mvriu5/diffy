//! Tabs that were opened or restored while the dashboard shows an older snapshot.
use super::*;

impl Board {
    /// Give restored item tabs their dashboard row, so they are readable without a connection.
    pub(crate) fn fill_tabs_from_snapshot(&mut self) {
        let rows: Vec<_> = self
            .data
            .assigned
            .iter()
            .chain(&self.data.reviews)
            .cloned()
            .collect();
        for page in &mut self.tabs.pages {
            // Review tabs load their files together with a fresh pull request.
            if page.value.is_some() || page.review.is_some() || page.target.local() {
                continue;
            }
            page.value = rows
                .iter()
                .find(|row| {
                    page.target.number == Some(number(row))
                        && page.target.path.eq_ignore_ascii_case(repo(row))
                })
                .cloned();
        }
    }

    /// Fresh data arrived: load everything again that is missing or came from the snapshot.
    pub(crate) fn renew_tabs(&mut self, cx: &mut Context<Self>) {
        let shown: Vec<_> = [
            self.tabs.active,
            self.tabs.active.and_then(|id| self.tabs.partner(id)),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut reload = vec![];
        for page in &mut self.tabs.pages {
            let sending = page.review.as_ref().is_some_and(|review| review.sending);
            if page.target.local() || page.loading || sending {
                continue;
            }
            let marked = |v: &Arc<V>| v["snapshot"] == true;
            if page.value.is_none() || page.value.as_ref().is_some_and(marked) {
                page.error = None;
                // Reviews keep their drafts and load files together with the pull request.
                if shown.contains(&page.id) && page.review.is_none() {
                    // Keep the old content visible until the new one is there.
                    reload.push(page.id);
                } else {
                    page.value = None;
                }
            }
        }
        for id in reload {
            self.reload_tab(id, cx);
        }
    }

    /// Whether the visible page shows data from GitHub instead of local chats and notes.
    pub(crate) fn shows_github_data(&self) -> bool {
        match self.tabs.current() {
            Some(page) => !page.target.local(),
            None => matches!(self.tab, 0 | 2 | profile::PAGE),
        }
    }
}

#[test]
fn restored_tabs_use_snapshot_rows_except_for_reviews() {
    let row = Arc::new(
        json!({"id":"I","number":7,"title":"Offline","snapshot":true,"repository":{"nameWithOwner":"Org/App"}}),
    );
    let mut board = Board {
        data: Arc::new(Overview {
            assigned: vec![row.clone()],
            ..Default::default()
        }),
        ..Default::default()
    };
    let target = |n| Target {
        path: "org/app".into(),
        number: Some(n),
        pull: false,
    };
    board.tabs.push(target(7), None, false);
    board.tabs.push(target(8), None, false);
    let review = Target {
        pull: true,
        ..target(7)
    };
    board.tabs.push(review, None, true);
    board.tabs.push(Target::chat(3), None, false);
    board.fill_tabs_from_snapshot();
    let filled: Vec<_> = board.tabs.pages.iter().map(|p| p.value.is_some()).collect();
    assert_eq!(filled, [true, false, false, false]);
    assert!(!board.shows_github_data());
    board.tabs.visit(None);
    assert!(board.shows_github_data());
    board.tab = 5;
    assert!(!board.shows_github_data());
}
