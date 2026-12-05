//! Effort-sized changes and measured duplication. Metadata, tests and docs are excluded from code size.
use crate::{git, records::item::Effort};
use anyhow::{ensure, Result};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{Hash, Hasher},
    path::Path,
};
#[derive(Debug, Default, Serialize)]
pub struct Stats {
    pub added: u64,
    pub deleted: u64,
    pub files: Vec<String>,
    pub duplication: f64,
}
pub fn measure(repo: &Path, base: &str, head: &str) -> Result<Stats> {
    let diff = git::git(repo, &["diff", "--numstat", &format!("{base}...{head}")])?;
    let mut stats = Stats::default();
    for row in diff.lines() {
        let cols: Vec<_> = row.splitn(3, '\t').collect();
        if cols.len() != 3 || cols[2].starts_with(".factory/") {
            continue;
        }
        if !test_or_doc(cols[2]) {
            stats.added += cols[0].parse::<u64>().unwrap_or(0);
            stats.deleted += cols[1].parse::<u64>().unwrap_or(0);
        }
        stats.files.push(cols[2].into());
    }
    let mut blocks = BTreeMap::new();
    let mut duplicate = BTreeSet::new();
    let mut total = 0;
    for file in &stats.files {
        if let Ok(text) = std::fs::read_to_string(repo.join(file)) {
            let lines: Vec<_> = text.lines().map(str::trim).collect();
            for (n, block) in lines.windows(30).enumerate() {
                if block.iter().filter(|l| !l.is_empty()).count() < 15 {
                    continue;
                }
                total += 1;
                let mut h = std::collections::hash_map::DefaultHasher::new();
                block.hash(&mut h);
                if blocks.insert(h.finish(), (file, n)).is_some() {
                    duplicate.insert((file, n));
                }
            }
        }
    }
    if total > 0 {
        stats.duplication = duplicate.len() as f64 / total as f64;
    }
    Ok(stats)
}
/// Tests and docs grow with care, not with scope, so they never count against a step's size.
/// shortcut: Rust unit tests inside `src` files still count; split them out if that bites.
fn test_or_doc(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.ends_with(".md")
        || path.starts_with("docs/")
        || path
            .split('/')
            .any(|dir| matches!(dir, "tests" | "test" | "__tests__" | "fixtures"))
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || name.starts_with("test_")
}
pub fn check(stats: &Stats, effort: Effort) -> Result<()> {
    let limit = match effort {
        Effort::S => 150,
        Effort::SM => 300,
        Effort::M => 600,
        Effort::ML => 1000,
        Effort::L => 1600,
    };
    ensure!(
        stats.added.saturating_sub(stats.deleted) <= limit,
        "simplify: {:?} step exceeds {limit} net lines ({} added, {} deleted)",
        effort,
        stats.added,
        stats.deleted
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tests_and_docs_are_not_code_size() {
        for path in [
            "SPEC.md",
            "docs/flows.txt",
            "crates/holt/tests/foreman.rs",
            "crates/adapters/tests/fixtures/a.jsonl",
            "app/tests/main.test.mjs",
            "src/a_test.go",
            "scripts/test_soak.py",
        ] {
            assert!(test_or_doc(path), "{path}");
        }
        for path in [
            "crates/holt/src/check/size.rs",
            "app/src/main.js",
            "src/contest.rs",
        ] {
            assert!(!test_or_doc(path), "{path}");
        }
    }
    #[test]
    fn an_oversized_small_step_must_be_simplified() {
        assert!(check(
            &Stats {
                added: 200,
                ..Stats::default()
            },
            Effort::S
        )
        .is_err());
        assert!(check(
            &Stats {
                added: 200,
                deleted: 60,
                ..Stats::default()
            },
            Effort::S
        )
        .is_ok());
    }
}
