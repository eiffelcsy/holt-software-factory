//! `holt check [quick|standard|full]`: the project's commands plus Holt's built-in checks (SPEC §8). H-1, H-2.

pub mod baseline;
pub mod irreversible;
pub mod levels;
pub mod risk;
pub mod size;
pub mod stale;
