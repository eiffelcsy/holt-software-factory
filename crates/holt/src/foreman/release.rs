//! A release contains complete built items, with one versioned changelog and local tag.
use super::{run, Foreman};
use crate::{
    git,
    records::{self, frontmatter, item::Status},
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::path::Path;
pub fn queue(core: &Foreman, project: &str) -> Result<()> {
    let repo = core.store()?.project_path(project)?;
    let items: Vec<_> = records::item::load(&repo)?
        .into_iter()
        .filter(|(_, i)| {
            i.status == Status::Built
                && i.steps
                    .iter()
                    .all(|s| matches!(s.status, Status::Built | Status::Shipped))
        })
        .map(|(_, i)| i)
        .collect();
    if items.is_empty() {
        return Ok(());
    }
    let reports = items
        .iter()
        .map(|i| super::report::with_evidence(core, project, &i.id))
        .collect::<Result<Vec<_>>>()?
        .join("\n\n");
    core.store()?.ask(project,"release",None,None,&json!({"items":items.iter().map(|i|&i.id).collect::<Vec<_>>(),"version":suggest_version(&repo)?,"report":reports}))?;
    Ok(())
}
fn version_parts(v: &str) -> Option<(u32, u32, u32)> {
    let parts = v
        .strip_prefix('v')?
        .split('.')
        .map(str::parse::<u32>)
        .collect::<std::result::Result<Vec<_>, _>>()
        .ok()?;
    if parts.len() != 3 {
        return None;
    }
    Some((parts[0], parts[1], parts[2]))
}
fn suggest_version(repo: &Path) -> Result<String> {
    let tags = git::git(repo, &["tag", "--list", "v*"])?;
    let (major, minor, _) = tags
        .lines()
        .filter_map(version_parts)
        .max()
        .unwrap_or((0, 0, 0));
    Ok(format!(
        "v{major}.{}.0",
        minor.checked_add(1).context("version overflow")?
    ))
}
pub fn approve(
    core: &Foreman,
    project: &str,
    payload: &Value,
    legacy_item: Option<&str>,
    version: &str,
) -> Result<()> {
    ensure!(version_parts(version).is_some(), "version must be vX.Y.Z");
    let lock = core.repo_lock(project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    let repo = core.store()?.project_path(project)?;
    super::owner::clean_main(&repo)?;
    let ids: Vec<_> = payload["items"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_else(|| legacy_item.into_iter().collect());
    ensure!(!ids.is_empty(), "empty release");
    let all = records::item::load(&repo)?;
    if !git::git(&repo, &["tag", "--list", version])?
        .trim()
        .is_empty()
    {
        // An approval may be retried after a crash between tagging and recording the answer.
        for id in &ids {
            let (path, item) = all
                .iter()
                .find(|(_, i)| i.id == *id)
                .context("release item missing")?;
            let relative = path.strip_prefix(&repo)?.to_string_lossy();
            let tagged = git::git(&repo, &["show", &format!("{version}:{relative}")])?;
            ensure!(
                item.status == Status::Shipped
                    && records::item::Item::parse(&tagged)?.status == Status::Shipped
                    && frontmatter::split(&tagged)?
                        .1
                        .trim_start()
                        .starts_with(&format!("Released in {version} (")),
                "tag already exists for a different release"
            );
        }
        super::host::queue_release(core, project, version, &repo, &ids)?;
        return Ok(());
    }

    let mut ready = Vec::new();
    for id in &ids {
        let (path, item) = all
            .iter()
            .find(|(_, i)| i.id == *id)
            .context("release item missing")?;
        ensure!(
            item.status == Status::Built
                && item
                    .steps
                    .iter()
                    .all(|s| matches!(s.status, Status::Built | Status::Shipped)),
            "{id} is not fully built"
        );
        let text = std::fs::read_to_string(path)?;
        let updated = frontmatter::set_field(&text, "status", "shipped")?;
        let (yaml, body) = frontmatter::split(&updated)?;
        ready.push((
            path,
            format!(
                "---\n{yaml}\n---\nReleased in {version} ({}).\n\n{body}",
                &crate::state::now()[..10]
            ),
        ));
    }
    for (path, text) in ready {
        records::write_atomic(path, &text)?;
    }
    crate::views::run(&repo, false)?;
    run::commit(
        &repo,
        &format!("Release {version}: {}", ids.join(", ")),
        &[".factory"],
    )?;
    git::git(&repo, &["tag", version])?;
    super::host::queue_release(core, project, version, &repo, &ids)?;
    core.store()?.event(Some(project), "release", version)?;
    Ok(())
}
