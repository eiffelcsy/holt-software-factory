//! Reports assembled from records and commit trailers, without model calls.
use crate::{
    git,
    records::{self, frontmatter},
};
use anyhow::{Context, Result};
use std::path::Path;
pub fn decisions(repo: &Path) -> Result<String> {
    let history = git::git(repo, &["log", "--format=%h %s%n%b"])?;
    let mut commit = "";
    let mut out = String::new();
    for line in history.lines() {
        if line.starts_with("Decision:") {
            out.push_str(&format!("{commit}\n{line}\n\n"));
        } else if line.chars().take(7).all(|c| c.is_ascii_hexdigit()) && line.len() > 8 {
            commit = line;
        }
    }
    Ok(out)
}
pub fn item(repo: &Path, id: &str) -> Result<String> {
    let (path, item) = records::item::load(repo)?
        .into_iter()
        .find(|(_, i)| i.id == id)
        .context("unknown item")?;
    let text = std::fs::read_to_string(path)?;
    let mut out = format!(
        "# {} — {}\n\n{}\n\nStatus: {}\n\n## Outcomes\n\n",
        item.id,
        item.title,
        frontmatter::split(&text)?.1.lines().next().unwrap_or(""),
        item.status.as_str()
    );
    for outcome in item.done_when {
        out.push_str(&format!("- {outcome}\n"));
    }
    out.push_str("\n## Steps\n\n");
    for step in item.steps {
        out.push_str(&format!(
            "- {}: {} — {}\n",
            step.n,
            step.title,
            step.status.as_str()
        ));
    }
    out.push_str("\n## Decisions\n\n");
    out.push_str(&decisions(repo)?);
    Ok(out)
}
pub fn digest(core: &super::Foreman) -> Result<String> {
    let store = core.store()?;
    let runs = store.runs(false)?;
    let needs: i64 = store.db.query_row(
        "SELECT count(*) FROM needs_you WHERE answered_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    let tokens: f64 = store
        .db
        .query_row("SELECT coalesce(sum(units),0) FROM usage", [], |r| r.get(0))?;
    Ok(format!("# Holt digest\n\nMerged steps: {}\nNeeds you: {needs}\nRecorded usage: {tokens:.0} units\n",runs.iter().filter(|r|r.status=="merged" && r.stage=="build").count()))
}

/// Include the evidence the foreman actually observed, rather than inferring outcome success.
pub fn with_evidence(core: &super::Foreman, project: &str, id: &str) -> Result<String> {
    let repo = core.store()?.project_path(project)?;
    let mut out = item(&repo, id)?;
    let runs = core.store()?.runs(false)?;
    for run in runs
        .iter()
        .rev()
        .filter(|r| r.project == project && r.item == id && r.stage == "build")
    {
        out.push_str(&format!(
            "\n## Run {} / step {}\n\nAgent: {}\nStatus: {}\n{}\n",
            run.id,
            run.step,
            run.agent.as_deref().unwrap_or("unassigned"),
            run.status,
            run.summary.as_deref().unwrap_or("")
        ));
        let Some(branch) = &run.branch else { continue };
        let worktree = core
            .home
            .join("worktrees")
            .join(project)
            .join(branch.replace('/', "-"));
        if let Ok(dir) = git::git(&worktree, &["rev-parse", "--absolute-git-dir"]) {
            if let Ok(checks) =
                std::fs::read_to_string(Path::new(dir.trim()).join("holt-checks.txt"))
            {
                out.push_str("\n### Verification output (standard)\n\n");
                out.push_str(&checks);
            }
        }
    }
    Ok(out)
}
