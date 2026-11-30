//! The daemon: one timer, picks work, starts runs, merges, reports (SPEC §7). H-5 onward.

pub mod merge;
pub mod pace;
pub mod prompt;
pub mod report;
pub mod run;
pub mod schedule;
pub mod service;
