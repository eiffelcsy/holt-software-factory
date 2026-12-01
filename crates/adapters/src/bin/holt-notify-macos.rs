//! Native sitting notifications, kept outside the portable core.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::io::{self, Read};
fn script(title: &str, body: &str) -> Result<String> {
    Ok(format!(
        "display notification {} with title {}",
        serde_json::to_string(body)?,
        serde_json::to_string(title)?
    ))
}
fn main() -> Result<()> {
    ensure!(
        std::env::args().nth(1).as_deref() == Some("notify"),
        "expected notify"
    );
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let v: Value = serde_json::from_str(&input)?;
    let out = std::process::Command::new("osascript")
        .args([
            "-e",
            &script(
                v["title"].as_str().unwrap_or("Holt"),
                v["body"].as_str().unwrap_or("Decisions are ready"),
            )?,
        ])
        .output()?;
    ensure!(
        out.status.success(),
        "notification failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    println!("{}", json!({"ok":true}));
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn external_text_stays_inside_quoted_notification_literals() {
        let actual = super::script("A \"quote\"", "x\\y\nnext").unwrap();
        assert_eq!(
            actual,
            r#"display notification "x\\y\nnext" with title "A \"quote\"""#
        );
    }
}
