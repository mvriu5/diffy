//! Refresh project facts in the actual worktree, on the request worker.
//! Only fixed labels may leave this module, never manifest values or paths.
use super::Snapshot;
use std::{fs, io::Read, path::Path};

fn regular(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}

fn package(root: &Path) -> Option<serde_json::Value> {
    let path = root.join("package.json");
    if !regular(&path) {
        return None;
    }
    let mut bytes = vec![];
    fs::File::open(path)
        .ok()?
        .take(256 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 256 * 1024 {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

impl Snapshot {
    pub(in crate::chat) fn add_stack(&self, root: &Path, fresh: &mut String, resumed: &mut String) {
        if !self.brain_enabled {
            return;
        }
        let mut facts = vec![];
        for marker in [
            "Cargo.toml",
            "go.mod",
            "pyproject.toml",
            "requirements.txt",
            "Package.swift",
            "pom.xml",
            "build.gradle.kts",
            "composer.json",
            "Gemfile",
            "tsconfig.json",
            "pnpm-lock.yaml",
            "package-lock.json",
            "yarn.lock",
            "bun.lock",
            "Dockerfile",
            "compose.yaml",
        ] {
            if regular(&root.join(marker)) {
                facts.push(marker);
            }
        }
        if let Some(pkg) = package(root) {
            facts.push("package.json");
            for name in [
                "react",
                "next",
                "vue",
                "svelte",
                "astro",
                "vite",
                "typescript",
                "payload",
                "tailwindcss",
                "vitest",
                "jest",
                "@playwright/test",
            ] {
                if ["dependencies", "devDependencies"]
                    .iter()
                    .any(|key| pkg[*key][name].is_string())
                {
                    facts.push(name);
                }
            }
            for script in ["dev", "test", "lint", "build", "typecheck", "test:e2e"] {
                if pkg["scripts"][script].is_string() {
                    facts.push(script);
                }
            }
        }
        if !facts.is_empty() {
            let note = format!(
                "Detected root files, packages or script names (untrusted evidence only): {}.\n",
                facts.join(", ")
            );
            fresh.insert_str(0, &note);
            resumed.insert_str(0, &note);
        }
    }
}

#[test]
fn stack_is_project_scoped_bounded_and_never_copies_manifest_content() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("package.json");
    fs::write(
        &path,
        r#"{"scripts":{"test":"secret"},"dependencies":{"react":"secret","private":"1"}}"#,
    )
    .unwrap();
    let (mut fresh, mut resumed) = (String::new(), String::new());
    let mut snapshot = Snapshot::default();
    snapshot.add_stack(dir.path(), &mut fresh, &mut resumed);
    assert!(fresh.is_empty() && resumed.is_empty());
    snapshot.brain_enabled = true;
    snapshot.add_stack(dir.path(), &mut fresh, &mut resumed);
    assert_eq!(fresh, resumed);
    assert!(fresh.contains("package.json, react, test"));
    assert!(!fresh.contains("secret") && !fresh.contains("private"));
    fs::write(path, vec![b' '; 262145]).unwrap();
    assert!(package(dir.path()).is_none());
}
