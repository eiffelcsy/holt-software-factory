//! Area rules with explicit enforcement.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub slug: String,
    pub paths: Vec<String>,
    pub enforced_by: Vec<String>,
}
impl Rule {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.slug.trim().is_empty()
                && !self.paths.is_empty()
                && !self.enforced_by.is_empty()
                && self.enforced_by.iter().all(|s| !s.trim().is_empty()),
            "rule {} needs paths and enforced_by",
            self.slug
        );
        Ok(())
    }
}
