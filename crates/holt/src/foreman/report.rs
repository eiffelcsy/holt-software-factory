//! Reports assembled from records and commit trailers, without model calls.
use crate::{
    git,
    records::{self, frontmatter},
};
use anyhow::{Context, Result};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

fn decisions_cache() -> &'static Mutex<BTreeMap<PathBuf, (String, String)>> {
    static CACHE: OnceLock<Mutex<BTreeMap<PathBuf, (String, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub fn decisions(repo: &Path) -> Result<String> {
    let head = git::git(repo, &["rev-parse", "HEAD"])
        .unwrap_or_default()
        .trim()
        .to_string();
    if !head.is_empty() {
        if let Ok(cache) = decisions_cache().lock() {
            if let Some((cached_head, cached_out)) = cache.get(repo) {
                if cached_head == &head {
                    return Ok(cached_out.clone());
                }
            }
        }
    }
    let history = git::git(repo, &["log", "-n", "250", "--format=%h %s%n%b"])?;
    let mut commit = "";
    let mut out = String::new();
    for line in history.lines() {
        if line.starts_with("Decision:") {
            out.push_str(&format!("{commit}\n{line}\n\n"));
        } else if line.chars().take(7).all(|c| c.is_ascii_hexdigit()) && line.len() > 8 {
            commit = line;
        }
    }
    if !head.is_empty() {
        if let Ok(mut cache) = decisions_cache().lock() {
            cache.insert(repo.to_path_buf(), (head, out.clone()));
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
    let machine = crate::config::MachineConfig::load(&core.home)?;
    let at = jiff::Timestamp::now();
    let needs: i64 = store.db.query_row(
        "SELECT count(*) FROM needs_you WHERE answered_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    let (tokens, overhead): (f64, f64) = store.db.query_row(
        "SELECT coalesce(sum(coalesce(input,0)+coalesce(output,0)),0),coalesce(sum(CASE WHEN coalesce(stage,'build')!='build' THEN coalesce(input,0)+coalesce(output,0) ELSE 0 END),0) FROM usage",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let merged = runs
        .iter()
        .filter(|r| r.status == "merged" && r.stage == "build")
        .count();
    let mut projects = Vec::new();
    let mut shipped = 0;
    for project in store.projects()?.as_array().into_iter().flatten() {
        let Some(name) = project["name"].as_str() else {
            continue;
        };
        let repo = store.project_path(name)?;
        shipped += records::item::load(&repo)?
            .iter()
            .filter(|(_, item)| item.status == records::item::Status::Shipped)
            .count();
        let ready = records::ready::list(&repo)?.len();
        let live = runs
            .iter()
            .filter(|run| {
                run.project == name
                    && matches!(
                        run.status.as_str(),
                        "starting" | "running" | "checking" | "passed" | "merging"
                    )
            })
            .count();
        let reason = if project["paused"] == true {
            "project paused".into()
        } else if project["direction_approved"] != true {
            "direction approval required".into()
        } else if live > 0 {
            format!("{live} active run(s)")
        } else if let Some(queued) = runs
            .iter()
            .find(|run| run.project == name && run.status == "queued")
        {
            queued
                .summary
                .clone()
                .unwrap_or_else(|| "work queued for the scheduler".into())
        } else if ready == 0 {
            "no ready approved steps; inspect owner tasks, dependencies and approvals".into()
        } else {
            format!("{ready} ready step(s); awaiting scheduler capacity")
        };
        projects.push(format!("- {name}: {reason}"));
        for (metric, label, scale) in [
            ("work_off_direction", "work off direction (%)", 100.),
            ("duplication", "duplicate change (%)", 100.),
            ("missed_bugs", "missed audit findings", 1.),
        ] {
            let value: Option<f64> = store.db.query_row(
                "SELECT (SELECT value FROM metric WHERE project=?1 AND name=?2 ORDER BY rowid DESC LIMIT 1)",
                rusqlite::params![name,metric],
                |row| row.get(0),
            )?;
            if let Some(value) = value {
                projects.push(format!("  - {label}: {:.1}", value * scale));
            }
        }
    }
    let mut accounts = Vec::new();
    for (name, account) in &machine.accounts {
        let measured = super::pace::telemetry(&store, name, account, at)?;
        if let Some(cap) = account.monthly_cap_usd {
            accounts.push(format!(
                "- {name}: ${:.2} / ${cap:.2} monthly cap",
                measured["month_used"].as_f64().unwrap_or(0.)
            ));
        } else {
            for window in measured["windows"].as_array().into_iter().flatten() {
                accounts.push(format!(
                    "- {name} / {}: {:.0} / {:.0} tokens ({})",
                    window["name"].as_str().unwrap_or("window"),
                    window["used"].as_f64().unwrap_or(0.),
                    window["capacity"].as_f64().unwrap_or(0.),
                    if window["learned"] == true {
                        "learned capacity"
                    } else {
                        "estimated capacity"
                    }
                ));
            }
        }
        if let Some(reset) = measured["empty_until"].as_str().filter(|reset| {
            reset
                .parse::<jiff::Timestamp>()
                .is_ok_and(|reset| reset > at)
        }) {
            accounts.push(format!("  - Provider cooldown until {reset}"));
        }
    }
    let overhead = if tokens > 0. {
        overhead / tokens * 100.
    } else {
        0.
    };
    let projects = if projects.is_empty() {
        "No projects registered.".into()
    } else {
        projects.join("\n")
    };
    let accounts = if accounts.is_empty() {
        "No accounts configured.".into()
    } else {
        accounts.join("\n")
    };
    Ok(format!("# Holt digest\n\nRecorded at: {at}\nMerged steps: {merged}\nShipped items: {shipped}\nNeeds you: {needs}\nRecorded CLI tokens: {tokens:.0} (input + output, all recorded runs)\nNon-build overhead: {overhead:.1}%\n\n## Account windows\n\n{accounts}\n\n## Project activity and measured health\n\n{projects}\n\nCounts are recorded totals. Missing health measurements are omitted; CLI usage excludes other sessions.\n"))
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn digest_keeps_dollars_separate_from_tokens_and_does_not_invent_health() {
        let dir = tempfile::tempdir().unwrap();
        let core = super::super::Foreman::open(dir.path()).unwrap();
        records::write_atomic(
            &dir.path().join("config.yaml"),
            "accounts:\n  subscription: {windows: [5h], guess: {5h: 1000}}\n  paid: {windows: [], monthly_cap_usd: 10}\n",
        )
        .unwrap();
        let store = core.store().unwrap();
        store.db.execute("INSERT INTO usage(at,account,stage,input,output,units) VALUES(?1,'subscription','build',100,20,120),(?1,'paid','review',250,50,0.5)",[crate::state::now()]).unwrap();
        drop(store);
        let report = digest(&core).unwrap();
        assert!(report.contains("Recorded CLI tokens: 420"), "{report}");
        assert!(report.contains("Non-build overhead: 71.4%"), "{report}");
        assert!(report.contains("paid: $0.50 / $10.00"), "{report}");
        assert!(
            report.contains("subscription / 5h: 120 / 1000 tokens"),
            "{report}"
        );
        assert!(report.contains("No projects registered."), "{report}");
        assert!(!report.contains("within configured thresholds"), "{report}");
    }
}
