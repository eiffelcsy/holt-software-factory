//! Vendor-neutral external command protocol. Vendor details live in adapter executables.
use crate::platform::CommandExt;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::PathBuf,
    process::Stdio,
    time::{Duration, Instant},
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
    #[serde(default)]
    pub response_max_tokens: u64,
    #[serde(default)]
    pub request_timeout_seconds: u64,
    #[serde(default)]
    pub request_connect_timeout_seconds: u64,
    #[serde(default)]
    pub request_retries: u32,
}
impl Caps {
    #[must_use]
    pub fn bounded(self) -> Self {
        self
    }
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
        #[serde(default)]
        units: Option<f64>,
        #[serde(default)]
        cost_usd: Option<f64>,
    },
    Limit {
        reset_at: Option<String>,
        #[serde(default)]
        reset_after_seconds: Option<u64>,
        #[serde(default)]
        reason: Option<String>,
    },
    Done {
        ok: bool,
        summary: String,
    },
}
/// A bare adapter name resolves next to this binary first, so the bundled adapters work whatever the
/// service's PATH; a path, or a name with no sibling, is used as given.
pub fn executable(adapter: &str) -> PathBuf {
    let dir = std::env::current_exe().ok();
    resolve(dir.as_deref().and_then(std::path::Path::parent), adapter)
}
fn resolve(dir: Option<&std::path::Path>, adapter: &str) -> PathBuf {
    let sibling = dir
        .filter(|_| !adapter.contains(['/', '\\']))
        .map(|d| {
            if std::path::Path::new(adapter).extension().is_none() {
                d.join(format!("{adapter}{}", std::env::consts::EXE_SUFFIX))
            } else {
                d.join(adapter)
            }
        })
        .filter(|p| p.is_file());
    sibling.unwrap_or_else(|| PathBuf::from(adapter))
}
pub fn call<T: Serialize, R: serde::de::DeserializeOwned>(
    adapter: &str,
    method: &str,
    input: &T,
) -> Result<R> {
    call_bounded(adapter, method, input, Duration::from_secs(30))
}
pub fn call_with_env<T: Serialize, R: serde::de::DeserializeOwned>(
    adapter: &str,
    method: &str,
    input: &T,
    env: &[(&str, &str)],
) -> Result<R> {
    call_bounded_env(adapter, method, input, Duration::from_secs(30), env)
}
fn call_bounded<T: Serialize, R: serde::de::DeserializeOwned>(
    adapter: &str,
    method: &str,
    input: &T,
    timeout: Duration,
) -> Result<R> {
    call_bounded_env(adapter, method, input, timeout, &[])
}
fn call_bounded_env<T: Serialize, R: serde::de::DeserializeOwned>(
    adapter: &str,
    method: &str,
    input: &T,
    timeout: Duration,
    env: &[(&str, &str)],
) -> Result<R> {
    let mut command = holt_platform::command(executable(adapter));
    command
        .arg(method)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        if !value.is_empty() {
            command.env(key, value);
        }
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("start adapter {adapter}"))?;
    let pid = child.id();
    let data = serde_json::to_vec(input)?;
    let mut stdin = child.stdin.take().context("adapter stdin")?;
    let write = std::thread::spawn(move || stdin.write_all(&data));
    let stdout = child.stdout.take().context("adapter stdout")?;
    let stderr = child.stderr.take().context("adapter stderr")?;
    let output = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stdout
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut buf)
            .map(|_| buf)
    });
    let errors = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stderr
            .take(1024 * 1024 + 1)
            .read_to_end(&mut buf)
            .map(|_| buf)
    });
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= timeout {
            timed_out = true;
            holt_platform::kill_tree(pid, true);
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // A command adapter must not leave background descendants holding its output pipes.
    holt_platform::kill_tree(pid, true);
    let written = write
        .join()
        .map_err(|_| anyhow::anyhow!("adapter input thread failed"))?;
    let out = output
        .join()
        .map_err(|_| anyhow::anyhow!("adapter output thread failed"))??;
    let err = errors
        .join()
        .map_err(|_| anyhow::anyhow!("adapter error thread failed"))??;
    ensure!(!timed_out, "adapter {adapter} {method} timed out");
    written?;
    ensure!(
        out.len() <= 8 * 1024 * 1024,
        "adapter response exceeds 8 MiB"
    );
    ensure!(
        status.success(),
        "adapter {adapter} {method}: {}",
        String::from_utf8_lossy(&err)
    );
    Ok(serde_json::from_slice(&out)?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn bare_adapter_names_prefer_the_bundled_sibling() {
        let d = tempfile::tempdir().unwrap();
        let sibling = d
            .path()
            .join(format!("holt-agent-x{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&sibling, "").unwrap();
        assert_eq!(resolve(Some(d.path()), "holt-agent-x"), sibling);
        assert_eq!(
            resolve(Some(d.path()), "holt-agent-y"),
            PathBuf::from("holt-agent-y")
        );
        assert_eq!(resolve(Some(d.path()), "/opt/a"), PathBuf::from("/opt/a"));
    }
    #[test]
    fn a_hung_adapter_is_terminated() {
        let d = tempfile::tempdir().unwrap();
        let script = d
            .path()
            .join(if cfg!(windows) { "hung.ps1" } else { "hung" });
        std::fs::write(
            &script,
            if cfg!(windows) {
                "Start-Sleep -Seconds 30\n"
            } else {
                "#!/bin/sh\nsleep 30\n"
            },
        )
        .unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let start = Instant::now();
        let result: Result<serde_json::Value> = call_bounded(
            script.to_str().unwrap(),
            "command",
            &serde_json::json!({}),
            Duration::from_millis(30),
        );
        assert!(result.unwrap_err().to_string().contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
