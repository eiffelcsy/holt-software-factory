//! Typed records in `.factory/` and `docs/` (SPEC §4): parse, validate, write back. H-2.

pub mod direction;
pub mod doc;
pub mod frontmatter;
pub mod import_otty;
pub mod item;
pub mod knowledge;
pub mod rule;
pub mod worklog;

use anyhow::Result;
use std::path::Path;

/// Write through a temp file in the same directory, then rename, so a reader never sees half a file.
pub fn write_atomic(path: &Path, text: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("holt-tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}
