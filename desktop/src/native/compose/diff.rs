use super::*;

fn eligible(file: &V) -> Option<(&str, &str)> {
    let path = text(file, "filename");
    let name = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    let patch = text(file, "patch");
    if patch.is_empty()
        || patch.contains("PRIVATE KEY")
        || [
            ".env",
            "credentials",
            "secret",
            "id_rsa",
            "id_ed25519",
            ".npmrc",
            ".pypirc",
            ".netrc",
        ]
        .iter()
        .any(|key| name.starts_with(key))
        || [
            ".pem",
            ".key",
            ".pfx",
            ".p12",
            ".jks",
            ".min.js",
            ".map",
            "package-lock.json",
            "pnpm-lock.yaml",
            "yarn.lock",
            "cargo.lock",
        ]
        .iter()
        .any(|suffix| name.ends_with(suffix))
    {
        return None;
    }
    Some((path, patch))
}

fn filtered_patch(patch: &str, limit: usize) -> (String, bool) {
    let mut lines = patch
        .lines()
        .map(|line| {
            let lower = line.to_ascii_lowercase();
            if [
                "password",
                "passwd",
                "secret",
                "api_key",
                "api-key",
                "apikey",
                "access_token",
                "access-token",
                "accesstoken",
                "authorization",
                "github_pat_",
                "ghp_",
                "gho_",
                "ghr_",
                "ghu_",
                "ghs_",
                "sk-",
            ]
            .iter()
            .any(|key| lower.contains(key))
            {
                "[hidden]"
            } else {
                line
            }
        })
        .enumerate()
        .flat_map(|(i, line)| (i != 0).then_some('\n').into_iter().chain(line.chars()));
    let part = lines.by_ref().take(limit).collect();
    (part, lines.next().is_some())
}

pub(crate) fn context(files: &V) -> String {
    diff_excerpt(files, 24000)
}

/// Divide the budget across eligible files so a large first patch cannot crowd out later ones.
pub(crate) fn diff_excerpt(files: &V, budget: usize) -> String {
    let files: Vec<_> = nodes(files).iter().filter_map(eligible).collect();
    let mut remaining = budget.saturating_sub(64);
    let mut chunks = vec![];
    let mut clipped = false;
    for (i, &(path, patch)) in files.iter().enumerate() {
        let share = (remaining / (files.len() - i)).clamp(100, 6000);
        let header = format!("--- {path}\n");
        let length = header.chars().count();
        if remaining <= length + 2 {
            break;
        }
        let limit = share.max(length + 80).min(remaining - 2) - length;
        let (part, truncated) = filtered_patch(patch, limit);
        clipped |= truncated;
        remaining -= length + part.chars().count() + 2;
        chunks.push(header + &part);
    }
    let shown = chunks.len();
    if clipped || shown < files.len() {
        chunks.push(format!(
            "[Partial diff: {shown}/{} eligible files shown]",
            files.len()
        ));
    }
    let output = chunks.join("\n\n");
    if budget < 64 {
        output.chars().take(budget).collect()
    } else {
        output
    }
}

#[test]
fn large_patches_share_space_with_later_files() {
    let files = V::Array(
        (0..101)
            .map(|i| json!({"filename":format!("{i}.rs"), "patch":"界".repeat(9000)}))
            .collect(),
    );
    let diff = context(&files);
    assert!(diff.contains("--- 100.rs"));
    assert!(diff.contains("[Partial diff"));
    assert!(diff.chars().count() <= 24000);
}

#[test]
fn clipping_preserves_unicode_and_filters_the_complete_last_line() {
    assert_eq!(filtered_patch("a\n界界\nmore", 3), ("a\n界".into(), true));
    assert_eq!(filtered_patch("abcdef password", 4), ("[hid".into(), true));
    assert_eq!(filtered_patch("ok", 2), ("ok".into(), false));
}
