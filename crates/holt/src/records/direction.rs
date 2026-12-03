//! Direction sections and pillar names.
use anyhow::{ensure, Result};
use std::collections::BTreeSet;
pub struct Direction {
    pub pillars: BTreeSet<String>,
}
impl Direction {
    pub fn parse(text: &str) -> Result<Self> {
        for section in ["Vision", "Pillars", "Now", "Never"] {
            ensure!(
                text.lines().any(|l| l.trim() == format!("## {section}")),
                "direction missing ## {section}"
            );
        }
        let mut inside = false;
        let mut pillars = BTreeSet::new();
        for line in text.lines() {
            if line.starts_with("## ") {
                inside = line.trim() == "## Pillars";
            }
            if inside {
                if let Some(rest) = line.trim().strip_prefix("- **") {
                    if let Some((name, _)) = rest.split_once("**") {
                        pillars.insert(name.to_lowercase());
                    }
                }
            }
        }
        Ok(Self { pillars })
    }
}
