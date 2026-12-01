//! Effort-sized changes and measured duplication. Metadata is excluded from code size.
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
        stats.added += cols[0].parse::<u64>().unwrap_or(0);
        stats.deleted += cols[1].parse::<u64>().unwrap_or(0);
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
