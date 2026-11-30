//! Risk level of a change from the paths it touches: low, normal, guarded. H-1.
//!
//! A file in `guarded` is guarded even when a `low` glob also matches it; a file in neither is normal; a change takes
//! the class of its riskiest file; no changed files is low.

use crate::config::{self, ProjectConfig};
use anyhow::Result;
use globset::GlobSet;
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    Low,
    Normal,
    Guarded,
}

impl std::fmt::Display for Class {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Class::Low => "low",
            Class::Normal => "normal",
            Class::Guarded => "guarded",
        })
    }
}

pub struct Risk {
    guarded: GlobSet,
    low: GlobSet,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Verdict {
    pub class: Class,
    /// Every file of that class, sorted.
    pub files: Vec<String>,
}

impl Risk {
    pub fn new(risk: &config::Risk) -> Result<Self> {
        Ok(Self {
            guarded: super::glob_set(&risk.guarded)?,
            low: super::glob_set(&risk.low)?,
        })
    }

    pub fn class_of(&self, file: &str) -> Class {
        if self.guarded.is_match(file) {
            Class::Guarded
        } else if self.low.is_match(file) {
            Class::Low
        } else {
            Class::Normal
        }
    }

    pub fn classify(&self, files: &[String]) -> Verdict {
        let classes: Vec<_> = files.iter().map(|f| self.class_of(f)).collect();
        let class = classes.iter().copied().max().unwrap_or(Class::Low);
        let mut set: Vec<_> = files
            .iter()
            .zip(&classes)
            .filter(|(_, c)| **c == class)
            .map(|(f, _)| f.clone())
            .collect();
        set.sort();
        Verdict { class, files: set }
    }
}

/// `holt check risk [--json]`.
pub fn run(repo: &Path, config: &ProjectConfig, json: bool) -> Result<u8> {
    let changed = crate::git::changed_files(repo, &config.base);
    let v = Risk::new(&config.risk)?.classify(&changed);
    if json {
        #[derive(Serialize)]
        struct Out<'a> {
            #[serde(flatten)]
            v: &'a Verdict,
            changed: usize,
        }
        println!(
            "{}",
            serde_json::to_string(&Out {
                v: &v,
                changed: changed.len()
            })?
        );
    } else {
        println!(
            "Risk: {} ({} files changed since {})",
            v.class,
            changed.len(),
            config.base
        );
        if !v.files.is_empty() {
            println!("Set by:");
        }
        for f in &v.files {
            println!("• {f}");
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    // Ported from Otty's tools/verify/__tests__/risk.test.ts.
    fn kit() -> Risk {
        Risk::new(&config::Risk {
            guarded: strings(&["src/main/act/**", "src/main/web.ts", "tools/verify/**"]),
            low: strings(&["docs/**", "**/__tests__/**", "tools/**", "**/*.md"]),
        })
        .unwrap()
    }

    #[test]
    fn class_of() {
        let r = kit();
        assert_eq!(r.class_of("src/main/llm.ts"), Class::Normal);
        for low in [
            "docs/DEVLOG.md",
            "README.md",
            "src/main/__tests__/llm.test.ts",
            "tools/eval/compare.mjs",
        ] {
            assert_eq!(r.class_of(low), Class::Low, "{low}");
        }
        assert_eq!(r.class_of("tools/verify/lint.mjs"), Class::Guarded);
        assert_eq!(
            r.class_of("src/main/act/__tests__/risk.test.ts"),
            Class::Guarded
        );
        let none = Risk::new(&config::Risk::default()).unwrap();
        assert_eq!(none.class_of("docs/a.md"), Class::Normal);
    }

    #[test]
    fn classify() {
        let r = kit();
        let v = r.classify(&strings(&[
            "docs/DEVLOG.md",
            "src/main/web.ts",
            "src/main/llm.ts",
            "src/main/act/open.ts",
        ]));
        assert_eq!(
            v,
            Verdict {
                class: Class::Guarded,
                files: strings(&["src/main/act/open.ts", "src/main/web.ts"])
            }
        );
        let v = r.classify(&strings(&["docs/DEVLOG.md", "src/main/llm.ts"]));
        assert_eq!(
            v,
            Verdict {
                class: Class::Normal,
                files: strings(&["src/main/llm.ts"])
            }
        );
        let v = r.classify(&strings(&["docs/DEVLOG.md", "README.md"]));
        assert_eq!(
            v,
            Verdict {
                class: Class::Low,
                files: strings(&["README.md", "docs/DEVLOG.md"])
            }
        );
        assert_eq!(
            r.classify(&[]),
            Verdict {
                class: Class::Low,
                files: vec![]
            }
        );
    }

    #[test]
    fn ottys_risk_config() {
        let c = ProjectConfig::parse(include_str!("../../assets/otty/config.yaml")).unwrap();
        let r = Risk::new(&c.risk).unwrap();
        let cases = [
            ("src/main/toolSafety.ts", Class::Guarded),
            ("src/main/act/risk.ts", Class::Guarded),
            ("src/main/pageReader.ts", Class::Guarded),
            ("src/shared/secrets.ts", Class::Guarded),
            ("src/main/memory/guard.ts", Class::Guarded),
            ("src/main/store/db.ts", Class::Guarded),
            ("src/preload/index.ts", Class::Guarded),
            ("csp.config.ts", Class::Guarded),
            ("src/main/prompts.ts", Class::Guarded),
            (".factory/config.yaml", Class::Guarded), // was tools/verify/risk.mjs
            (".factory/baselines/coverage.json", Class::Guarded),
            ("tools/smoke/app/main.ts", Class::Guarded),
            (".claude/settings.json", Class::Guarded),
            (".github/workflows/ci.yml", Class::Guarded),
            ("src/main/llm.ts", Class::Normal),
            ("src/renderer/src/panel/Markdown.tsx", Class::Normal),
            ("tools/smoke/specs/launch.smoke.ts", Class::Low),
            ("src/main/__tests__/llm.test.ts", Class::Low),
            ("docs/BRAINSTORM.md", Class::Low),
            ("CLAUDE.md", Class::Low),
        ];
        for (file, class) in cases {
            assert_eq!(r.class_of(file), class, "{file}");
        }
    }
}
