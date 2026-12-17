//! Owner-defined model credentials stored through Apple's stable Security tool.
//!
//! Holt itself is ad-hoc signed during development. Binding Keychain ACLs directly
//! to a rebuilt Holt binary makes macOS prompt after every build. Items written via
//! `/usr/bin/security` are instead trusted to Apple's stably signed tool, while Holt
//! never puts a secret in an argv, config file, log or adapter event.
#[cfg(not(windows))]
use anyhow::bail;
use anyhow::Result;
#[cfg(target_os = "macos")]
use anyhow::{ensure, Context};
#[cfg(target_os = "macos")]
use std::{io::Write, process::Stdio};

#[cfg(target_os = "macos")]
const SECURITY: &str = "/usr/bin/security";
#[cfg(target_os = "macos")]
const CUSTOM_PREFIX: &str = "dev.holt.custom.";
#[cfg(target_os = "macos")]
const STABLE_PREFIX: &str = "dev.holt.custom.v2.";

#[cfg(not(any(target_os = "macos", windows)))]
pub fn get(_: &str, _: &str) -> Result<String> {
    bail!("custom model Keychain storage requires macOS")
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn set(_: &str, _: &str, _: &str) -> Result<()> {
    bail!("custom model Keychain storage requires macOS")
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn has(_: &str, _: &str) -> bool {
    false
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn delete(_: &str, _: &str) -> Result<()> {
    Ok(())
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn ensure_stable(_: &str, _: &str) -> Result<()> {
    get("", "").map(drop)
}
#[cfg(windows)]
pub fn get(service: &str, account: &str) -> Result<String> {
    Ok(crate::platform::credential_get(service, account)?)
}
#[cfg(windows)]
pub fn set(service: &str, account: &str, secret: &str) -> Result<()> {
    Ok(crate::platform::credential_set(service, account, secret)?)
}
#[cfg(windows)]
pub fn has(service: &str, account: &str) -> bool {
    get(service, account).is_ok()
}
#[cfg(windows)]
pub fn delete(service: &str, account: &str) -> Result<()> {
    Ok(crate::platform::credential_delete(service, account)?)
}
#[cfg(windows)]
pub fn ensure_stable(service: &str, account: &str) -> Result<()> {
    get(service, account).map(drop)
}

#[cfg(target_os = "macos")]
fn stable_service(service: &str) -> Result<String> {
    if service.starts_with(STABLE_PREFIX) {
        return Ok(service.into());
    }
    let encoded = service
        .strip_prefix(CUSTOM_PREFIX)
        .context("invalid custom connection")?;
    ensure!(
        encoded.len() >= 2
            && encoded.len() % 2 == 0
            && encoded.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid custom endpoint encoding"
    );
    Ok(format!("{STABLE_PREFIX}{encoded}"))
}

#[cfg(target_os = "macos")]
fn legacy_service(service: &str) -> String {
    service.replace(STABLE_PREFIX, CUSTOM_PREFIX)
}

#[cfg(target_os = "macos")]
fn metadata_exists(service: &str, account: &str) -> bool {
    holt_platform::command(SECURITY)
        .args(["find-generic-password", "-s", service, "-a", account])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(target_os = "macos")]
fn read_through_security(service: &str, account: &str) -> Result<Option<String>> {
    let output = holt_platform::command(SECURITY)
        .args(["find-generic-password", "-s", service, "-a", account, "-w"])
        .stdin(Stdio::null())
        .output()
        .context("run system Keychain lookup")?;
    if output.status.success() {
        let secret = String::from_utf8(output.stdout)
            .context("Keychain returned invalid UTF-8")?
            .trim_end_matches(['\r', '\n'])
            .to_string();
        ensure!(!secret.is_empty(), "Keychain returned an empty API key");
        return Ok(Some(secret));
    }
    let error = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
    if error.contains("could not be found") || error.contains("item not found") {
        Ok(None)
    } else {
        bail!("Keychain access failed; unlock Keychain or allow the one-time migration")
    }
}

#[cfg(target_os = "macos")]
fn write_through_security(service: &str, account: &str, secret: &str) -> Result<()> {
    ensure!(
        safe_field(service) && safe_field(account) && !secret.is_empty(),
        "invalid Keychain fields"
    );
    // A failed write must not leave an older key that `metadata_exists` would report as saved.
    delete_exact(service, account)?;
    let encoded = secret
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let command = format!("add-generic-password -U -s {service} -a {account} -X {encoded}\n");
    let mut child = holt_platform::command(SECURITY)
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("start system Keychain writer")?;
    {
        let mut input = child.stdin.take().context("Keychain writer stdin")?;
        input
            .write_all(command.as_bytes())
            .context("write Keychain command")?;
    }
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success() || metadata_exists(service, account),
        "Keychain save failed; approve the one-time system Keychain request"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn delete_exact(service: &str, account: &str) -> Result<()> {
    let output = holt_platform::command(SECURITY)
        .args(["delete-generic-password", "-s", service, "-a", account])
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
    ensure!(
        error.contains("could not be found") || error.contains("item not found"),
        "Keychain delete failed"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn set(service: &str, account: &str, secret: &str) -> Result<()> {
    write_through_security(service, account, secret)
}

#[cfg(target_os = "macos")]
pub fn get(service: &str, account: &str) -> Result<String> {
    let secure = stable_service(service)?;
    if let Some(secret) = read_through_security(&secure, account)? {
        return Ok(secret);
    }
    let source = if service.starts_with(STABLE_PREFIX) {
        legacy_service(service)
    } else {
        service.to_string()
    };
    let Some(secret) = read_through_security(&source, account)? else {
        bail!("API key is missing from macOS Keychain")
    };
    write_through_security(&secure, account, &secret)
        .context("migrate API key to stable Keychain access")?;
    Ok(secret)
}

#[cfg(target_os = "macos")]
pub fn has(service: &str, account: &str) -> bool {
    metadata_exists(service, account) || metadata_exists(&legacy_service(service), account)
}

#[cfg(target_os = "macos")]
pub fn ensure_stable(service: &str, account: &str) -> Result<()> {
    let secure = stable_service(service)?;
    if metadata_exists(&secure, account) {
        return Ok(());
    }
    get(service, account).map(|_| ())
}

#[cfg(target_os = "macos")]
pub fn delete(service: &str, account: &str) -> Result<()> {
    let secure = stable_service(service)?;
    delete_exact(&secure, account)?;
    if secure != service {
        delete_exact(service, account)?;
    }
    Ok(())
}

/// `security -i` splits its command line on spaces and quotes, so names must contain none.
pub fn safe_field(text: &str) -> bool {
    !text.is_empty()
        && !text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '\\'))
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn keychain_fields_refuse_what_security_would_split() {
        assert!(super::safe_field("v2/deepseek/meta-llama/Llama-3.1-8B"));
        for bad in ["llama 3", "a\tb", "x\"y", "x'y", "x\\y", ""] {
            assert!(!super::safe_field(bad), "{bad}");
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn stable_service_keeps_the_existing_reference_compatible() {
        assert_eq!(
            super::stable_service("dev.holt.custom.68747470733a2f2f6578616d706c65").unwrap(),
            "dev.holt.custom.v2.68747470733a2f2f6578616d706c65"
        );
        assert!(super::stable_service("dev.holt.other.1234").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "interactive owner Keychain migration check"]
    fn legacy_secret_migrates_once_and_then_reads_without_holt_acl() {
        let legacy = "dev.holt.custom.68747470733a2f2f6d6967726174652e6578616d706c65";
        let stable = super::stable_service(legacy).unwrap();
        let account = "migration-test";
        let _ = super::delete(legacy, account);
        let output = holt_platform::command(super::SECURITY)
            .args([
                "add-generic-password",
                "-U",
                "-s",
                legacy,
                "-a",
                account,
                "-w",
                "legacy-secret",
            ])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(super::get(legacy, account).unwrap(), "legacy-secret");
        let first = holt_platform::command(super::SECURITY)
            .args(["find-generic-password", "-s", &stable, "-a", account, "-w"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&first.stdout).trim(),
            "legacy-secret"
        );
        assert_eq!(super::get(legacy, account).unwrap(), "legacy-secret");
        super::delete(legacy, account).unwrap();
        assert!(!super::metadata_exists(&stable, account));
    }
}
