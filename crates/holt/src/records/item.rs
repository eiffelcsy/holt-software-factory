//! Typed items and the lifecycle shared by the CLI, checks and generated views.
use super::{frontmatter, write_atomic};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effort {
    S,
    #[serde(rename = "S–M", alias = "S-M")]
    SM,
    M,
    #[serde(rename = "M–L", alias = "M-L")]
    ML,
    L,
}
impl Effort {
    pub fn weight(self) -> f64 {
        match self {
            Self::S => 1.,
            Self::SM => 1.5,
            Self::M => 2.,
            Self::ML => 2.5,
            Self::L => 3.,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Impact {
    H,
    M,
    L,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Idea,
    Plan,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Idea,
    Considering,
    Planned,
    Building,
    Built,
    Shipped,
    Parked,
    Rejected,
}
impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idea => "idea",
            Self::Considering => "considering",
            Self::Planned => "planned",
            Self::Building => "building",
            Self::Built => "built",
            Self::Shipped => "shipped",
            Self::Parked => "parked",
            Self::Rejected => "rejected",
        }
    }
}
pub fn can_move(from: Status, to: Status) -> bool {
    use Status::*;
    matches!(
        (from, to),
        (Idea, Considering)
            | (Considering, Planned)
            | (Planned, Building)
            | (Building, Built)
            | (Built, Shipped)
            | (Building, Planned)
            | (Built, Building)
            | (Parked, Idea)
            | (Parked, Considering)
            | (Parked, Planned)
    ) || (matches!(to, Parked | Rejected) && !matches!(from, Shipped | Rejected) && from != to)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub n: u32,
    pub title: String,
    pub effort: Effort,
    pub status: Status,
    pub irreversible: Option<String>,
    #[serde(default)]
    pub owner: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub status: Status,
    pub impact: Impact,
    pub effort: Effort,
    pub pillar: Option<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    pub source: String,
    pub reason: Option<String>,
    /// A bug fix reported from the Debug tab; it stays an idea → plan like any other.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bug: bool,
    #[serde(default)]
    pub done_when: Vec<String>,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// Files this feature expects to edit, used by the scheduler to run disjoint features in parallel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files_touched: Vec<String>,
    /// Who is building this item; committed so other machines skip it once they pull.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reserved_by: Option<String>,
}
impl Item {
    pub fn parse(text: &str) -> Result<Self> {
        let item: Self = frontmatter::parse(text)?;
        item.validate()?;
        Ok(item)
    }
    pub fn validate(&self) -> Result<()> {
        let (prefix, number) = self
            .id
            .rsplit_once('-')
            .context("id must be PREFIX-number")?;
        ensure!(
            !prefix.is_empty()
                && prefix.chars().all(|c| c.is_ascii_uppercase())
                && number.parse::<u32>().is_ok_and(|n| n > 0),
            "invalid id {}",
            self.id
        );
        ensure!(
            !self.title.trim().is_empty() && !self.source.trim().is_empty(),
            "title and source are required"
        );
        ensure!(
            !matches!(self.status, Status::Parked | Status::Rejected)
                || self.reason.as_ref().is_some_and(|s| !s.trim().is_empty()),
            "{} needs a reason",
            self.id
        );
        let mut seen = std::collections::BTreeSet::new();
        for s in &self.steps {
            ensure!(
                s.n > 0 && seen.insert(s.n) && !s.title.trim().is_empty(),
                "{} has invalid/duplicate steps",
                self.id
            );
        }
        Ok(())
    }
    /// Keep steps as flow maps so individual field edits preserve owner comments and order.
    pub fn render(&self, body: &str) -> Result<String> {
        let mut value = serde_yaml_ng::to_value(self)?;
        value
            .as_mapping_mut()
            .context("item header")?
            .remove(serde_yaml_ng::Value::String("steps".into()));
        let mut yaml = serde_yaml_ng::to_string(&value)?;
        if self.steps.is_empty() {
            yaml.push_str("steps: []\n");
        } else {
            yaml.push_str("steps:\n");
            for step in &self.steps {
                yaml.push_str(&format!("  - {}\n", serde_json::to_string(step)?));
            }
        }
        Ok(format!("---\n{yaml}---\n{body}\n"))
    }
    pub fn value_per_effort(&self) -> f64 {
        (match self.impact {
            Impact::H => 3.,
            Impact::M => 2.,
            Impact::L => 1.,
        }) / self.effort.weight()
    }
}
pub fn load(repo: &Path) -> Result<Vec<(PathBuf, Item)>> {
    super::markdown_files(&repo.join(".factory/items"))?
        .into_iter()
        .map(|p| {
            let item = Item::parse(&std::fs::read_to_string(&p)?)
                .with_context(|| p.display().to_string())?;
            Ok((p, item))
        })
        .collect()
}
pub fn prefix(repo: &Path) -> Result<String> {
    let config = crate::config::ProjectConfig::load(repo)?;
    Ok(config.id_prefix.unwrap_or_else(|| {
        repo.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .next()
            .unwrap_or('H')
            .to_ascii_uppercase()
            .to_string()
    }))
}

pub fn is_dropped_idea(item: &Item) -> bool {
    item.kind == Kind::Idea
        && matches!(item.status, Status::Parked | Status::Rejected)
        && item
            .reason
            .as_deref()
            .map(|r| {
                let low = r.trim().to_ascii_lowercase();
                low.starts_with("dropped") || low.starts_with("dismissed")
            })
            .unwrap_or(false)
}

pub fn purge_dropped_ideas(repo: &Path) -> Result<Vec<String>> {
    let mut removed = Vec::new();
    for (path, item) in load(repo)? {
        if is_dropped_idea(&item) && path.exists() {
            std::fs::remove_file(&path)?;
            removed.push(item.id);
        }
    }
    if !removed.is_empty() {
        crate::views::run(repo, false)?;
    }
    Ok(removed)
}

/// Renumber unbuilt `idea`/`considering` items (after the highest non-idea/active item)
/// so there are no gaps after dropping or deleting ideas.
/// Returns `(old_id, new_id)` pairs for every renamed item and rewrites `depends_on`.
pub fn compact_ideas(repo: &Path) -> Result<Vec<(String, String)>> {
    let pfx = prefix(repo)?;
    let tag = format!("{pfx}-");
    let me = me(repo);
    let items = load(repo)?;

    let floor = items
        .iter()
        .filter(|(_, i)| {
            !matches!(i.status, Status::Idea | Status::Considering) && !is_dropped_idea(i)
        })
        .filter_map(|(_, i)| i.id.strip_prefix(&tag).and_then(|n| n.parse::<u32>().ok()))
        .max()
        .unwrap_or(0);

    let mut movable: Vec<(u32, PathBuf, Item)> = items
        .iter()
        .filter(|(_, i)| {
            matches!(i.status, Status::Idea | Status::Considering)
                && !reserved_elsewhere(i, &me)
        })
        .filter_map(|(p, i)| {
            let n = i.id.strip_prefix(&tag)?.parse::<u32>().ok()?;
            (n > floor).then(|| (n, p.clone(), i.clone()))
        })
        .collect();
    movable.sort_by_key(|(n, _, _)| *n);

    let mut renames: Vec<(String, String)> = Vec::new();
    let mut rename_map = std::collections::BTreeMap::new();
    for (idx, (_old_n, old_path, item)) in movable.into_iter().enumerate() {
        let new_n = floor + (idx as u32) + 1;
        let new_id = format!("{pfx}-{new_n}");
        if item.id == new_id {
            continue;
        }
        let new_path = repo.join(format!(".factory/items/{new_id}.md"));
        let text = frontmatter::set_field(&std::fs::read_to_string(&old_path)?, "id", &new_id)?;
        write_atomic(&new_path, &text)?;
        if old_path != new_path && old_path.exists() {
            std::fs::remove_file(&old_path)?;
        }
        rename_map.insert(item.id.clone(), new_id.clone());
        renames.push((item.id, new_id));
    }

    if !rename_map.is_empty() {
        // Rewrite `depends_on` references in all items.
        for (path, mut item) in load(repo)? {
            let mut changed = false;
            for dep in &mut item.depends_on {
                if let Some(new_id) = rename_map.get(dep) {
                    *dep = new_id.clone();
                    changed = true;
                }
            }
            if changed {
                let raw = std::fs::read_to_string(&path)?;
                let body = raw
                    .split_once("\n---\n")
                    .map(|(_, rest)| rest.trim_end_matches('\n'))
                    .unwrap_or("");
                let updated = item.render(body)?;
                write_atomic(&path, &updated)?;
            }
        }
        crate::views::run(repo, false)?;
    }
    Ok(renames)
}

pub fn new(repo: &Path, title: String, kind: Kind, source: String) -> Result<String> {
    ensure!(
        crate::git::git(repo, &["branch", "--show-current"])?.trim() == "main",
        "ids are allocated on main"
    );
    let prefix = prefix(repo)?;
    let existing = load(repo)?;
    let tag = format!("{prefix}-");
    let mut n = existing
        .iter()
        .filter(|(_, i)| !matches!(i.status, Status::Parked | Status::Rejected))
        .filter_map(|(_, i)| i.id.strip_prefix(&tag).and_then(|n| n.parse::<u32>().ok()))
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .context("item ids exhausted")?;
    // If a stale non-dropped parked/rejected item already occupies `n`, skip it rather than clobbering.
    // If it was a dropped/dismissed idea, remove it so the new wave reuses that number cleanly.
    loop {
        let candidate = format!("{prefix}-{n}");
        if let Some((path, item)) = existing.iter().find(|(_, i)| i.id == candidate) {
            if is_dropped_idea(item) {
                let _ = std::fs::remove_file(path);
                break;
            }
            n = n.checked_add(1).context("item ids exhausted")?;
        } else {
            break;
        }
    }
    let i = Item {
        id: format!("{prefix}-{n}"),
        title,
        kind,
        status: if kind == Kind::Idea {
            Status::Idea
        } else {
            Status::Planned
        },
        impact: Impact::M,
        effort: Effort::M,
        pillar: None,
        depends_on: vec![],
        source,
        reason: None,
        bug: false,
        done_when: vec![],
        steps: vec![],
        files_touched: vec![],
        reserved_by: None,
    };
    i.validate()?;
    write_atomic(
        &repo.join(format!(".factory/items/{}.md", i.id)),
        &format!("---\n{}---\n", serde_yaml_ng::to_string(&i)?),
    )?;
    crate::views::run(repo, false)?;
    println!("{}", i.id);
    Ok(i.id)
}
pub fn move_item(repo: &Path, id: &str, status: Status, reason: Option<String>) -> Result<()> {
    let (path, mut i) = load(repo)?
        .into_iter()
        .find(|(_, i)| i.id == id)
        .context("unknown item")?;
    ensure!(
        can_move(i.status, status),
        "illegal transition {} → {}",
        i.status.as_str(),
        status.as_str()
    );
    i.status = status;
    if reason.is_some() {
        i.reason = reason.clone();
    }
    i.validate()?;
    let mut text =
        frontmatter::set_field(&std::fs::read_to_string(&path)?, "status", status.as_str())?;
    if let Some(r) = reason {
        text = frontmatter::set_field(&text, "reason", &serde_json::to_string(&r)?)?;
    }
    write_atomic(&path, &text)?;
    crate::views::run(repo, false)?;
    Ok(())
}

/// This machine's reservation name: the repo's git user, as on its commits.
pub fn me(repo: &Path) -> String {
    crate::git::git(repo, &["config", "user.name"])
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "holt".into())
}
/// True when someone other than this machine's owner has reserved the item.
pub fn reserved_elsewhere(item: &Item, me: &str) -> bool {
    item.reserved_by.as_deref().is_some_and(|r| r != me)
}
