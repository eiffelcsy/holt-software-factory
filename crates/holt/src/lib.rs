//! Holt's library: everything the `holt` binary does, so the app (H-10) and tests reuse it.
//! Module map and boundaries: docs/architecture.md. What to build in each: .factory/items/.

pub const BUILD_ID: &str = env!("HOLT_BUILD_ID");

pub mod adapter;
pub mod api;
pub mod check;
pub mod codebase_map;
pub mod config;
pub mod foreman;
pub mod git;
pub mod keychain;
pub mod mcp;
pub mod records;
pub mod state;
pub mod sync_agents;
pub mod views;
