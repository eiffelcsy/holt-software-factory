//! Vendor-neutral external command protocol. Vendor details live in adapter executables.
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
#[derive(Debug, Serialize, Deserialize)]
pub struct Allow {
    pub read: Vec<PathBuf>,
    pub write: Vec<PathBuf>,
    pub shell: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Caps {
    pub max_turns: u32,
    pub max_tokens: u64,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct CommandRequest {
    pub prompt_file: PathBuf,
    pub model: Option<String>,
    pub worktree: PathBuf,
    pub allow: Allow,
    pub caps: Caps,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct AgentCommand {
    pub argv: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub stdin: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Event {
    Text {
        s: String,
    },
    Usage {
        input: u64,
        output: u64,
        #[serde(default)]
        cache_read: u64,
        #[serde(default)]
        cache_write: u64,
        unit: String,
    },
    Limit {
        reset_at: Option<String>,
    },
    Done {
        ok: bool,
        summary: String,
    },
}
pub fn call<T: Serialize, R: serde::de::DeserializeOwned>(
    adapter: &str,
    method: &str,
    input: &T,
) -> Result<R> {
    let mut child = Command::new(adapter)
        .arg(method)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("start adapter {adapter}"))?;
    child
        .stdin
        .take()
        .context("missing adapter stdin")?
        .write_all(&serde_json::to_vec(input)?)?;
    let out = child.wait_with_output()?;
    ensure!(
        out.status.success(),
        "adapter {adapter} {method}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}
