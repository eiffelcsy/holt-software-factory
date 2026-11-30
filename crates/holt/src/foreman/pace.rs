//! Account pacing in deterministic code; estimates use observed runs when available.
use crate::{config::Account, state::Store};
use anyhow::{ensure, Result};
use rusqlite::{params, OptionalExtension};
pub fn seconds(window: &str) -> Result<i64> {
    let (n, unit) = window.split_at(window.len().saturating_sub(1));
    let n: i64 = n.parse()?;
    ensure!(n > 0, "window must be positive");
    let scale = match unit {
        "h" => 3600,
        "d" => 86400,
        "m" => 60,
        _ => anyhow::bail!("unsupported window {window}"),
    };
    n.checked_mul(scale)
        .ok_or_else(|| anyhow::anyhow!("window too large"))
}
pub fn can_start(
    store: &Store,
    name: &str,
    account: &Account,
    estimate: f64,
    now: jiff::Timestamp,
) -> Result<bool> {
    let empty: Option<String> = store
        .db
        .query_row(
            "SELECT empty_until FROM account_state WHERE account=?1",
            [name],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if empty
        .as_deref()
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        .is_some_and(|t| t > now)
    {
        return Ok(false);
    }
    for window in &account.windows {
        let span = seconds(window)?;
        let start = now.as_second() - span;
        let since = jiff::Timestamp::from_second(start)?.to_string();
        let spent: f64 = store.db.query_row(
            "SELECT coalesce(sum(units),0) FROM usage WHERE account=?1 AND at>=?2",
            params![name, since],
            |r| r.get(0),
        )?;
        let size = account.guess.get(window).copied().unwrap_or(2_000_000.);
        let earliest: Option<String> = store.db.query_row(
            "SELECT min(at) FROM usage WHERE account=?1 AND at>=?2",
            params![name, since],
            |r| r.get(0),
        )?;
        let elapsed = earliest
            .and_then(|s| s.parse::<jiff::Timestamp>().ok())
            .map_or(span, |t| (now.as_second() - t.as_second()).clamp(0, span));
        if spent > size * (elapsed as f64 / span as f64) + estimate {
            return Ok(false);
        }
        if spent + estimate > size {
            return Ok(false);
        }
    }
    Ok(true)
}
pub fn estimate(store: &Store, effort: &str) -> Result<f64> {
    let mut q = store
        .db
        .prepare("SELECT units FROM usage WHERE effort=?1 ORDER BY id DESC LIMIT 20")?;
    let mut samples = q
        .query_map([effort], |r| r.get::<_, f64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    samples.sort_by(f64::total_cmp);
    Ok(samples
        .get(samples.len() / 2)
        .copied()
        .unwrap_or(match effort {
            "S" => 150_000.,
            "S–M" => 300_000.,
            "M" => 500_000.,
            "M–L" => 900_000.,
            _ => 1_500_000.,
        }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhausted_account_waits() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let now: jiff::Timestamp = "2026-11-30T00:00Z".parse().unwrap();
        let a = Account::default();
        assert!(can_start(&s, "a", &a, 150000., now).unwrap());
        s.db.execute(
            "INSERT INTO account_state(account,empty_until) VALUES('a','2026-12-01T00:00:00Z')",
            [],
        )
        .unwrap();
        assert!(!can_start(&s, "a", &a, 150000., now).unwrap());
    }
}
