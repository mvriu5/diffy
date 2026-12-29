use super::*;
use std::cmp::Reverse;

pub(super) struct Group<'a> {
    pub(super) key: String,
    pub(super) title: String,
    pub(super) threads: Vec<&'a Thread>,
    pub(super) archive: bool,
}

impl Thread {
    pub(super) fn touch(&mut self) {
        self.activity_at = Some(jiff::Timestamp::now().as_microsecond());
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

    pub(super) fn project_key(&self) -> Option<String> {
        self.sidebar_group
            .clone()
            .or_else(|| {
                self.group_path()
                    .map(|path| format!("path:{}", path.display()))
            })
            .filter(|key| key != "general")
    }

    pub(super) fn group_path(&self) -> Option<&Path> {
        // A worktree belongs with its checkout, not in its own group.
        self.tree
            .as_ref()
            .map(|tree| &tree.project)
            .or(self.project.as_ref())
            .map(|p| p.path.as_path())
            .or(self.folder.as_deref())
    }
}

pub(super) fn is_project(key: &str) -> bool {
    key.starts_with("path:") || key.starts_with("project:")
}

impl State {
    pub(super) fn add_sidebar_project(&mut self, name: &str, folder: Option<&Path>) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a project name.");
        }
        let key = if let Some(path) = folder {
            repositories::check_folder(path)?;
            let key = format!(
                "path:{}",
                path.to_str()
                    .ok_or("Choose a folder with a valid Unicode path.")?
            );
            if self.chat_groups().iter().any(|g| g.key == key) {
                return Err("This folder already has a project.");
            }
            key
        } else {
            let mut id = self.store.rail.projects.len();
            while self
                .store
                .rail
                .projects
                .contains_key(&format!("project:{id}"))
            {
                id += 1;
            }
            format!("project:{id}")
        };
        let prefs = &mut self.store.rail;
        let style = prefs.projects.entry(key.clone()).or_default();
        style.name = name.to_owned();
        style.explicit = true;
        style.removed = false;
        prefs.toggled.remove(&key);
        prefs.order.retain(|k| k != &key);
        prefs.order.insert(0, key);
        Ok(())
    }

    pub(crate) fn last_chat_id(&self) -> Option<u64> {
        self.store
            .threads
            .iter()
            .filter(|t| !t.temporary && !t.archived)
            .min_by_key(|t| Reverse(t.activity_at))
            .map(|t| t.id)
    }

    pub(super) fn move_sidebar_chat(&mut self, id: u64, target: &str) -> bool {
        if !self
            .move_targets()
            .iter()
            .any(|g| !g.archive && g.key == target)
        {
            return false;
        }
        let Some(chat) = self.get_mut(id) else {
            return false;
        };
        chat.sidebar_group = Some(target.to_owned());
        chat.set_archived(false);
        self.store.rail.toggled.remove(target);
        self.rail.reveal.set(Some(id));
        true
    }

    pub(super) fn reorder_projects(&mut self, source: &str, target: &str) -> bool {
        let mut order: Vec<_> = self
            .chat_groups()
            .into_iter()
            .filter(|g| is_project(&g.key))
            .map(|g| g.key)
            .collect();
        let (Some(from), Some(to)) = (
            order.iter().position(|k| k == source),
            order.iter().position(|k| k == target),
        ) else {
            return false;
        };
        if from == to {
            return false;
        }
        let key = order.remove(from);
        order.insert(to, key);
        self.store.rail.order = order;
        true
    }

    pub(super) fn chat_groups(&self) -> Vec<Group<'_>> {
        self.groups(false)
    }

    pub(super) fn move_targets(&self) -> Vec<Group<'_>> {
        self.groups(true)
    }

    fn groups(&self, include_original_folders: bool) -> Vec<Group<'_>> {
        let mut chats: Vec<_> = self.store.threads.iter().filter(|t| !t.temporary).collect();
        // Stable ordering preserves the saved list for chats that predate
        // timestamps. The first chat in each group also sets the group order.
        chats.sort_by_key(|t| Reverse(t.activity_at));
        let prefs = &self.store.rail;
        let mut groups = Vec::new();
        let mut buckets = HashMap::<String, Vec<&Thread>>::new();
        let mut names = HashMap::new();
        let mut keys = Vec::new();
        let mut archived = Vec::new();
        let mut general = Vec::new();
        // Keep families together even if workers have their own PR worktrees.
        // Missing or archived parents must never hide an active conversation.
        let by_id: HashMap<_, _> = chats.iter().map(|&t| (t.id, t)).collect();
        let mut children = HashMap::<u64, Vec<&Thread>>::new();
        let mut roots = Vec::new();
        for &chat in &chats {
            if let Some(parent) = chat.parent.as_ref().and_then(|p| by_id.get(&p.id))
                && parent.archived == chat.archived
            {
                children.entry(parent.id).or_default().push(chat);
            } else {
                roots.push(chat);
            }
        }
        let mut seen = std::collections::HashSet::new();
        // A second pass also recovers malformed cycles in persisted data.
        for chat in roots.into_iter().chain(chats) {
            if seen.contains(&chat.id) {
                continue;
            }
            let mut family = Vec::new();
            let mut stack = vec![chat];
            while let Some(t) = stack.pop() {
                if seen.insert(t.id) {
                    family.push(t);
                    stack.extend(children.remove(&t.id).unwrap_or_default().into_iter().rev());
                }
            }
            if chat.archived {
                archived.extend(family);
                continue;
            }
            // Empty source folders remain valid move destinations, not sidebar rows.
            if let Some(path) = chat.group_path() {
                let key = format!("path:{}", path.display());
                if !chat.scope().is_empty() {
                    names.insert(key.clone(), chat.scope());
                }
                if include_original_folders
                    && chat.sidebar_group.is_some()
                    && !buckets.contains_key(&key)
                {
                    keys.push(key.clone());
                    buckets.insert(key, Vec::new());
                }
            }
            if let Some(key) = chat.project_key()
                && !prefs.projects.get(&key).is_some_and(|s| s.removed)
            {
                if !buckets.contains_key(&key) {
                    keys.push(key.clone());
                }
                buckets.entry(key).or_default().extend(family);
            } else {
                general.extend(family);
            }
        }
        for (key, style) in &prefs.projects {
            if style.explicit && !style.removed && !buckets.contains_key(key) {
                keys.push(key.clone());
            }
        }
        // Repository registration alone must never create a chat project.
        for (name, path) in self.local_projects() {
            let key = format!("path:{}", path.display());
            if buckets.contains_key(&key) {
                names.insert(key, name);
            }
        }
        let ranks: HashMap<_, _> = prefs
            .order
            .iter()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect();
        keys.sort_by_key(|key| ranks.get(key).copied().unwrap_or(usize::MAX));
        for key in keys {
            let style = prefs.projects.get(&key);
            if style.is_some_and(|s| s.removed) {
                continue;
            }
            if !is_project(&key) {
                continue;
            }
            let path = key.strip_prefix("path:").unwrap_or("Project");
            let title = style
                .filter(|s| !s.name.is_empty())
                .map(|s| s.name.as_str())
                .or_else(|| names.get(&key).copied())
                .unwrap_or_else(|| {
                    Path::new(path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(path)
                })
                .to_owned();
            let threads = buckets.remove(&key).unwrap_or_default();
            groups.push(Group {
                key,
                title,
                threads,
                archive: false,
            });
        }
        if !general.is_empty() || !groups.is_empty() {
            groups.push(Group {
                key: "general".into(),
                title: "Chats".into(),
                threads: general,
                archive: false,
            });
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
    fn families_stay_together_across_worktrees_and_survive_archiving() {
        let mut state = State::default();
        let mut child = chat(2, Some(4), Some("worker"));
        child.parent = Some(delegation::Parent { id: 1, turn: 0 });
        let mut nested = chat(3, Some(5), None);
        nested.parent = Some(delegation::Parent { id: 2, turn: 0 });
        state.store.threads = vec![nested, child, chat(1, Some(1), Some("root"))];
        let groups = state.chat_groups();
        assert_eq!(groups[0].title, "root");
        assert_eq!(
            groups[0].threads.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        state.get_mut(1).unwrap().archived = true;
        let groups = state.chat_groups();
        assert_eq!(
            groups[0].threads.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert!(groups.last().unwrap().archive);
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
        let groups = state.chat_groups();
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
        assert!(state.chat_groups().last().unwrap().archive);
    }

    #[test]
    fn registered_repositories_only_appear_when_used_by_chats() {
        let mut state = State::default();
        for path in ["unused", "used", "archived"] {
            state.store.projects.push(Project {
                name: format!("org/{path}"),
                path: path.into(),
            });
        }
        assert!(state.chat_groups().is_empty());
        state.store.threads = vec![chat(1, None, Some("used")), chat(2, None, Some("archived"))];
        state.get_mut(2).unwrap().set_archived(true);
        state.store.rail.order = vec!["path:unused".into()];
        let groups = state.chat_groups();
        assert_eq!(
            groups.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            ["org/used", "Chats", "Archived"]
        );
        assert!(state.move_sidebar_chat(1, "general"));
        assert!(
            state
                .chat_groups()
                .iter()
                .all(|g| !g.key.starts_with("path:"))
        );
        assert!(!state.move_sidebar_chat(1, "path:unused"));
        assert!(state.move_sidebar_chat(1, "path:used"));
        assert_eq!(state.chat_groups()[0].title, "org/used");
    }

    #[test]
    fn projects_precede_recent_general_chats_and_removal_preserves_context() {
        let mut state = State::default();
        state.store.threads = vec![chat(1, Some(9), None), chat(2, Some(1), Some("app"))];
        let key = "path:app".to_owned();
        state
            .store
            .rail
            .projects
            .entry(key.clone())
            .or_default()
            .name = "Studio".into();
        assert_eq!(state.chat_groups()[0].title, "Studio");
        state.store.rail.projects.get_mut(&key).unwrap().removed = true;
        let groups = state.chat_groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].key, "general");
        assert_eq!(groups[0].threads[1].project_key(), Some(key));
    }

    #[test]
    fn moves_and_order_survive_reload_without_changing_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chats.json");
        let mut state = State::load(file.clone());
        state.store.threads = vec![
            chat(1, Some(3), Some("one")),
            chat(2, Some(2), Some("two")),
            chat(3, Some(1), None),
        ];
        assert!(state.reorder_projects("path:two", "path:one"));
        assert!(!state.reorder_projects("general", "path:one"));
        assert!(state.move_sidebar_chat(1, "path:two"));
        assert!(state.move_sidebar_chat(3, "path:one"));
        assert!(!state.move_sidebar_chat(3, "archive"));
        state.save().unwrap();
        drop(state);
        let mut state = State::load(file);
        let groups = state.chat_groups();
        assert_eq!(groups[0].key, "path:two");
        assert_eq!(
            groups[0].threads[0].folder.as_deref(),
            Some(Path::new("one"))
        );
        assert_eq!(groups[1].threads[0].id, 3);
        assert_eq!(groups[2].title, "Chats");
        assert!(state.move_sidebar_chat(1, "general"));
        assert_eq!(state.chat_groups()[2].threads[0].id, 1);
    }

    #[test]
    fn temporary_and_active_chats_cannot_be_archived() {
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
