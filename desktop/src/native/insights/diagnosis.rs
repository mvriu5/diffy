fn classify(line: &str) -> Option<(&'static str, &'static str)> {
    let lower = line.to_ascii_lowercase();
    let rules: &[(&[&str], &str, &str)] = &[
        (
            &["no space left on device", "enospc"],
            "Disk full",
            "Check runner disk usage and clear unused build caches.",
        ),
        (
            &["out of memory", "heap limit", "oomkilled", "exit code 137"],
            "Possible memory pressure",
            "Check the runner memory limit and reduce parallel jobs.",
        ),
        (
            &[
                "permission denied",
                "resource not accessible by integration",
                "http 403",
                "unauthorized",
            ],
            "Access denied",
            "Check workflow permissions and credential availability for this event.",
        ),
        (
            &[
                "econnreset",
                "etimedout",
                "timed out",
                "temporary failure in name resolution",
            ],
            "Network or timeout",
            "Check the endpoint and runner connectivity before retrying.",
        ),
        (
            &[
                "lockfile",
                "lock file needs to be updated",
                "eresolve",
                "cannot find module",
                "modulenotfounderror",
                "command not found",
            ],
            "Dependency or tooling",
            "Compare runtime versions, install steps and the committed lockfile.",
        ),
        (
            &[
                "assertionerror",
                "assertion failed",
                "panicked at",
                "test result: failed",
                "expected:",
                "fail  ",
                "failed tests",
            ],
            "Test failure",
            "Run the named test locally and inspect the first assertion.",
        ),
        (
            &[
                "error ts",
                "error[e",
                "syntaxerror",
                "cannot find symbol",
                "could not compile",
            ],
            "Compilation error",
            "Fix the first compiler diagnostic before investigating downstream errors.",
        ),
        (
            &["eslint", "clippy::", "would reformat", "formatting issues"],
            "Lint or formatting",
            "Run the same lint or format command locally and review the diff.",
        ),
    ];
    rules
        .iter()
        .find(|(keys, _, _)| keys.iter().any(|k| lower.contains(k)))
        .map(|(_, title, hint)| (*title, *hint))
}
pub(super) fn report(logs: &str) -> String {
    let mut report = String::from("Local analysis · likely causes from filtered job excerpts");
    for job in logs
        .split("\n\nJob ")
        .filter(|s| !s.trim().is_empty())
        .take(5)
    {
        let mut lines = job.lines();
        let name = lines.next().unwrap_or("").trim_start_matches("Job ");
        let evidence = lines
            .clone()
            .find_map(|line| classify(line).map(|c| (line, c)));
        let (line, (title, hint)) = evidence.unwrap_or_else(|| {
            (
                lines
                    .find(|l| l.to_ascii_lowercase().contains("error"))
                    .unwrap_or("No diagnostic line found."),
                (
                    "Unclassified failure",
                    "Inspect the first failing step and its complete log.",
                ),
            )
        });
        let safe = |s: &str| {
            s.chars()
                .take(300)
                .map(|c| if c == '`' || c.is_control() { ' ' } else { c })
                .collect::<String>()
        };
        report.push_str(&format!(
            "\n\n**{title}** · `{}`\n\n`{}`\n\n{hint}",
            safe(name),
            safe(line)
        ));
    }
    report
}
#[test]
fn distinguishes_jobs_and_ignores_exit_wrapper() {
    let r = report(
        "Job build\nerror[E0308]: mismatched types\nexit code 1\n\nJob tests\nAssertionError: expected 2",
    );
    assert!(r.contains("Compilation error") && r.contains("Test failure"));
    assert!(report("Job deploy\nexit code 1").contains("Unclassified"));
}
