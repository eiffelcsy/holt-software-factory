//! Ready steps sorted by value, dependency depth and first commit age.
use super::item::{self, Item, Status};
use anyhow::Result;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
#[derive(Debug, Serialize)]
pub struct Ready {
    pub item: String,
    pub step: u32,
    pub title: String,
    pub value: f64,
    pub depth: usize,
    pub age: i64,
}
pub fn depth(
    id: &str,
    items: &BTreeMap<String, Item>,
    visiting: &mut BTreeSet<String>,
) -> Result<usize> {
    anyhow::ensure!(visiting.insert(id.to_string()), "dependency cycle at {id}");
    let i = items
        .get(id)
        .ok_or_else(|| anyhow::anyhow!("missing dependency {id}"))?;
    let mut d = 0;
    for dep in &i.depends_on {
        d = d.max(depth(dep, items, visiting)? + 1);
    }
    visiting.remove(id);
    Ok(d)
}
pub fn list(repo: &Path) -> Result<Vec<Ready>> {
    let rows = item::load(repo)?;
    let items: BTreeMap<_, _> = rows
        .iter()
        .map(|(_, i)| (i.id.clone(), i.clone()))
        .collect();
    let mut out = Vec::new();
    let me = item::me(repo);
    for (path, i) in &rows {
        let d = depth(&i.id, &items, &mut BTreeSet::new())?;
        if item::reserved_elsewhere(i, &me)
            || !matches!(i.status, Status::Planned | Status::Building)
            || !i
                .depends_on
                .iter()
                .all(|dep| matches!(items[dep].status, Status::Built | Status::Shipped))
        {
            continue;
        }
        let relative = path.strip_prefix(repo)?.to_string_lossy();
        let age = crate::git::git(
            repo,
            &["log", "--diff-filter=A", "--format=%ct", "--", &relative],
        )
        .unwrap_or_default()
        .lines()
        .last()
        .and_then(|s| s.parse().ok())
        .unwrap_or(i64::MAX);
        for s in &i.steps {
            if s.status == Status::Planned
                && !s.owner
                && i.steps
                    .iter()
                    .filter(|p| p.n < s.n)
                    .all(|p| matches!(p.status, Status::Built | Status::Shipped))
            {
                out.push(Ready {
                    item: i.id.clone(),
                    step: s.n,
                    title: s.title.clone(),
                    value: i.value_per_effort(),
                    depth: d,
                    age,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        b.value
            .total_cmp(&a.value)
            .then(a.depth.cmp(&b.depth))
            .then(a.age.cmp(&b.age))
            .then(a.item.cmp(&b.item))
            .then(a.step.cmp(&b.step))
    });
    Ok(out)
}
