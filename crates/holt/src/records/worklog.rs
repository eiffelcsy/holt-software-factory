//! Work-log headers; freshness enforcement lands in H-4.
use serde::{Deserialize, Serialize};
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkLog {
    pub item: String,
    pub step: u32,
    pub agent: String,
    pub updated: String,
}

use anyhow::{ensure, Context, Result};
use std::path::Path;
/// Identify only Holt step branches, so ordinary developer branches need no work log.
pub fn step_branch(branch: &str) -> Option<(String, u32)> {
    let (id, tail) = branch.split_once('/')?;
    let (prefix, n) = id.rsplit_once('-')?;
    if prefix.is_empty()
        || !prefix.chars().all(|c| c.is_ascii_alphabetic())
        || n.parse::<u32>().ok()? == 0
    {
        return None;
    }
    let step = tail.split('-').next()?.parse::<u32>().ok()?;
    (step > 0).then(|| (id.to_uppercase(), step))
}
pub fn check(repo: &Path) -> Result<()> {
    let branch = crate::git::git(repo, &["branch", "--show-current"])?;
    let branch = branch.trim();
    let Some((item, step)) = step_branch(branch) else {
        return Ok(());
    };
    let path = repo.join(format!(".factory/work/{}.md", branch.replace('/', "-")));
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("update the work log: {} is missing", path.display()))?;
    let header: WorkLog = super::frontmatter::parse(&text)?;
    ensure!(
        header.item == item && header.step == step,
        "update the work log: wrong item/step"
    );
    ensure!(
        !header.agent.trim().is_empty(),
        "update the work log: agent is missing"
    );
    let body = super::frontmatter::split(&text)?.1;
    for label in ["Done:", "Next:", "Open:"] {
        ensure!(
            body.lines()
                .any(|l| l.starts_with(label) && !l[label.len()..].trim().is_empty()),
            "update the work log: missing {label}"
        );
    }
    let updated: jiff::Timestamp = header
        .updated
        .parse()
        .context("update the work log: invalid updated timestamp")?;
    let commit = crate::git::git(repo, &["log", "-1", "--format=%ct"])?;
    let last = commit.trim().parse::<i64>()?;
    ensure!(
        updated.as_second() >= last || verified_clean_commit(repo)?,
        "update the work log: timestamp is older than the last commit"
    );
    Ok(())
}
// The foreman may commit already-checked worker output after the worker wrote its log.
// Its head-bound verification receipt is valid only while that entire tree remains clean.
fn verified_clean_commit(repo: &Path) -> Result<bool> {
    let dir = crate::git::git(repo, &["rev-parse", "--absolute-git-dir"])?;
    let Some(value) = std::fs::read_to_string(Path::new(dir.trim()).join("holt-verification.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
    else {
        return Ok(false);
    };
    Ok(value["passed"] == true
        && value["level"] == "standard"
        && value["head"].as_str() == Some(crate::git::git(repo, &["rev-parse", "HEAD"])?.trim())
        && crate::git::git(repo, &["status", "--porcelain"])?
            .trim()
            .is_empty())
}

pub fn log(repo: &Path, branch: &str) -> Result<String> {
    ensure!(step_branch(branch).is_some(), "not a step branch");
    let text = crate::git::git(
        repo,
        &[
            "show",
            &format!("{branch}:.factory/work/{}.md", branch.replace('/', "-")),
        ],
    )
    .or_else(|_| {
        std::fs::read_to_string(repo.join(format!(".factory/work/{}.md", branch.replace('/', "-"))))
            .map_err(anyhow::Error::from)
    })?;
    Ok(format!(
        "{text}\n{}",
        crate::git::git(repo, &["log", "--oneline", &format!("main..{branch}")])?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_verified_foreman_commit_keeps_its_log_valid_until_any_source_changes() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        crate::git::git(repo, &["init", "-b", "t-1/1-test"]).unwrap();
        crate::git::git(repo, &["config", "user.name", "Test"]).unwrap();
        crate::git::git(repo, &["config", "user.email", "test@local"]).unwrap();
        std::fs::create_dir_all(repo.join(".factory/work")).unwrap();
        std::fs::write(repo.join(".factory/work/t-1-1-test.md"), "---\nitem: T-1\nstep: 1\nagent: worker\nupdated: 2000-01-01T00:00:00Z\n---\nDone: code and checks\nNext: review\nOpen: none\n").unwrap();
        std::fs::write(repo.join("code"), "checked").unwrap();
        crate::git::git(repo, &["add", "."]).unwrap();
        crate::git::git(
            repo,
            &["commit", "-m", "Foreman records checked worker output"],
        )
        .unwrap();
        assert!(check(repo).is_err());
        crate::foreman::verification::record(repo, "standard passed").unwrap();
        check(repo).unwrap();
        std::fs::write(repo.join("code"), "changed").unwrap();
        assert!(check(repo).is_err());
        crate::git::git(repo, &["restore", "code"]).unwrap();
        std::fs::write(repo.join("new-source"), "untracked").unwrap();
        assert!(check(repo).is_err());
        std::fs::remove_file(repo.join("new-source")).unwrap();
        check(repo).unwrap();
        crate::git::git(repo, &["commit", "--allow-empty", "-m", "Later change"]).unwrap();
        assert!(check(repo).is_err());
    }
    #[test]
    fn foreman_log_refresh_and_commit_share_the_same_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        crate::git::git(repo, &["init", "-b", "t-1/1-test"]).unwrap();
        std::fs::create_dir_all(repo.join(".factory/work")).unwrap();
        let at = "2026-12-01T10:01:02.123Z";
        std::fs::write(repo.join(".factory/work/t-1-1-test.md"),format!("---\nitem: T-1\nstep: 1\nagent: worker\nupdated: {at}\n---\nDone: checked\nNext: review\nOpen: none\n")).unwrap();
        crate::foreman::run::commit_at(repo, "Refresh work log after rebase", &[".factory"], at)
            .unwrap();
        let expected: jiff::Timestamp = at.parse().unwrap();
        assert_eq!(
            crate::git::git(repo, &["log", "-1", "--format=%ct"])
                .unwrap()
                .trim(),
            expected.as_second().to_string()
        );
        check(repo).unwrap();
    }
}
