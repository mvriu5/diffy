use super::*;

pub(super) struct IssueBranch {
    pub url: String,
    pub number: u64,
    pub name: String,
}

fn bug_word(word: &str) -> bool {
    matches!(
        word,
        "bug" | "bugfix" | "fix" | "hotfix" | "regression" | "defect" | "fehler" | "fehlerbehebung"
    )
}

fn words(title: &str) -> String {
    let mut slug = String::new();
    for c in title.to_lowercase().chars() {
        match c {
            'a'..='z' | '0'..='9' => slug.push(c),
            'ä' => slug.push_str("ae"),
            'ö' => slug.push_str("oe"),
            'ü' => slug.push_str("ue"),
            'ß' => slug.push_str("ss"),
            _ if !slug.is_empty() && !slug.ends_with('-') => slug.push('-'),
            _ => {}
        }
    }
    slug
}

impl IssueBranch {
    pub fn from_issue(url: String, number: u64, title: &str, data: &V) -> Self {
        let slug = words(title);
        let mut parts = slug.split('-').filter(|s| !s.is_empty()).peekable();
        let kind = words(text(&data["type"], "name"));
        let bug = bug_word(&kind)
            || nodes(&data["labels"]).iter().any(|label| {
                let name = label.as_str().unwrap_or_else(|| text(label, "name"));
                words(name).split('-').any(bug_word)
            })
            || parts.clone().any(|word| {
                bug_word(word)
                    || matches!(
                        word,
                        "broken" | "crash" | "crashes" | "fails" | "failing" | "kaputt" | "absturz"
                    )
            })
            || slug.contains("funktioniert-nicht")
            || slug.contains("does-not-work")
            || slug.contains("doesn-t-work");
        let prefix = if bug { "fix" } else { "feature" };
        let mut name = format!("{prefix}/{number}");
        let id = number.to_string();
        while parts.peek().is_some_and(|s| {
            *s == id
                || matches!(
                    *s,
                    "bug" | "fix" | "bugfix" | "hotfix" | "feat" | "feature" | "fehler"
                )
        }) {
            parts.next();
        }
        let mut tail = parts.collect::<Vec<_>>().join("-");
        tail.truncate(72);
        let tail = tail.trim_end_matches('-');
        if !tail.is_empty() {
            name.push('-');
            name.push_str(tail);
        }
        Self { url, number, name }
    }

    pub fn update(&mut self, data: &V) {
        let title = text(data, "title");
        if !title.trim().is_empty() && !data["pull_request"].is_object() {
            *self = Self::from_issue(self.url.clone(), self.number, title, data);
        }
    }
}

impl Thread {
    pub(super) fn issue_branch(&self, project: &Project) -> Option<IssueBranch> {
        let (number, title) = self.issue_info(&project.name)?;
        if title.is_empty() {
            return None;
        }
        Some(IssueBranch::from_issue(
            self.origin_issue.clone(),
            number,
            title,
            &V::Null,
        ))
    }

    pub(super) fn legacy_issue_branch(&self) -> Option<IssueBranch> {
        let tree = self.tree.as_ref()?;
        if !self.pushed.is_empty()
            || !self.pr.is_empty()
            || !self.target_pr.is_empty()
            || tree.direct()
            || tree.merge.is_some()
            || tree.merging()
            || tree.branch != format!("codex/gitboard-{}-{}", self.id, self.generation)
        {
            return None;
        }
        self.issue_branch(&tree.project)
    }
}

#[test]
fn branch_names_use_issue_metadata_and_git_safe_titles() {
    let name =
        |title: &str, data: V| IssueBranch::from_issue(String::new(), 452, title, &data).name;
    assert_eq!(
        name("Test login and recovery pages", V::Null),
        "feature/452-test-login-and-recovery-pages"
    );
    assert_eq!(
        name("Fix: #452 Login / Timeout!", V::Null),
        "fix/452-login-timeout"
    );
    assert_eq!(
        name("Login", json!({"labels":[{"name":"Type: Bug"}]})),
        "fix/452-login"
    );
    assert_eq!(
        name("Login", json!({"type":{"name":"Bug"}})),
        "fix/452-login"
    );
    assert_eq!(
        name("Feature: Größe ändern", V::Null),
        "feature/452-groesse-aendern"
    );
    assert_eq!(name("../@{~:?*", V::Null), "feature/452");
    assert_eq!(
        name("Debug fixtures", V::Null),
        "feature/452-debug-fixtures"
    );
    assert!(name(&"x".repeat(300), V::Null).len() < 90);
}

#[test]
fn build_uses_issue_title_even_if_the_chat_is_renamed() {
    let url = "https://github.com/example/test/issues/452";
    let mut t = State::default()
        .issue_thread(url, "Test login and recovery pages")
        .unwrap();
    t.title = "Renamed".into();
    let project = Project {
        name: "example/test".into(),
        path: "repo".into(),
    };
    let mut branch = t.issue_branch(&project).unwrap();
    assert_eq!(branch.name, "feature/452-test-login-and-recovery-pages");
    branch.update(&json!({"title":"Recovery timeout","labels":["bug"]}));
    assert_eq!(branch.name, "fix/452-recovery-timeout");
    let other = Project {
        name: "other/test".into(),
        ..project
    };
    assert!(t.issue_branch(&other).is_none());
}
