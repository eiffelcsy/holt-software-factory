//! Work-log headers; freshness enforcement lands in H-4.
use serde::{Deserialize, Serialize};
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkLog {
    pub item: String,
    pub step: u32,
    pub agent: String,
    pub updated: String,
}
