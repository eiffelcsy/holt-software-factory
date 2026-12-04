//! Work finished outside Holt: a model proposes which steps are already on main, code checks every proposal,
//! and only the owner's approval marks them built.
use super::Foreman;
use crate::records::{
    self, frontmatter,
    item::{Item, Status},
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Done {
    pub id: String,
    /// `None` only for an item with no steps.
    pub step: Option<u32>,
    pub evidence: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub done: Vec<Done>,
}

/// A proposal is valid only for unfinished work with no run on it, backed by a short evidence line.
pub fn check(items: &[Item], busy: &BTreeSet<(String, u32)>, done: &[Done]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for d in done {
        ensure!(seen.insert((&d.id, d.step)), "{} listed twice", d.id);
        let evidence = d.evidence.trim();
        ensure!(
            !evidence.is_empty() && evidence.len() <= 600,
            "{}: evidence must be one short line",
            d.id
        );
        crate::check::stale::no_time_estimate(evidence)?;
        let item = items
            .iter()
            .find(|i| i.id == d.id)
            .with_context(|| format!("unknown item {}", d.id))?;
        ensure!(
            !matches!(
                item.status,
                Status::Built | Status::Shipped | Status::Rejected
            ),
            "{} is already {}",
            d.id,
            item.status.as_str()
        );
        match d.step {
            Some(n) => {
                let step = item
                    .steps
                    .iter()
                    .find(|s| s.n == n)
                    .with_context(|| format!("{} has no step {n}", d.id))?;
                ensure!(
                    matches!(step.status, Status::Planned | Status::Building),
                    "{}/{n} is already {}",
                    d.id,
                    step.status.as_str()
                );
                ensure!(
                    !busy.contains(&(d.id.clone(), n)),
                    "{}/{n} has a run in progress",
                    d.id
                );
            }
            None => ensure!(item.steps.is_empty(), "{}: name the step", d.id),
        }
    }
    Ok(())
}

fn busy(core: &Foreman, project: &str) -> Result<BTreeSet<(String, u32)>> {
    Ok(core
        .store()?
        .runs(false)?
        .into_iter()
        .filter(|r| {
            r.project == project
                && r.step > 0
                && !matches!(r.status.as_str(), "merged" | "cancelled" | "needs_owner")
        })
        .map(|r| (r.item, r.step))
        .collect())
}

/// Checks a model answer against the current records; the owner sees only proposals that pass.
pub fn propose(core: &Foreman, project: &str, repo: &Path, done: &[Done]) -> Result<()> {
    let items: Vec<_> = records::item::load(repo)?
        .into_iter()
        .map(|(_, i)| i)
        .collect();
    check(&items, &busy(core, project)?, done)?;
    if !done.is_empty() {
        core.store()?.ask(
            project,
            "status",
            None,
            None,
            &serde_json::json!({ "done": done }),
        )?;
    }
    Ok(())
}

/// The owner approved these proposals: mark the steps built, and an item built once all its steps are.
pub fn approve(core: &Foreman, project: &str, repo: &Path, done: &[Done]) -> Result<()> {
    ensure!(!done.is_empty(), "choose at least one");
    let lock = core.repo_lock(project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    super::owner::clean_main(repo)?;
    let loaded = records::item::load(repo)?;
    let items: Vec<_> = loaded.iter().map(|(_, i)| i.clone()).collect();
    // Records may have moved since the model looked; check again before writing.
    check(&items, &busy(core, project)?, done)?;
    let mut message = String::from("Owner marks work done outside Holt\n");
    for (path, item) in &loaded {
        let mine: Vec<_> = done.iter().filter(|d| d.id == item.id).collect();
        if mine.is_empty() {
            continue;
        }
        let mut text = std::fs::read_to_string(path)?;
        for d in &mine {
            if let Some(n) = d.step {
                text = frontmatter::set_step_field(&text, n, "status", "built")?;
            }
            message.push_str(&format!(
                "\n{}{}: {}",
                d.id,
                d.step.map(|n| format!("/{n}")).unwrap_or_default(),
                d.evidence.trim()
            ));
        }
        let finished = item.steps.iter().all(|s| {
            matches!(s.status, Status::Built | Status::Shipped)
                || mine.iter().any(|d| d.step == Some(s.n))
        });
        if finished {
            text = frontmatter::set_field(&text, "status", "built")?;
        }
        records::write_atomic(path, &text)?;
    }
    crate::views::run(repo, false)?;
    super::run::commit(repo, &message, &[".factory"])?;
    core.notify();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(text: &str) -> Item {
        Item::parse(text).unwrap()
    }

    #[test]
    fn only_unfinished_idle_work_with_evidence_passes() {
        let items = vec![
            item("---\nid: H-4\ntitle: Agent switch\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\nsteps:\n  - {\"n\": 1, \"title\": \"Verify\", \"effort\": \"S\", \"status\": \"planned\", \"owner\": true}\n  - {\"n\": 2, \"title\": \"Done\", \"effort\": \"S\", \"status\": \"built\"}\n---\n"),
            item("---\nid: H-16\ntitle: Adapters\nkind: idea\nstatus: parked\nreason: later\nimpact: M\neffort: S\nsource: owner\nsteps: []\n---\n"),
            item("---\nid: H-1\ntitle: Old\nkind: plan\nstatus: shipped\nimpact: M\neffort: S\nsource: owner\nsteps: []\n---\n"),
        ];
        let ok = |id: &str, step| Done {
            id: id.into(),
            step,
            evidence: "crates/holt/src/adapter.rs resolves siblings; test passes".into(),
        };
        let none = BTreeSet::new();
        check(&items, &none, &[ok("H-4", Some(1)), ok("H-16", None)]).unwrap();
        assert!(
            check(&items, &none, &[ok("H-4", Some(2))]).is_err(),
            "built step"
        );
        assert!(
            check(&items, &none, &[ok("H-4", Some(9))]).is_err(),
            "missing step"
        );
        assert!(
            check(&items, &none, &[ok("H-4", None)]).is_err(),
            "needs a step"
        );
        assert!(check(&items, &none, &[ok("H-1", None)]).is_err(), "shipped");
        assert!(check(&items, &none, &[ok("H-9", None)]).is_err(), "unknown");
        assert!(check(&items, &none, &[ok("H-16", None), ok("H-16", None)]).is_err());
        let busy = BTreeSet::from([("H-4".to_string(), 1)]);
        assert!(
            check(&items, &busy, &[ok("H-4", Some(1))]).is_err(),
            "running"
        );
        let mut blank = ok("H-16", None);
        blank.evidence = " ".into();
        assert!(check(&items, &none, &[blank]).is_err());
    }
}
