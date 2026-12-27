use super::*;
use std::{cell::RefCell, cmp::Reverse};

pub(super) struct Group<'a> {
    pub(super) key: String,
    pub(super) title: String,
    pub(super) threads: Vec<&'a Thread>,
    pub(super) archive: bool,
}

// Completed turns are immutable. Keep the last result, not a second copy of
// every transcript, while the sidebar is redrawn during a live response.
#[derive(Default)]
pub(super) struct Search(RefCell<Option<(Arc<str>, usize, bool)>>);

impl Thread {
    pub(super) fn touch(&mut self) {
        self.activity_at = Some(jiff::Timestamp::now().as_microsecond());
        self.rail_search.0.get_mut().take();
    }

    pub(super) fn can_archive(&self) -> bool {
        !self.temporary
            && !self.busy
            && !self.waiting()
            && !self.sending_review()
            && (self.batch.is_none() || self.needs_attention)
    }

    pub(super) fn set_archived(&mut self, archived: bool) {
        if !archived || self.can_archive() {
            self.archived = archived;
        }
    }

    pub(crate) fn mark_read(&mut self) -> bool {
        std::mem::take(&mut self.unread)
    }

    fn matches_chat(&self, query: &Arc<str>) -> bool {
        if query.is_empty() || self.title.to_lowercase().contains(query.as_ref()) {
            return true;
        }
        let mut search = self.rail_search.0.borrow_mut();
        if let Some((last, count, matched)) = search.as_ref()
            && last == query
            && *count == self.turns.len()
        {
            return *matched;
        }
        let matched = self
            .turns
            .iter()
            .any(|turn| turn.text.to_lowercase().contains(query.as_ref()));
        *search = Some((query.clone(), self.turns.len(), matched));
        matched
    }

    fn group_path(&self) -> Option<&Path> {
        // A worktree belongs with its checkout, not in its own group.
        self.tree
            .as_ref()
            .map(|tree| &tree.project)
            .or(self.project.as_ref())
            .map(|p| p.path.as_path())
            .or(self.folder.as_deref())
    }
}

impl State {
    pub(crate) fn last_chat_id(&self) -> Option<u64> {
        self.store
            .threads
            .iter()
            .filter(|t| !t.archived)
            .min_by_key(|t| Reverse(t.activity_at))
            .map(|t| t.id)
    }

    pub(super) fn chat_groups(&self, query: &str) -> Vec<Group<'_>> {
        let query: Arc<str> = query.trim().to_lowercase().into();
        let mut chats: Vec<_> = self
            .store
            .threads
            .iter()
            .filter(|t| t.matches_chat(&query))
            .collect();
        // Stable ordering preserves the saved list for chats that predate
        // timestamps. The first chat in each group also sets the group order.
        chats.sort_by_key(|t| Reverse(t.activity_at));
        let mut groups = Vec::new();
        let mut positions = HashMap::new();
        let mut archived = Vec::new();
        for chat in chats {
            if chat.archived {
                archived.push(chat);
                continue;
            }
            let path = chat.group_path();
            let index = positions.entry(path).or_insert_with(|| {
                let (key, title) = match path {
                    Some(path) => {
                        let name = if chat.scope().is_empty() {
                            path.file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy()
                                .into_owned()
                        } else {
                            chat.scope().to_owned()
                        };
                        (format!("path:{}", path.display()), name)
                    }
                    None => ("general".into(), "No project".into()),
                };
                groups.push(Group {
                    key,
                    title,
                    threads: Vec::new(),
                    archive: false,
                });
                groups.len() - 1
            });
            groups[*index].threads.push(chat);
        }
        if !archived.is_empty() {
            groups.push(Group {
                key: "archive".into(),
                title: "Archived".into(),
                threads: archived,
                archive: true,
            });
        }
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(id: u64, at: Option<i64>, folder: Option<&str>) -> Thread {
        Thread {
            id,
            activity_at: at,
            folder: folder.map(PathBuf::from),
            ..Default::default()
        }
    }

    #[test]
    fn chats_and_groups_follow_activity_without_reordering_legacy_history() {
        let mut state = State::default();
        let mut project = chat(6, Some(4), None);
        project.project = Some(Project {
            name: "org/project".into(),
            path: "checkout".into(),
        });
        state.store.threads = vec![
            chat(2, None, None),
            chat(9, None, None),
            chat(5, Some(3), Some("a/work")),
            project,
            chat(3, Some(2), Some("b/work")),
            chat(4, Some(6), Some("a/work")),
        ];
        let groups = state.chat_groups("");
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[0].title, "work");
        assert_eq!(groups[0].threads[0].id, 4);
        assert_eq!(groups[0].threads[1].id, 5);
        assert_eq!(groups[1].title, "org/project");
        assert_eq!(groups[2].title, "work");
        assert_ne!(groups[0].key, groups[2].key);
        assert_eq!(groups[3].key, "general");
        assert_eq!(groups[3].threads[0].id, 2);
        assert_eq!(groups[3].threads[1].id, 9);
        assert_eq!(state.last_chat_id(), Some(4));
        state.get_mut(4).unwrap().set_archived(true);
        assert_eq!(state.last_chat_id(), Some(6));
        assert!(state.chat_groups("").last().unwrap().archive);
    }

    #[test]
    fn search_tracks_title_edits_and_new_turns_including_archived_chats() {
        let mut state = State::default();
        let mut t = chat(1, None, None);
        t.title = "Überblick".into();
        state.store.threads.push(t);
        assert_eq!(state.chat_groups("  ÜBER ").len(), 1);
        state.get_mut(1).unwrap().title = "New name".into();
        assert!(state.chat_groups("über").is_empty());
        let t = state.get_mut(1).unwrap();
        t.turns.push(Turn::request("Übersetzung".into(), &[], &[]));
        t.set_archived(true);
        assert_eq!(state.last_chat_id(), None);
        assert!(state.chat_groups("über")[0].archive);
        assert!(state.chat_groups("other").is_empty());
        assert!(state.chat_groups("other").is_empty());
    }

    #[test]
    fn temporary_and_active_chats_remain_visible() {
        let mut t = chat(1, None, None);
        t.temporary = true;
        t.set_archived(true);
        assert!(!t.archived);
        t.temporary = false;
        t.busy = true;
        t.set_archived(true);
        assert!(!t.archived);
        t.busy = false;
        t.pending_input = true;
        t.set_archived(true);
        assert!(!t.archived);
    }

    #[test]
    fn activity_archive_and_read_state_persist_per_profile() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("chat.json");
        let mut state = State::load(file.clone());
        let mut t = chat(1, None, None);
        t.touch();
        let timestamp = t.activity_at.unwrap();
        t.set_archived(true);
        t.unread = true;
        state.store.threads.push(t);
        state.save().unwrap();
        drop(state);
        let mut state = State::load(file.clone());
        let t = state.get_mut(1).unwrap();
        assert_eq!(t.activity_at, Some(timestamp));
        assert!(t.archived && t.mark_read());
        assert!(!t.mark_read());
        t.set_archived(false);
        state.save().unwrap();
        drop(state);
        let state = State::load(file);
        let t = state.get(1).unwrap();
        assert!(!t.archived && !t.unread);
        assert_eq!(t.activity_at, Some(timestamp));
    }
}
