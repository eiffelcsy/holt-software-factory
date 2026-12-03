//! Keep batched asks in sync with owner actions outside the batch itself.
use super::Foreman;
use crate::{
    records::item::{self, Status},
    state::now,
};
use anyhow::{Context, Result};
use rusqlite::params;
use serde_json::{json, Value};
pub fn reconcile(core: &Foreman) -> Result<()> {
    let projects = core.store()?.projects()?;
    for project in projects.as_array().into_iter().flatten() {
        let name = project["name"].as_str().context("project name")?;
        let pending: Vec<(i64, String)> = {
            let store = core.store()?;
            let mut q=store.db.prepare("SELECT id,payload FROM needs_you WHERE project=?1 AND kind='ideas' AND answered_at IS NULL")?;
            let rows = q
                .query_map([name], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            rows
        };
        if pending.is_empty() {
            continue;
        }
        let lock = core.repo_lock(name)?;
        let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
        let path = core.store()?.project_path(name)?;
        let items = item::load(&path)?;
        let runs = core.store()?.runs(false)?;
        for (id, text) in pending {
            let mut payload: Value = serde_json::from_str(&text)?;
            let ids = payload["items"]
                .as_array()
                .context("idea batch item ids missing")?;
            let remaining = items
                .iter()
                .filter(|(_, i)| {
                    ids.iter().any(|id| id.as_str() == Some(&i.id))
                        && matches!(i.status, Status::Idea | Status::Considering)
                        && !runs.iter().any(|r| {
                            r.project == name
                                && r.item == i.id
                                && r.stage == "plan"
                                && !matches!(r.status.as_str(), "cancelled" | "merged")
                        })
                })
                .map(|(_, i)| i)
                .collect::<Vec<_>>();
            if remaining.is_empty() {
                core.store()?.db.execute("UPDATE needs_you SET answer='resolved',answered_at=?2 WHERE id=?1 AND answered_at IS NULL",params![id,now()])?;
            } else {
                payload["items"] = json!(remaining.iter().map(|i| &i.id).collect::<Vec<_>>());
                payload["ideas"] = json!(remaining);
                if payload == serde_json::from_str::<Value>(&text)? {
                    continue;
                }
                core.store()?.db.execute(
                    "UPDATE needs_you SET payload=?2 WHERE id=?1 AND answered_at IS NULL",
                    params![id, payload.to_string()],
                )?;
            }
            core.store()?.event(
                Some(name),
                "idea_batch_reconciled",
                &format!("question {id}: {} ideas remain", remaining.len()),
            )?;
            core.notify();
        }
    }
    Ok(())
}
