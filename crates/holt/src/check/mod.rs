//! `holt check [quick|standard|full]`: the project's commands plus Holt's built-in checks (SPEC §8). H-1, H-2.

pub mod baseline;
pub mod irreversible;
pub mod levels;
pub mod risk;
pub mod size;
pub mod stale;

use anyhow::{Context, Result};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

/// Globs as Node's `path.matchesGlob` reads them: `*` stops at `/`, `**` crosses it, `**/x` matches a top-level `x`.
pub fn glob_set(patterns: &[String]) -> Result<GlobSet> {
    let mut set = GlobSetBuilder::new();
    for p in patterns {
        set.add(
            GlobBuilder::new(p)
                .literal_separator(true)
                .build()
                .with_context(|| format!("bad glob {p}"))?,
        );
    }
    Ok(set.build()?)
}

#[cfg(test)]
mod tests {
    use super::glob_set;

    #[test]
    fn globs_match_like_node() {
        let g = |p: &str, f: &str| glob_set(&[p.to_string()]).unwrap().is_match(f);
        assert!(g("**/*.md", "README.md"));
        assert!(g("**/*.md", "docs/a/b.md"));
        assert!(g("docs/**", "docs/a.md"));
        assert!(!g("src/*.ts", "src/main/a.ts"));
        assert!(g("src/renderer/**/*.tsx", "src/renderer/a.tsx"));
        assert!(g("**/__tests__/**", "src/main/__tests__/x.test.ts"));
    }
}

pub mod python;
