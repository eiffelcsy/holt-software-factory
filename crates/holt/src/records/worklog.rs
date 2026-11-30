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
        updated.as_second() >= last,
        "update the work log: timestamp is older than the last commit"
    );
    Ok(())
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
