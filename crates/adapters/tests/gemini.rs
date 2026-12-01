use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};
#[test]
fn pretty_printed_gemini_json_reaches_the_normalized_protocol() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_holt-agent-gemini"))
        .arg("parse")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let response = json!({"response":"{\"pass\":true,\"findings\":[]}","stats":{"models":{"model":{"tokens":{"prompt":12,"candidates":3,"cached":5}}}}});
    let payload = format!(
        "Loaded cached credentials.\n[notice] starting\n{}\nFinished.\n",
        serde_json::to_string_pretty(&response).unwrap()
    );
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let rows: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows[0]["t"], "text");
    assert_eq!(rows[1]["input"], 12);
    assert_eq!(rows[2]["ok"], true);
}
#[test]
fn gemini_read_only_stages_do_not_use_edit_approval_mode() {
    let dir = std::env::temp_dir().join(format!(
        "holt-gemini-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let prompt = dir.join("prompt");
    std::fs::write(&prompt, "Review only").unwrap();
    let command = holt_adapters::command(
        "gemini",
        &json!({"prompt_file":prompt,"allow":{"write":[]}}),
    )
    .unwrap();
    assert!(command["argv"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "plan"));
    assert!(!command["argv"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "auto_edit"));
    std::fs::remove_file(prompt).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
