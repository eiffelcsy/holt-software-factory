use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn custom_completion_events_and_errors_are_bounded() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_holt-agent-custom"))
        .arg("parse")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"choices":[{"message":{"content":"{\"pass\":true,\"findings\":[]}"}}],"usage":{"prompt_tokens":12,"completion_tokens":4}}"#)
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let events: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events[0]["t"], "text");
    assert_eq!(events[1]["input"], 12);
    assert_eq!(events[2]["ok"], true);
}

#[test]
fn custom_status_never_returns_a_secret() {
    let output = Command::new(env!("CARGO_BIN_EXE_holt-agent-custom"))
        .arg("status")
        .env_remove("HOLT_SECRET_REF")
        .output()
        .unwrap();
    assert!(output.status.success());
    let status: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(status["installed"], false);
    assert_eq!(status["signed_in"], false);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("sk-"));
}

#[test]
fn custom_command_keeps_exact_model_and_endpoint_without_exposing_key() {
    let dir = tempfile::tempdir().unwrap();
    let prompt = dir.path().join("prompt.md");
    std::fs::write(&prompt, "Read-only fixture").unwrap();
    let endpoint = "https://api.example.test/v1/chat/completions";
    let encoded = endpoint
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut child = Command::new(env!("CARGO_BIN_EXE_holt-agent-custom"))
        .arg("command")
        .env(
            "HOLT_SECRET_REF",
            format!("dev.holt.custom.{encoded}/v2/my-provider/vendor/model-name"),
        )
        .env("HOLT_CUSTOM_API_KEY", "fixture-secret-never-returned")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    write!(
        child.stdin.take().unwrap(),
        "{}",
        serde_json::json!({"prompt_file":prompt,"allow":{"write":[]}})
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let command: Value = serde_json::from_slice(&output.stdout).unwrap();
    let body: Value = serde_json::from_str(command["stdin"].as_str().unwrap()).unwrap();
    assert_eq!(body["model"], "vendor/model-name");
    assert_eq!(
        command["argv"].as_array().unwrap().last().unwrap(),
        endpoint
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("fixture-secret-never-returned"));
}

#[test]
fn custom_build_command_selects_tool_runner_with_bounded_worktree_permissions() {
    let directory = tempfile::tempdir().unwrap();
    let prompt = directory.path().join("prompt.md");
    std::fs::write(&prompt, "Implement and test the step").unwrap();
    let endpoint = "https://api.example.test/v1/chat/completions";
    let encoded = endpoint
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let mut child = Command::new(env!("CARGO_BIN_EXE_holt-agent-custom"))
        .arg("command")
        .env(
            "HOLT_SECRET_REF",
            format!("dev.holt.custom.{encoded}/v2/provider/model"),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    write!(
        child.stdin.take().unwrap(),
        "{}",
        serde_json::json!({
            "prompt_file":prompt,"worktree":directory.path(),"model":"override-model",
            "allow":{"write":[directory.path()]},"caps":{"max_turns":4,"max_tokens":1000}
        })
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let command: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(command["argv"][1], "run");
    let payload: Value = serde_json::from_str(command["stdin"].as_str().unwrap()).unwrap();
    assert_eq!(payload["model"], "override-model");
    assert_eq!(payload["caps"]["max_turns"], 4);
    assert_eq!(
        payload["worktree"],
        directory.path().canonicalize().unwrap().to_str().unwrap()
    );
}
