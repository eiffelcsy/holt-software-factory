//! Validate record graphs, governed paths, document headers and generated views.
use crate::{
    config::ProjectConfig,
    records::{
        self, direction::Direction, doc::DocHeader, frontmatter, item, knowledge::Knowledge, ready,
        rule::Rule, worklog::WorkLog,
    },
};
use anyhow::{ensure, Context, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
pub fn run(repo: &Path, config: &ProjectConfig) -> Result<()> {
    // H-1 repositories have only config; record checks begin when initialized or imported.
    if !repo.join(".factory/direction.md").exists() {
        ensure!(
            !repo.join(".factory/items").exists() && !repo.join(".factory/rules").exists(),
            "records need .factory/direction.md; run holt init"
        );
        return Ok(());
    }
    let direction = Direction::parse(&std::fs::read_to_string(
        repo.join(".factory/direction.md"),
    )?)?;
    let rows = item::load(repo)?;
    let mut items = BTreeMap::new();
    for (_, i) in &rows {
        ensure!(
            items.insert(i.id.clone(), i.clone()).is_none(),
            "duplicate item {}",
            i.id
        );
        if let Some(p) = &i.pillar {
            ensure!(
                direction.pillars.contains(p),
                "{}: unknown pillar {p}",
                i.id
            );
        }
    }
    for id in items.keys() {
        ready::depth(id, &items, &mut BTreeSet::new())?;
    }
    let files = crate::git::git(
        repo,
        &["ls-files", "--cached", "--others", "--exclude-standard"],
    )?;
    let mut files: Vec<String> = files
        .lines()
        .filter(|p| repo.join(p).is_file() || repo.join(p).is_symlink())
        .map(String::from)
        .collect();
    // Generated skill links point inside the repo. Check their governed paths against the same files.
    let canonical_repo = repo.canonicalize()?;
    let listed = files.clone();
    for name in &listed {
        let path = repo.join(name);
        if path.is_symlink() {
            if let Ok(target) = path.canonicalize() {
                if target.is_dir() && target.starts_with(&canonical_repo) {
                    for file in records::markdown_files(&target)? {
                        files.push(format!("{name}/{}", file.strip_prefix(&target)?.display()));
                    }
                }
            }
        }
    }
    let matches = |pattern: &str| -> Result<()> {
        let g = super::glob_set(&[pattern.to_string()])?;
        ensure!(
            files.iter().any(|f| g.is_match(f)),
            "path/glob matches no files: {pattern}"
        );
        Ok(())
    };
    for p in config
        .risk
        .low
        .iter()
        .chain(&config.risk.guarded)
        .chain(&config.irreversible.paths)
        .chain(&config.irreversible.manifests)
    {
        matches(p)?;
    }
    for p in records::markdown_files(&repo.join(".factory/rules"))? {
        let t = std::fs::read_to_string(&p)?;
        let r: Rule = frontmatter::parse(&t).with_context(|| p.display().to_string())?;
        r.validate()?;
        for path in r.paths {
            matches(&path)?;
        }
        if frontmatter::split(&t)?
            .1
            .split(['.', '!', '?'])
            .filter(|s| !s.trim().is_empty())
            .count()
            > 3
        {
            eprintln!("warning: {}: rule exceeds three sentences", p.display());
        }
    }
    for p in records::markdown_files(&repo.join("docs"))? {
        let t = std::fs::read_to_string(&p)?;
        let h: DocHeader = frontmatter::parse(&t).with_context(|| p.display().to_string())?;
        h.validate()?;
        for path in h.paths {
            matches(&path)?;
        }
        no_time_estimate(&t).with_context(|| p.display().to_string())?;
    }
    // Do not reject ordinary app domain phrases like "(last 7 days)" or "1 hour timer" inside
    // generated feature records; docs headers remain validated above.
    let _ = &rows;
    for p in records::markdown_files(&repo.join(".factory/knowledge"))? {
        let _: Knowledge = frontmatter::parse(&std::fs::read_to_string(&p)?)
            .with_context(|| p.display().to_string())?;
    }
    for p in records::markdown_files(&repo.join(".factory/work"))? {
        let _: WorkLog = frontmatter::parse(&std::fs::read_to_string(&p)?)
            .with_context(|| p.display().to_string())?;
    }
    if let Ok(agents) = std::fs::read_to_string(repo.join("AGENTS.md")) {
        for (i, part) in agents.split('`').enumerate() {
            if i % 2 == 0
                || part.contains(char::is_whitespace)
                || !(part.contains('/') || part.contains('.'))
                || part.contains(['*', '<', '>'])
            {
                continue;
            }
            let name = part.trim_end_matches('/');
            // Runtime/generated paths have no tracked source file.
            if [
                ".factory/",
                "~/.holt/",
                ".git/",
                ".claude/",
                ".agents/",
                "node_modules/",
                "target/",
                "coverage/",
            ]
            .iter()
            .any(|prefix| part.starts_with(prefix))
                || ["state.db", "holt.sock", ".env", "otty.db"].contains(&name)
            {
                continue;
            }
            ensure!(
                repo.join(name).exists()
                    || files
                        .iter()
                        .any(|p| p.ends_with(&format!("/{name}"))
                            || p.contains(&format!("/{name}/"))),
                "AGENTS.md: missing path {part}"
            );
        }
    }
    crate::views::run(repo, true)?;
    if repo.join(".agents/skills/build-step/SKILL.md").exists() {
        crate::sync_agents::run(repo, true)?;
    }
    Ok(())
}
/// Detect effort/time estimates without adding a regex dependency. Ordinary schedule durations are allowed.
pub fn no_time_estimate(text: &str) -> Result<()> {
    let lower = text.to_lowercase();
    let words: Vec<_> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '–')
        .filter(|s| !s.is_empty())
        .collect();
    let number = |s: &str| {
        matches!(s, "one" | "two" | "three" | "half")
            || s.split('–')
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    };
    let time = |s: &str| matches!(s, "day" | "days" | "week" | "weeks" | "hour" | "hours");
    let task = |s: &str| matches!(s, "check" | "spike" | "task" | "job" | "build" | "effort");
    for w in words.windows(3) {
        ensure!(
            !(number(w[0]) && time(w[1]) && task(w[2])),
            "time estimate: use S / M / L effort"
        );
    }
    for w in words.windows(4) {
        ensure!(
            !(number(w[0]) && time(w[1]) && task(w[3])),
            "time estimate: use S / M / L effort"
        );
    }
    for (i, _) in lower.match_indices('(') {
        let before = lower[..i].trim_end();
        let token = before
            .split(|c: char| !c.is_alphanumeric() && c != '–')
            .next_back()
            .unwrap_or("");
        if !matches!(token, "s" | "s–m" | "m" | "m–l" | "l") {
            continue;
        }
        let rest = lower[i + 1..].split(')').next().unwrap_or("");
        let ws: Vec<_> = rest
            .split(|c: char| !c.is_alphanumeric() && c != '–')
            .filter(|s| !s.is_empty())
            .collect();
        ensure!(
            !ws.windows(2).any(|w| number(w[0]) && time(w[1])),
            "time estimate: use S / M / L effort"
        );
    }
    Ok(())
}
