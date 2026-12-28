use super::*;

#[test]
fn temporary_chats_are_excluded_from_tab_restore_and_active_indices() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tabs.json");
    let mut tabs = Tabs::load(path.clone());
    tabs.dedicated_chat(1, "Saved".into());
    tabs.mark_temporary(2);
    tabs.chat(2, "Private".into());
    assert_eq!(tabs.shared_chat_id(), Some(2));
    tabs.save(4).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("Private"));
    assert_eq!(Tabs::load(path.clone()).pages.len(), 1);
    tabs.chat(3, "Latest".into());
    assert!(!tabs.has_chat_tab(2));
    assert_eq!(tabs.shared_chat_id(), Some(3));
    tabs.save(4).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("Private"));
    let restored = Tabs::load(path);
    assert_eq!(restored.pages.len(), 2);
    assert_eq!(restored.chat_id(), Some(3));
}

#[test]
fn shared_chat_keeps_one_slot_and_independent_scroll_positions() {
    let mut tabs = Tabs::default();
    tabs.chat(0, "New chat".into());
    let slot = tabs.active.unwrap();
    assert!(tabs.drag_context(slot).is_none());
    tabs.chat(7, "First".into());
    let scroll = tabs.current().unwrap().scroll.clone();
    scroll.set_offset(gpui::point(px(0.), px(-90.)));
    for id in 8..50 {
        tabs.chat(id, format!("Chat {id}"));
        assert_eq!(tabs.active, Some(slot));
        assert_eq!(tabs.current().unwrap().tab_label(), "Chat");
        assert_eq!(tabs.current().unwrap().scroll.offset().y, px(0.));
    }
    assert_eq!(tabs.pages.len(), 1);
    assert!(!tabs.has_chat_tab(7));
    tabs.chat(7, "First".into());
    assert_eq!(tabs.current().unwrap().scroll.offset().y, px(-90.));
    tabs.close_chat(8);
    assert!(!tabs.chat_views.contains_key(&8));
    assert_eq!(tabs.shared_chat_id(), Some(7));
    tabs.close_all();
    assert_eq!(tabs.chat_id(), Some(7));
    assert_eq!(tabs.current().unwrap().scroll.offset().y, px(-90.));
}

#[test]
fn promoting_a_chat_preserves_it_and_restores_dedicated_and_shared_slots() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("session.json");
    let mut tabs = Tabs::load(file.clone());
    tabs.chat(3, "Keep".into());
    tabs.dedicated_chat(3, "Keep".into());
    assert_eq!(tabs.current().unwrap().tab_label(), "Keep");
    assert_eq!(tabs.shared_chat_id(), None);
    tabs.save(4).unwrap();
    let mut tabs = Tabs::load(file.clone());
    assert_eq!(tabs.shared_chat_id(), None);
    tabs.chat(4, "Current".into());
    tabs.chat(3, "Keep".into());
    assert_eq!(tabs.shared_chat_id(), Some(4));
    assert_eq!(tabs.chat_id(), Some(3));
    assert_eq!(tabs.pages.len(), 2);
    tabs.chat(0, "New chat".into());
    tabs.save(4).unwrap();
    let mut tabs = Tabs::load(file);
    assert_eq!(tabs.chat_id(), Some(0));
    assert_eq!(tabs.shared_chat_id(), Some(0));
    tabs.chat(5, "Next".into());
    assert!(tabs.has_chat_tab(3));
    assert_eq!(tabs.pages.len(), 2);
}

#[test]
fn switching_chats_preserves_split_on_both_sides_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("session.json");
    let mut tabs = Tabs::load(file.clone());
    tabs.chat(7, "Research".into());
    tabs.dedicated_chat(12, "Implement".into());
    tabs.join(2, 1);
    let pair = tabs.split().unwrap();
    assert!(tabs.in_chat_split());
    tabs.chat(8, "Other".into());
    assert_eq!(tabs.adjacent_thread(), Some((2, 12)));
    assert_eq!(tabs.split(), Some(pair));
    tabs.save(4).unwrap();
    let mut tabs = Tabs::load(file);
    assert_eq!(tabs.shared_chat_id(), Some(8));
    tabs.chat(12, "Implement".into());
    assert_eq!(tabs.adjacent_thread().unwrap().1, 8);
    tabs.chat(9, "New".into());
    assert_eq!(tabs.adjacent_thread().unwrap().1, 12);
    assert!(tabs.in_chat_split());
}

#[test]
fn older_sessions_adopt_one_chat_and_leave_pairs_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tabs.json");
    std::fs::write(
        &path,
        json!({
            "sidebar":4, "active":1, "pages":[
                {"url":"chat:11","title":"Other","review":false},
                {"url":"chat:12","title":"Last","review":false},
                {"url":"chat:13","title":"Paired","review":false,"pair_next":true},
                {"url":"note:14","title":"Notes","review":false}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let mut tabs = Tabs::load(path);
    assert_eq!(tabs.shared_chat_id(), Some(12));
    tabs.chat(15, "New".into());
    assert_eq!(tabs.pages.len(), 4);
    assert!(tabs.has_chat_tab(11));
    tabs.chat(13, "Paired".into());
    assert!(tabs.in_chat_split());
    tabs.visit(Some(4));
    assert!(tabs.in_chat_split());
    assert_eq!(tabs.note_id(), Some(14));
}

#[test]
fn chat_origin_only_follows_items_explicitly_opened_from_chat() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tabs.json");
    let mut tabs = Tabs::load(path.clone());
    let pr = Target::parse("https://github.com/o/p/pull/8").unwrap();
    let review = tabs.push(pr.clone(), None, true).unwrap();
    tabs.chat(5, "Check".into());
    let item = tabs.push(pr.clone(), None, false).unwrap();
    assert!(tabs.opened_from_chat());
    tabs.visit(Some(review));
    assert!(!tabs.opened_from_chat());
    tabs.visit(Some(item));
    tabs.save(4).unwrap();
    let mut tabs = Tabs::load(path);
    assert!(tabs.opened_from_chat());
    tabs.visit(None);
    tabs.push(pr, None, false);
    assert!(!tabs.opened_from_chat());
    tabs.chat(5, "Check".into());
    tabs.changes(5, "o/p".into());
    assert!(tabs.opened_from_chat());
    tabs.open_note(55, "Plan".into());
    assert!(!tabs.opened_from_chat());
}

#[test]
fn reopening_a_loading_page_reuses_the_request_unless_revision_changed() {
    let mut tabs = Tabs::default();
    let target = Target::parse("https://github.com/org/project/pull/42").unwrap();
    let row = json!({"headRefOid":"a", "baseRefOid":"b", "updatedAt":"now"});
    tabs.push(target, Some(Arc::new(row.clone())), false);
    let page = tabs.current_mut().unwrap();
    assert!(page.needs_open_reload(None));
    page.loading = true;
    assert!(!page.needs_open_reload(None));
    assert!(!page.needs_open_reload(Some(&row)));
    for field in ["headRefOid", "baseRefOid", "updatedAt"] {
        let mut changed = row.clone();
        changed[field] = "new".into();
        assert!(page.needs_open_reload(Some(&changed)));
    }
}

#[test]
fn background_links_preserve_navigation_and_reuse_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tabs.json");
    let mut tabs = Tabs::load(path.clone());
    let target = Target::parse("https://github.com/org/project/pull/42").unwrap();
    let id = tabs
        .open(target.clone(), None, false, TabMode::Background)
        .unwrap();
    assert_eq!(tabs.active, None);
    assert!(tabs.back.is_empty());
    tabs.visit(Some(id));
    tabs.chat(1, "Chat".into());
    tabs.navigate(false);
    tabs.current_mut().unwrap().expanded = [true, false];
    tabs.save(0).unwrap();
    let history = (tabs.back.clone(), tabs.forward.clone());
    tabs.background_note(2, "Notes".into());
    tabs.background_chat(1, "Chat".into());
    assert!(
        tabs.open(target.clone(), None, false, TabMode::Background)
            .is_none()
    );
    let review = tabs.open(target, None, true, TabMode::Background).unwrap();
    assert_ne!(review, id);
    assert_eq!(tabs.active, Some(id));
    assert_eq!(tabs.current().unwrap().expanded, [true, false]);
    assert_eq!((&tabs.back, &tabs.forward), (&history.0, &history.1));
    assert!(tabs.dirty);
    tabs.save(0).unwrap();
    let restored = Tabs::load(path);
    assert_eq!(restored.pages.len(), 4);
    assert_eq!(restored.active, Some(id));
    tabs.navigate(true);
    assert_eq!(tabs.chat_id(), Some(1));
}

#[test]
fn child_tabs_preserve_parent_focus_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut tabs = Tabs::load(dir.path().join("tabs.json"));
    tabs.chat(1, "Coordinator".into());
    for id in 2..=5 {
        tabs.background_chat(id, format!("PR {id}"));
    }
    assert_eq!(tabs.chat_id(), Some(1));
    assert_eq!(tabs.pages.len(), 5);
    tabs.navigate(false);
    assert_eq!(tabs.chat_id(), None);
}
#[test]
fn retired_notification_page_restores_home() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tabs.json");
    Tabs::load(file.clone()).save(3).unwrap();
    assert_eq!(Tabs::load(file).sidebar, 0);
}

#[test]
fn session_restores_reordered_review_and_active_page_with_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tabs.json");
    let mut tabs = Tabs::load(file.clone());
    let target = Target::parse("https://github.com/o/r/pull/42").unwrap();
    let item = Some(Arc::new(json!({"title":"Fix build","body":"Private body"})));
    tabs.push(target.clone(), item.clone(), false);
    tabs.push(
        Target::parse("https://github.com/o/r").unwrap(),
        None,
        false,
    );
    tabs.push(target, item, true);
    tabs.review_mut().note = "Private note".into();
    tabs.save(1).unwrap();
    tabs.reorder(3, 1);
    tabs.save(1).unwrap();
    let raw = std::fs::read_to_string(&file).unwrap();
    assert!(!raw.contains("Private body"));
    let mut restored = Tabs::load(file.clone());
    assert_eq!(restored.sidebar, 0);
    assert!(restored.current().unwrap().review.is_some());
    assert_eq!(restored.review().note, "Private note");
    restored.review_mut().note.clear();
    assert_eq!(
        restored.pages.iter().map(Page::title).collect::<Vec<_>>(),
        ["Review #42  Fix build", "Fix build", "o/r"]
    );
    restored.close(1);
    restored.visit(None);
    restored.save(0).unwrap();
    let mut restored = Tabs::load(file.clone());
    assert!(restored.current().is_none());
    assert_eq!(restored.pages.len(), 2);
    restored.close(1);
    restored.close(2);
    restored.save(0).unwrap();
    assert!(Tabs::load(file).pages.is_empty());
}
#[test]
fn next_review_prefers_recent_ready_pr() {
    let board = Board {
        data:Arc::new(Overview{
            reviews:(1..=7).map(|n|Arc::new(json!({"number":n,"title":format!("Work {n}"),"updatedAt":format!("2026-12-0{n}"),"isDraft":n==7}))).collect(),
            ..Default::default()
        }), ..Default::default() };
    assert_eq!(board.next_review().map(number), Some(6));
}
#[test]
fn factory_reuses_one_local_tab_and_preserves_chat_history() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("session.json");
    let mut tabs = Tabs::load(file.clone());
    tabs.chat(42, "First".into());
    tabs.push(Target::factory(), None, false);
    tabs.push(Target::factory(), None, false);
    assert_eq!(tabs.pages.len(), 2);
    tabs.navigate(false);
    assert_eq!(tabs.chat_id(), Some(42));
    tabs.navigate(true);
    assert!(tabs.factory_open());
    tabs.save(4).unwrap();
    let restored = Tabs::load(file);
    assert!(restored.factory_open());
    let page = restored.current().unwrap();
    assert!(page.target.local());
    assert_eq!(page.title(), "Software Factory");
}
#[test]
fn chat_tabs_restore_without_github_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("session.json");
    let mut tabs = Tabs::load(file.clone());
    tabs.chat(42, "First".into());
    tabs.chat(42, "First".into());
    tabs.rename_chat(42, "Updated".into());
    tabs.save(4).unwrap();
    let mut restored = Tabs::load(file);
    assert_eq!(restored.chat_id(), Some(42));
    assert_eq!(restored.current().unwrap().title(), "Updated");
    assert_eq!(restored.sidebar, 4);
    restored.close_chat(42);
    assert!(restored.pages.is_empty());
}
#[test]
fn links_route_by_resource() {
    for path in [
        "org/project",
        "org/project/issues/22",
        "org/project/pull/42",
    ] {
        let url = format!("https://github.com/{path}");
        assert_eq!(
            Target::parse(&format!("{url}#issuecomment-14"))
                .unwrap()
                .url(),
            url
        );
    }
    for url in [
        "https://example.com/o/r",
        "https://github.com/o/r/actions/runs/21",
        "https://github.com/notifications",
    ] {
        assert!(Target::parse(url).is_none());
    }
}

#[test]
fn repeated_opens_reuse_state_and_history() {
    let mut tabs = Tabs::default();
    let pull = Target::parse("https://github.com/o/r/pull/1").unwrap();
    tabs.push(pull, None, false);
    tabs.current_mut().unwrap().section = Some(2);
    tabs.push(
        Target::parse("https://github.com/o/r").unwrap(),
        None,
        false,
    );
    let same = Target::parse("https://github.com/O/R/pull/1#issuecomment-1").unwrap();
    assert_eq!(tabs.push(same, None, false), None);
    assert_eq!(tabs.pages.len(), 2);
    assert_eq!(tabs.current().unwrap().section, Some(2));
    tabs.navigate(false);
    assert_eq!(tabs.active, Some(2));
    tabs.navigate(true);
    assert_eq!(tabs.active, Some(1));
    tabs.close(1);
    assert_eq!(tabs.active, Some(2));
    tabs.close(2);
    assert!(tabs.pages.is_empty() && tabs.active.is_none());
}
#[test]
fn close_all_clears_groups_history_and_saved_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tabs.json");
    let mut tabs = Tabs::load(file.clone());
    for n in 1..=3 {
        tabs.open_note(n, n.to_string());
    }
    tabs.join(1, 2);
    tabs.navigate(false);
    tabs.save(0).unwrap();
    tabs.close_all();
    assert!(tabs.pages.is_empty() && tabs.active.is_none());
    assert!(tabs.pairs.is_empty() && tabs.back.is_empty() && tabs.forward.is_empty());
    tabs.save(0).unwrap();
    assert!(Tabs::load(file).pages.is_empty());
}
#[test]
fn close_others_keeps_clicked_tab_and_unsent_reviews() {
    let mut tabs = Tabs::default();
    tabs.open_note(10, "keep".into());
    tabs.open_note(11, "close".into());
    tabs.push(
        Target::parse("https://github.com/o/r/pull/42").unwrap(),
        None,
        true,
    );
    tabs.review_by_id(3).unwrap().note = "draft".into();
    tabs.close_except(Some(1));
    assert_eq!(tabs.note_id(), Some(10));
    assert_eq!(tabs.pages.len(), 2);
    assert!(tabs.review_by_id(3).unwrap().close_blocked);
}
#[test]
fn close_all_keeps_unsent_and_sending_reviews() {
    let mut tabs = Tabs::default();
    for n in 1..=3 {
        tabs.push(
            Target::parse(&format!("https://github.com/o/r/pull/{n}")).unwrap(),
            None,
            true,
        );
    }
    tabs.review_by_id(1).unwrap().note = "draft".into();
    tabs.review_by_id(2).unwrap().sending = true;
    tabs.close_all();
    assert_eq!(tabs.pages.len(), 2);
    assert_eq!(tabs.review().note, "draft");
    assert!(tabs.reviews().all(|review| review.close_blocked));
}
#[test]
fn reorder_preserves_active_tab_and_history() {
    let mut tabs = Tabs::default();
    for n in 1..=3 {
        tabs.push(
            Target::parse(&format!("https://github.com/o/r/issues/{n}")).unwrap(),
            None,
            false,
        );
    }
    tabs.reorder(1, 3);
    assert_eq!(
        tabs.pages.iter().map(|p| p.id).collect::<Vec<_>>(),
        [2, 3, 1]
    );
    assert_eq!(tabs.active, Some(3));
    tabs.reorder(3, 2);
    assert_eq!(
        tabs.pages.iter().map(|p| p.id).collect::<Vec<_>>(),
        [3, 2, 1]
    );
    tabs.navigate(false);
    assert_eq!(tabs.active, Some(2));
}
#[test]
fn reviews_keep_drafts_separate_and_protect_unsent_work() {
    let mut tabs = Tabs::default();
    let a = Target::parse("https://github.com/o/r/pull/1").unwrap();
    let b = Target::parse("https://github.com/o/r/pull/2").unwrap();
    let item = Some(Arc::new(json!({"title":"First"})));
    tabs.push(a.clone(), item.clone(), false);
    tabs.push(a.clone(), item.clone(), true);
    tabs.review_mut().note = "draft".into();
    tabs.review_mut().file = 4;
    tabs.push(b, Some(Arc::new(json!({"title":"Second"}))), true);
    assert!(tabs.review().note.is_empty());
    tabs.review_by_id(2).unwrap().loaded = true;
    assert!(!tabs.review().loaded);
    assert_eq!(tabs.push(a, item, true), None);
    assert_eq!(tabs.pages.len(), 3);
    assert_eq!(tabs.review().file, 4);
    assert_eq!(tabs.review().note, "draft");
    tabs.close(2);
    assert_eq!(tabs.active, Some(2));
    tabs.review_mut().note.clear();
    tabs.close(2);
    assert!(tabs.review_by_id(2).is_none());
}
#[test]
fn late_responses_cannot_replace_a_new_page() {
    let mut tabs = Tabs::default();
    let target = Target::parse("https://github.com/o/r/issues/3").unwrap();
    tabs.push(target.clone(), None, false);
    tabs.close(1);
    tabs.push(target, None, false);
    assert!(tabs.by_id(1).is_none());
    assert_eq!(tabs.active, Some(2));
}

#[test]
fn draft_edits_and_clears_are_saved_without_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tabs-alice.json");
    let mut t = Tabs::load(path.clone());
    t.push(
        Target::parse("https://github.com/o/r/pull/42").unwrap(),
        None,
        true,
    );
    t.save(0).unwrap();
    let s = t.review_mut();
    s.summary = "Review".into();
    s.decision = 2;
    s.draft_head = "abc".into();
    s.drafts
        .push(json!({"path":"main.rs","body":"Fix","line":2}));
    t.save(0).unwrap();
    let mut restored = Tabs::load(path.clone());
    assert_eq!(restored.review().decision, 2);
    assert_eq!(restored.review().drafts[0]["body"], "Fix");
    assert!(
        !Tabs::load(dir.path().join("tabs-bob.json"))
            .review()
            .unsaved()
    );
    restored.review_mut().summary.clear();
    restored.review_mut().drafts.clear();
    restored.save(0).unwrap();
    assert!(!Tabs::load(path).review().unsaved());
}

#[test]
fn chat_pages_do_not_reserve_tab_slots_or_shift_drop_targets() {
    let mut tabs = Tabs::default();
    tabs.chat(1, "First".into());
    assert_eq!(tabs.strip_pages().count(), 0);
    tabs.open_note(1, "One".into());
    tabs.dedicated_chat(2, "Old session".into());
    tabs.open_note(2, "Two".into());
    assert_eq!(tabs.strip_pages().map(|p| p.id).collect::<Vec<_>>(), [2, 4]);
    tabs.preview(2, 190., 100., 0.);
    tabs.drop_tab(2);
    assert_eq!(tabs.strip_pages().map(|p| p.id).collect::<Vec<_>>(), [4, 2]);
    tabs.join(1, 4);
    assert!(tabs.strip_pair(4).is_none());
    assert_eq!(tabs.strip_pages().count(), 2);
    tabs.close_all();
    assert_eq!(tabs.strip_pages().count(), 0);
    assert_eq!(tabs.chat_id(), Some(1));
}
