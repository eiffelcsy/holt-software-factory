//! Match local capabilities and claim shared devices in the dispatch transaction.
use crate::{
    config::{MachineConfig, ProjectConfig},
    state::Store,
};
use anyhow::{ensure, Result};
use rusqlite::OptionalExtension;
pub fn locks(
    machine: &MachineConfig,
    project: &ProjectConfig,
    stages: &[&str],
) -> Option<Vec<String>> {
    let labels = machine
        .runners
        .get("local")
        .map(|r| r.labels.clone())
        .unwrap_or_else(|| vec![std::env::consts::OS.into(), std::env::consts::ARCH.into()]);
    let mut locks = Vec::new();
    for stage in stages {
        for need in project.needs.get(*stage).into_iter().flatten() {
            if let Some(device) = need.strip_prefix("device:") {
                if machine
                    .devices
                    .get(device)
                    .is_some_and(|d| d.runner == "local")
                {
                    locks.push(format!("device:{device}"));
                } else {
                    return None;
                }
            } else if !labels.contains(need) {
                return None;
            }
        }
    }
    locks.sort();
    locks.dedup();
    Some(locks)
}
pub fn available(store: &Store, locks: &[String], run: i64) -> Result<bool> {
    for name in locks {
        let owner: Option<i64> = store
            .db
            .query_row("SELECT run FROM lock WHERE name=?1", [name], |r| r.get(0))
            .optional()?;
        if owner.is_some_and(|owner| owner != run) {
            return Ok(false);
        }
    }
    Ok(true)
}
pub fn check(repo: &std::path::Path, config: &ProjectConfig, level: &str) -> Result<()> {
    let home = crate::config::home()?;
    let machine = MachineConfig::load(&home)?;
    let required = locks(&machine, config, &[level])
        .ok_or_else(|| anyhow::anyhow!("skipped: unavailable needs for {level}"))?;
    if !required.is_empty() && home.join("state.db").exists() {
        let store = Store::open(&home)?;
        let run = std::env::var("HOLT_RUN_ID")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(-1);
        ensure!(
            available(&store, &required, run)?,
            "skipped: device in use for {level}"
        );
    }
    let _ = repo;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_devices_and_labels_are_not_capabilities() {
        let machine = MachineConfig::default();
        let p = ProjectConfig::parse("needs: {build: [device:board]}").unwrap();
        assert!(locks(&machine, &p, &["build"]).is_none());
        let p = ProjectConfig::parse("needs: {smoke: [impossible-platform]}").unwrap();
        assert!(locks(&machine, &p, &["smoke"]).is_none());
    }
}
