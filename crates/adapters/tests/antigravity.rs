use serde_json::{json, Value};
#[test]
fn antigravity_result_and_quota_errors_are_normalized() {
    let result = json!({"event":"result","result":{"status":"SUCCESS","response":"{\"pass\":true,\"findings\":[]}","usage":{"input_tokens":12,"output_tokens":3,"cache_read_tokens":5}}});
    let rows = holt_adapters::parse("antigravity", &result);
    assert_eq!(rows[0]["t"], "text");
    assert_eq!(rows[1]["input"], 12);
    assert_eq!(rows[2]["ok"], true);
    let failure = json!({"event":"result","result":{"status":"ERROR","error":"quota exceeded"}});
    let rows = holt_adapters::parse("antigravity", &failure);
    assert!(rows.iter().any(|v| v["t"] == "done" && v["ok"] == false));
    let denied = json!({"event":"result","result":{"status":"SUCCESS","response":"","usage":{"input_tokens":10,"output_tokens":2},"denied_actions":[{"action":"command","display_name":"Bash"}]}});
    let rows = holt_adapters::parse("antigravity", &denied);
    assert!(!rows.iter().any(|v| v["t"] == "text"));
    let done = rows.iter().find(|v| v["t"] == "done").unwrap();
    assert_eq!(done["ok"], false);
    assert!(done["summary"].as_str().unwrap().contains("Bash"));
}
#[test]
fn antigravity_prompt_is_streamed_and_read_only_mode_is_explicit() {
    let dir = std::env::temp_dir().join(format!(
        "holt-agy-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let prompt = dir.join("prompt");
    std::fs::write(&prompt, "Review this\nquoted task").unwrap();
    let command = holt_adapters::command(
        "antigravity",
        &json!({"prompt_file":prompt,"allow":{"write":[]}}),
    )
    .unwrap();
    let input: Value = serde_json::from_str(command["stdin"].as_str().unwrap()).unwrap();
    assert_eq!(input["message"]["content"], "Review this\nquoted task");
    let argv: Vec<String> = serde_json::from_value(command["argv"].clone()).unwrap();
    assert!(argv.iter().any(|v| v == "plan"));
    let settings_idx = argv.iter().position(|v| v == "--settings").unwrap();
    let settings: Value = serde_json::from_str(&argv[settings_idx + 1]).unwrap();
    assert_eq!(
        settings["permissions"]["deny"],
        json!(["write_file(*)", "command(*)"])
    );

    let build = holt_adapters::command(
        "antigravity",
        &json!({"prompt_file":prompt,"allow":{"write":[dir],"shell":["git *","holt check *"]}}),
    )
    .unwrap();
    let build_argv: Vec<String> = serde_json::from_value(build["argv"].clone()).unwrap();
    assert!(build_argv.iter().any(|v| v == "accept-edits"));
    let settings_idx = build_argv.iter().position(|v| v == "--settings").unwrap();
    let build_settings: Value = serde_json::from_str(&build_argv[settings_idx + 1]).unwrap();
    assert_eq!(
        build_settings["permissions"]["allow"],
        json!(["command(*)"])
    );
    std::fs::remove_file(prompt).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
#[test]
fn antigravity_stream_ignores_non_json_diagnostic_lines() {
    let stream = concat!(
        "Loaded cached credentials.\n",
        "[warn] ignoring banner\n",
        "[unclosed\n",
        "{\"event\":\"init\"}\n",
        "{\"event\":\"result\",\"result\":{\"status\":\"SUCCESS\",\"response\":\"{\\\"pass\\\":true,\\\"findings\\\":[]}\",\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}}\n",
        "trailing noise"
    );
    let mut out = Vec::new();
    holt_adapters::parse_stream("antigravity", stream.as_bytes(), &mut out).unwrap();
    let rows: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["t"], "text");
    assert_eq!(rows[2]["ok"], true);
}

#[test]
fn weekly_quota_preserves_the_observed_relative_reset() {
    let error = "You've reached your individual weekly usage limit set by your administrator. It resets in 161h21m26s. Contact your administrator if you need a higher limit.";
    let rows = holt_adapters::parse(
        "antigravity",
        &json!({"event":"result","result":{"status":"ERROR","response":"","error":error}}),
    );
    let limit = rows.iter().find(|v| v["t"] == "limit").unwrap();
    assert_eq!(limit["reset_after_seconds"], 580886u64);
    for duration in ["999999999999999999999999h", "12", "days", "0s", "1hour"] {
        let rows = holt_adapters::parse(
            "antigravity",
            &json!({"error":format!("usage limit resets in {duration}")}),
        );
        assert!(rows.iter().find(|v| v["t"] == "limit").unwrap()["reset_after_seconds"].is_null());
    }
}
