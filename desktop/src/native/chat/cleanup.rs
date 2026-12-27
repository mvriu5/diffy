use super::*;

impl Thread {
    fn cleanup_candidate(&self) -> Option<&Tree> {
        let tree = self.tree.as_ref()?;
        let key = format!("{}-{}", self.id, self.generation);
        let path = dirs::data_local_dir()?.join("Diffy/worktrees").join(&key);
        (!self.busy
            && !tree.direct()
            && tree.path == path
            && (tree.branch == format!("codex/diffy-{key}")
                || tree
                    .issue
                    .is_some_and(|number| self.issue_number(&tree.project.name) == Some(number))))
        .then_some(tree)
    }

    fn worktree_pr(&self) -> Option<String> {
        let tree = self.cleanup_candidate()?;
        // A PR mentioned as context does not own the worktree.
        let url = if tree.merge.is_some() {
            &self.target_pr
        } else {
            &self.pr
        };
        let (repo, tail) = context::parse(url)?;
        if !repo.eq_ignore_ascii_case(&tree.project.name) || !tail.starts_with("pull/") {
            return None;
        }
        Some(format!("https://github.com/{repo}/{tail}"))
    }

    pub(super) fn worktree_removed(&mut self) {
        self.tree = None;
        self.review_threads.clear();
        self.live = Default::default();
        self.diff.clear();
        self.pushed.clear();
        self.pr.clear();
        self.generation += 1;
        self.menu = "";
        self.notice = "Worktree removed. The branch was kept.".into();
        self.mode = Mode::Ask;
    }
}

impl Board {
    fn show_cleanup_alert(&mut self, message: &'static str, cx: &mut Context<Self>) {
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_secs(4));
        let task = cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |board, cx| {
                board.cleanup_alert = None;
                cx.notify();
            });
        });
        // Replacing the task cancels the previous alert's timer.
        self.cleanup_alert = Some((message, task));
        cx.notify();
    }

    pub(super) fn delete_chat_with_worktree(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(t) = self.chat.get(id) else { return };
        let managed = t.tree.as_ref().is_some_and(|tree| !tree.direct());
        let candidate = t
            .cleanup_candidate()
            .cloned()
            .map(|tree| (tree, t.pushed.clone()));
        // Persist deletion first. A failed save must leave the entire chat intact.
        match self.chat.delete_thread(id) {
            Ok(true) => {
                self.replace_shared_chat(id);
                self.tabs.close_chat(id);
            }
            Ok(false) => return,
            Err(_) => {
                self.error = Some("Could not delete chat history.");
                return;
            }
        }
        if let Some((tree, pushed)) = candidate {
            self.cleanup_tree(id, tree, pushed, true, cx);
        } else if managed {
            self.show_cleanup_alert(
                "Chat deleted. Could not verify worktree ownership. Files kept.",
                cx,
            );
        }
    }

    pub(crate) fn cleanup_merged_pr(&mut self, url: &str, cx: &mut Context<Self>) {
        let ids: Vec<_> = self
            .chat
            .store
            .threads
            .iter()
            .filter(|t| {
                t.worktree_pr()
                    .is_some_and(|pr| pr.eq_ignore_ascii_case(url))
            })
            .map(|t| t.id)
            .collect();
        for id in ids {
            let t = self.chat.get_mut(id).unwrap();
            let tree = t.tree.clone().unwrap();
            let pushed = t.pushed.clone();
            t.busy = true;
            self.cleanup_tree(id, tree, pushed, false, cx);
        }
    }

    fn cleanup_tree(
        &mut self,
        id: u64,
        tree: Tree,
        pushed: String,
        deleted: bool,
        cx: &mut Context<Self>,
    ) {
        let owner = self.chat.file.clone();
        let task = cx.background_spawn(async move { tree.cleanup(&pushed) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.chat.file != owner {
                    return;
                }
                if deleted {
                    if result.is_err() {
                        b.show_cleanup_alert(
                            "Chat deleted. Worktree kept because Diffy could not safely remove it.",
                            cx,
                        );
                    }
                } else if let Some(t) = b.chat.get_mut(id) {
                    t.busy = false;
                    match result {
                        Ok(()) => {
                            t.worktree_removed();
                            b.tabs.close_changes(id);
                            b.save_chat_now();
                        }
                        Err(reason) => t.notice = format!("PR merged. Worktree kept. {reason}"),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Dashboard searches omit closed PRs. Verify merges explicitly, including
    // PRs merged outside Diffy while the app was offline.
    pub(crate) fn check_chat_merges(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if self
            .chat
            .last_merge_check
            .is_some_and(|at| at.elapsed().as_secs() < 300)
        {
            return;
        }
        let mut urls: Vec<_> = self
            .chat
            .store
            .threads
            .iter()
            .filter_map(Thread::worktree_pr)
            .collect();
        if urls.is_empty() {
            return;
        }
        urls.sort_unstable();
        urls.dedup();
        self.chat.last_merge_check = Some(std::time::Instant::now());
        let owner = api.clone();
        let task = cx.background_spawn(async move {
            let mut merged = Vec::new();
            for batch in urls.chunks(40) {
                let mut query = String::from("query {");
                for (i, url) in batch.iter().enumerate() {
                    let literal = serde_json::Value::String(url.clone());
                    query.push_str(&format!(
                        " p{i}:resource(url:{literal}){{... on PullRequest{{merged url}}}}"
                    ));
                }
                query.push('}');
                let Ok(response) = api.json("/graphql", Some(json!({"query":query}))) else {
                    break;
                };
                for (i, url) in batch.iter().enumerate() {
                    let pr = &response["data"][format!("p{i}")];
                    if pr["merged"] == true && text(pr, "url").eq_ignore_ascii_case(url) {
                        merged.push(url.clone());
                    }
                }
            }
            merged
        });
        cx.spawn(async move |this, cx| {
            let merged = task.await;
            let _ = this.update(cx, |b, cx| {
                if b.api.as_ref().is_some_and(|a| Arc::ptr_eq(a, &owner)) {
                    for url in merged {
                        b.cleanup_merged_pr(&url, cx);
                    }
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_idle_owned_trees_with_their_own_pr_are_candidates() {
        let project = Project {
            name: "example/test".into(),
            path: "source".into(),
        };
        let url = "https://github.com/example/test/pull/42";
        let mut t = Thread {
            id: 17,
            links: vec![url.into()],
            tree: Some(Tree {
                issue: None,
                project,
                path: dirs::data_local_dir().unwrap().join("Diffy/worktrees/17-0"),
                branch: "codex/diffy-17-0".into(),
                base: "main".into(),
                start: "sha".into(),
                merge: None,
                local_merge: None,
            }),
            ..Default::default()
        };
        assert!(t.cleanup_candidate().is_some());
        assert!(t.worktree_pr().is_none());
        t.pr = url.into();
        assert_eq!(t.worktree_pr().as_deref(), Some(url));
        t.busy = true;
        assert!(t.cleanup_candidate().is_none());
        t.busy = false;
        t.pr = "https://github.com/other/test/pull/42".into();
        assert!(t.worktree_pr().is_none());
        t.origin_issue = "https://github.com/example/test/issues/452".into();
        t.tree.as_mut().unwrap().branch = "feature/452-login".into();
        assert!(t.cleanup_candidate().is_none());
        t.tree.as_mut().unwrap().issue = Some(452);
        assert!(t.cleanup_candidate().is_some());
        t.tree.as_mut().unwrap().path = "unrelated".into();
        assert!(t.cleanup_candidate().is_none());
        t.worktree_removed();
        assert!(t.tree.is_none() && t.pr.is_empty() && t.generation == 1);
        assert_eq!(t.mode, Mode::Ask);
    }
}
