//! Long-form document headers.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Reference,
    Review,
    Research,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocHeader {
    pub kind: Kind,
    #[serde(default)]
    pub paths: Vec<String>,
}
impl DocHeader {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.kind == Kind::Reference || self.paths.is_empty(),
            "paths only belong on reference docs"
        );
        Ok(())
    }
}
