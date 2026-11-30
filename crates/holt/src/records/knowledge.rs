//! `knowledge/<slug>.md`: preference, lesson, reference (SPEC §4.5). H-2, H-3.

use anyhow::{bail, Context, Result};
use std::path::Path;

/// `holt import memory <dir>`: agent memory files → `.factory/knowledge/<slug>.md`. The memory's `type` (top level or
/// under `metadata:`) maps feedback and user → preference, project → lesson, reference → reference. An index
/// (`MEMORY.md`) and an existing knowledge file are skipped.
pub fn import_memory(dir: &Path, repo: &Path) -> Result<u8> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("{}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "md") && !p.ends_with("MEMORY.md"))
        .collect();
    names.sort();
    let (mut wrote, mut skipped) = (0, 0);
    for path in names {
        let text = std::fs::read_to_string(&path)?;
        let (kind, body) = memory(&text).with_context(|| format!("{}", path.display()))?;
        let slug = path.file_stem().unwrap().to_string_lossy();
        let out = repo.join(".factory/knowledge").join(format!("{slug}.md"));
        if out.exists() {
            skipped += 1;
            continue;
        }
        super::write_atomic(&out, &format!("---\ntype: {kind}\n---\n{}\n", body.trim()))?;
        wrote += 1;
    }
    println!("Knowledge: {wrote} written, {skipped} already there.");
    Ok(0)
}

/// The knowledge type and body of one memory file.
fn memory(text: &str) -> Result<(&'static str, &str)> {
    let rest = text.strip_prefix("---\n").context("no front matter")?;
    let end = rest.find("\n---\n").context("front matter doesn't end")?;
    let front: serde_yaml_ng::Value = serde_yaml_ng::from_str(&rest[..end])?;
    let ty = front
        .get("type")
        .or_else(|| front.get("metadata").and_then(|m| m.get("type")));
    let kind = match ty.and_then(|t| t.as_str()) {
        Some("feedback" | "user" | "preference") => "preference",
        Some("project" | "lesson") => "lesson",
        Some("reference") => "reference",
        other => bail!("unknown memory type {other:?}"),
    };
    Ok((kind, &rest[end + 5..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_otty_memories() {
        let d = tempfile::tempdir().unwrap();
        let mem = d.path().join("memory");
        std::fs::create_dir(&mem).unwrap();
        std::fs::write(
            mem.join("effort-not-time.md"),
            include_str!("../../tests/fixtures/otty/memory-feedback.md"),
        )
        .unwrap();
        std::fs::write(
            mem.join("launch.md"),
            "---\nname: launch\ntype: project\n---\nDecided.\n",
        )
        .unwrap();
        std::fs::write(mem.join("MEMORY.md"), "- [x](x.md)\n").unwrap();
        assert_eq!(import_memory(&mem, d.path()).unwrap(), 0);
        let k = std::fs::read_to_string(d.path().join(".factory/knowledge/effort-not-time.md"))
            .unwrap();
        assert!(
            k.starts_with("---\ntype: preference\n---\nEstimates in Otty's docs are effort only")
        );
        let k = std::fs::read_to_string(d.path().join(".factory/knowledge/launch.md")).unwrap();
        assert_eq!(k, "---\ntype: lesson\n---\nDecided.\n");
        assert!(!d.path().join(".factory/knowledge/MEMORY.md").exists());
        assert!(memory("---\ntype: other\n---\nx").is_err());
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Preference,
    Lesson,
    Reference,
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Knowledge {
    pub r#type: Kind,
}
