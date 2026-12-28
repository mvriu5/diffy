use super::*;

// Only inspect the current message. History and attached content cannot grant access.
fn words(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn mentions_publish(text: &str) -> bool {
    words(text).split_whitespace().any(|w| {
        matches!(
            w,
            "commit"
                | "committe"
                | "commite"
                | "committen"
                | "push"
                | "pushe"
                | "pushen"
                | "publish"
        )
    })
}

fn infer(text: &str) -> Mode {
    let normalized = words(text);
    let s = normalized
        .strip_prefix("bitte ")
        .or_else(|| normalized.strip_prefix("please "))
        .unwrap_or(&normalized);
    let first = s.split_whitespace().next().unwrap_or("");
    let contains = |phrases: &[&str]| phrases.iter().any(|p| s.contains(p));
    if contains(&[
        "nur lesen",
        "ohne etwas zu ändern",
        "ohne etwas zu verändern",
        "schreibgeschützt",
        "noch nicht umsetzen",
        "nur anschauen",
        "keinen code",
        "nur eine frage",
        "do not change",
        "do not modify",
        "don t edit",
        "möchte wissen",
        "würde gerne wissen",
        "möchte verstehen",
        "nur prüfen",
        "ohne änderungen",
        "nichts verändern",
        "no changes",
        "just explain",
        "lesemodus",
        "read only",
        "keine änderungen",
        "nichts ändern",
        "nicht ändern",
        "nicht umsetzen",
        "do not edit",
        "don t change",
        "without modifying",
        "nur erklären",
        "can i ",
        "can you tell",
        "möchte nur",
        "could i ",
        "kannst du erklären",
        "kannst du mir erklären",
        "can you explain",
        "nur analysieren",
    ]) {
        return Mode::Ask;
    }
    if matches!(first, "plan" | "plane" | "planung")
        || contains(&[
            "einen plan",
            "einen umsetzungsplan",
            "nur planen",
            "erst planen",
            "a plan",
            "implementation plan",
        ])
    {
        return Mode::Plan;
    }
    #[rustfmt::skip]
    const QUESTIONS: &[&str] = &[
        "diagnose", "wie", "was", "warum", "wieso", "wo", "welche",
        "ist", "kann", "sind", "hast", "hat", "gibt", "wäre",
        "sollte", "erkläre", "erklär", "analysiere", "zeige", "zeig", "bewerte",
        "lies", "how", "what", "why", "where", "which", "is",
        "should", "explain", "review", "describe", "show", "identify", "analyze",
        "did", "does", "nicht", "kein", "keine", "nein", "no",
        "stop",
    ];
    if QUESTIONS.contains(&first) || s.starts_with("do not ") || s.starts_with("don t ") {
        return Mode::Ask;
    }
    #[rustfmt::skip]
    const ACTIONS: &[&str] = &[
        "bau", "baue", "bauen", "implementiere", "implementieren", "umsetzen", "setze",
        "setz", "erstelle", "erstell", "erstellen", "ändere", "änder", "ändern",
        "anpassen", "passe", "pass", "entferne", "entfern", "entfernen", "lösche",
        "löschen", "füge", "hinzufügen", "behebe", "beheben", "korrigiere", "repariere",
        "aktualisiere", "ersetze", "installiere", "verschiebe", "starte", "teste", "testen",
        "mach", "mache", "fixe", "überarbeite", "implement", "build", "create",
        "make", "add", "edit", "change", "update", "replace", "remove",
        "delete", "fix", "refactor", "install", "run", "merge", "resolve",
        "rename", "move", "apply", "deploy", "rebuild", "revert", "upgrade",
        "write", "test",
    ];
    let action = s.split_whitespace().any(|w| ACTIONS.contains(&w));
    if action
        || (mentions_publish(s)
            && !contains(&[
                "nicht pushen",
                "nicht committen",
                "do not push",
                "don t push",
            ]))
        || contains(&[
            "ich möchte",
            "ich hätte gerne",
            "ich würde gerne",
            "sollte",
            "fortfahren",
            "weiter so",
            "weiter machen",
            "weitermachen",
            "soll die",
            "soll der",
            "soll das",
            "brauchen wir",
            "soll sein",
            "mach weiter",
            "go ahead",
            "do it",
            "let s",
            "i want you to",
        ])
    {
        Mode::Agent
    } else {
        Mode::Ask
    }
}

impl Thread {
    pub(super) fn can_edit(&self) -> bool {
        self.workspace_root().is_some()
            && !self.temporary
            && !self.researcher
            && self.schedule.is_none()
            && !self.tree.as_ref().is_some_and(Tree::direct)
    }

    pub(super) fn message_mode(&self, prompt: &str) -> Mode {
        if self.schedule.is_some() || self.researcher || self.temporary {
            return Mode::Ask;
        }
        // Dedicated review, comparison and delegated tasks have their own execution contract.
        if self.agent_review
            || self.delegated
            || self.comparison.is_some()
            || self.resolve_conflicts
        {
            return self.mode;
        }
        if self.compare_model.is_some() && self.can_edit() {
            return Mode::Agent;
        }
        match infer(prompt) {
            Mode::Agent if !self.can_edit() => Mode::Ask,
            mode => mode,
        }
    }
}

#[test]
fn routes_current_request_within_workspace_limits() {
    let mut t = Thread::default();
    assert_eq!(t.message_mode("Implement the change"), Mode::Ask);
    t.folder = Some("repo".into());
    for (prompt, mode) in [
        ("Wie kann ich auf main pushen?", Mode::Ask),
        ("Im Lesemodus bleiben", Mode::Ask),
        ("Erstelle einen Plan für den Umbau", Mode::Plan),
        ("Plan a migration", Mode::Plan),
        (
            "Ja, jetzt alles umsetzen, testen und auf main pushen",
            Mode::Agent,
        ),
        ("baue lokal neu", Mode::Agent),
        ("Implementiere die Änderung, aber nicht pushen", Mode::Agent),
        ("Bitte nicht pushen", Mode::Ask),
        ("Wie funktioniert git push?", Mode::Ask),
        (
            "Ich möchte wissen, wie ich die Datei ändern kann.",
            Mode::Ask,
        ),
        ("Check the build, do not modify any files.", Mode::Ask),
        ("Can you fix the button?", Mode::Agent),
        ("Explain how to build it", Mode::Ask),
    ] {
        assert_eq!(t.message_mode(prompt), mode, "{prompt}");
    }
    t.temporary = true;
    assert_eq!(t.message_mode("commit and push"), Mode::Ask);
}
