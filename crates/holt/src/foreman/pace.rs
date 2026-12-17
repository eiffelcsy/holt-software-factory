//! Provider cooldowns, measured owner budgets and compatibility telemetry.
use crate::{config::Account, state::Store};
use anyhow::{ensure, Result};
use jiff::Timestamp;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
pub fn seconds(window: &str) -> Result<i64> {
    ensure!(window.is_ascii(), "window must be ASCII");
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
fn state(store: &Store, name: &str) -> Result<Value> {
    let text: Option<String> = store
        .db
        .query_row(
            "SELECT learned FROM account_state WHERE account=?1",
            [name],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(text
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(json!({})))
}
fn anchor(data: &Value, window: &str, now: Timestamp) -> i64 {
    data["anchors"][window].as_i64().unwrap_or(now.as_second())
}
fn start(data: &Value, window: &str, span: i64, now: Timestamp) -> i64 {
    let a = anchor(data, window, now);
    a + (now.as_second() - a).div_euclid(span) * span
}
fn size(data: &Value, a: &Account, w: &str) -> f64 {
    if a.enforce_token_budget {
        return a.guess.get(w).copied().unwrap_or(0.);
    }
    data["sizes"][w]
        .as_f64()
        .or_else(|| a.guess.get(w).copied())
        .unwrap_or(2_000_000.)
}
pub fn initialise(store: &Store, name: &str, a: &Account, now: Timestamp) -> Result<()> {
    let mut data = state(store, name)?;
    for w in &a.windows {
        if !data["anchors"][w].is_number() {
            let first: Option<String> =
                store
                    .db
                    .query_row("SELECT min(at) FROM usage WHERE account=?1", [name], |r| {
                        r.get(0)
                    })?;
            data["anchors"][w] = json!(first
                .and_then(|t| t.parse::<Timestamp>().ok())
                .unwrap_or(now)
                .as_second());
        }
    }
    store.db.execute("INSERT INTO account_state(account,learned) VALUES(?1,?2) ON CONFLICT(account) DO UPDATE SET learned=excluded.learned",params![name,data.to_string()])?;
    Ok(())
}
fn spent(store: &Store, name: &str, from: i64, to: i64) -> Result<f64> {
    Ok(store.db.query_row("SELECT coalesce(sum(units),0) FROM usage WHERE account=?1 AND julianday(at)>=julianday(?2) AND julianday(at)<julianday(?3)",params![name,Timestamp::from_second(from)?.to_string(),Timestamp::from_second(to)?.to_string()],|r|r.get(0))?)
}
fn reserved(store: &Store, name: &str) -> Result<f64> {
    Ok(store.db.query_row("SELECT coalesce(sum(max(0,estimated_units-coalesce((SELECT sum(units) FROM usage WHERE usage.run=run.id),0))),0) FROM run WHERE account=?1 AND status IN ('starting','running','checking','passed','merging')",[name],|r|r.get(0))?)
}
pub fn minutes(text: &str) -> Result<i16> {
    let (h, m) = text
        .split_once(':')
        .ok_or_else(|| anyhow::anyhow!("hours must use HH:MM-HH:MM"))?;
    let h: i16 = h.parse()?;
    let m: i16 = m.parse()?;
    ensure!(
        (0..24).contains(&h) && (0..60).contains(&m),
        "invalid owner hours"
    );
    Ok(h * 60 + m)
}
fn hours(a: &Account) -> Result<Option<(i16, i16)>> {
    a.owner_hours
        .as_deref()
        .map(|t| {
            let (from, to) = t
                .split_once('-')
                .ok_or_else(|| anyhow::anyhow!("hours must use HH:MM-HH:MM"))?;
            Ok((minutes(from)?, minutes(to)?))
        })
        .transpose()
}
fn month(now: Timestamp) -> Result<(i64, i64)> {
    let z = now.to_zoned(jiff::tz::TimeZone::UTC);
    let y = z.year();
    let m = z.month();
    let date = jiff::civil::Date::new(y, m, 1)?
        .at(0, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::UTC)?;
    let (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let end = jiff::civil::Date::new(y, m, 1)?
        .at(0, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::UTC)?;
    Ok((date.timestamp().as_second(), end.timestamp().as_second()))
}
pub fn can_start(
    store: &Store,
    name: &str,
    a: &Account,
    estimate: f64,
    now: Timestamp,
) -> Result<bool> {
    available(store, name, a, estimate, now, true)
}
/// Verification obeys the same actual cooldowns and explicit budgets as new work.
pub fn can_finish(
    store: &Store,
    name: &str,
    a: &Account,
    estimate: f64,
    now: Timestamp,
) -> Result<bool> {
    available(store, name, a, estimate, now, false)
}
fn available(
    store: &Store,
    name: &str,
    a: &Account,
    estimate: f64,
    now: Timestamp,
    _paced: bool,
) -> Result<bool> {
    ensure!(
        estimate.is_finite() && estimate >= 0.,
        "invalid usage estimate"
    );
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
        .and_then(|s| s.parse::<Timestamp>().ok())
        .is_some_and(|until| until > now)
    {
        return Ok(false);
    }
    if let Some(cap) = a.monthly_cap_usd {
        let (from, to) = month(now)?;
        if spent_usd(store, name, from, to)? >= cap {
            return Ok(false);
        }
    }
    if !a.enforce_token_budget {
        return Ok(true);
    }
    let data = state(store, name)?;
    for w in &a.windows {
        let span = seconds(w)?;
        let begin = start(&data, w, span, now);
        let used: f64 = store.db.query_row("SELECT coalesce(sum(input+output),0) FROM usage WHERE account=?1 AND julianday(at)>=julianday(?2) AND julianday(at)<julianday(?3)", params![name, Timestamp::from_second(begin)?.to_string(), Timestamp::from_second(begin+span)?.to_string()], |r| r.get(0))?;
        if used >= a.guess.get(w).copied().unwrap_or(0.) {
            return Ok(false);
        }
    }
    Ok(true)
}
fn spent_usd(store: &Store, name: &str, from: i64, to: i64) -> Result<f64> {
    Ok(store.db.query_row("SELECT coalesce(sum(cost_usd),0) FROM usage WHERE account=?1 AND julianday(at)>=julianday(?2) AND julianday(at)<julianday(?3)", params![name, Timestamp::from_second(from)?.to_string(), Timestamp::from_second(to)?.to_string()], |r| r.get(0))?)
}
/// Record a provider-reported window percentage and reset without manufacturing token counts.
pub fn limit(
    store: &Store,
    name: &str,
    a: &Account,
    reset: Timestamp,
    now: Timestamp,
    verified: bool,
    reason: &str,
) -> Result<()> {
    let mut data = state(store, name)?;
    let _ = (a, now);
    data["cooldown_version"] = json!(2);
    data["verified_reset"] = json!(verified);
    data["cooldown_reason"] = json!(reason);
    store.db.execute("INSERT INTO account_state(account,empty_until,learned) VALUES(?1,?2,?3) ON CONFLICT(account) DO UPDATE SET empty_until=excluded.empty_until,learned=excluded.learned",params![name,reset.to_string(),data.to_string()])?;
    Ok(())
}

/// A human-readable reason, using exactly the same account gates as selection.
pub fn blocked_reason(
    store: &Store,
    name: &str,
    a: &Account,
    estimate: f64,
    now: Timestamp,
    paced: bool,
) -> Result<Option<String>> {
    let empty: Option<String> = store
        .db
        .query_row(
            "SELECT empty_until FROM account_state WHERE account=?1",
            [name],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if let Some(until) = empty.filter(|s| s.parse::<Timestamp>().is_ok_and(|t| t > now)) {
        let data = state(store, name)?;
        return Ok(Some(format!(
            "Account {name}: {}; retry at {until}",
            data["cooldown_reason"]
                .as_str()
                .unwrap_or("provider cooldown")
        )));
    }
    if !available(store, name, a, estimate, now, paced)? {
        return Ok(Some(format!(
            "Account {name}: waiting for your explicitly configured {} budget{}",
            if a.monthly_cap_usd.is_some() {
                "monthly spending"
            } else {
                "token-window"
            },
            " to reset"
        )));
    }
    Ok(None)
}
pub fn next_due(store: &Store, name: &str, a: &Account, now: Timestamp) -> Result<u64> {
    let data = state(store, name)?;
    let mut due = 86400i64;
    if let Some(empty) = store
        .db
        .query_row(
            "SELECT empty_until FROM account_state WHERE account=?1",
            [name],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten()
        .and_then(|s| s.parse::<Timestamp>().ok())
    {
        if empty > now {
            return Ok((empty.as_second() - now.as_second()) as u64);
        }
    }
    if a.monthly_cap_usd.is_some() {
        return Ok(3600);
    }
    for w in &a.windows {
        let span = seconds(w)?;
        due = due.min(start(&data, w, span, now) + span - now.as_second());
    }
    Ok(due.max(1) as u64)
}
pub fn next_start(
    store: &Store,
    name: &str,
    a: &Account,
    estimate: f64,
    now: Timestamp,
) -> Result<u64> {
    let mut high = next_due(store, name, a, now)?;
    if !can_start(
        store,
        name,
        a,
        estimate,
        now.checked_add(jiff::SignedDuration::from_secs(high as i64))?,
    )? {
        return Ok(high);
    }
    let mut low = 1;
    while low < high {
        let middle = low + (high - low) / 2;
        if can_start(
            store,
            name,
            a,
            estimate,
            now.checked_add(jiff::SignedDuration::from_secs(middle as i64))?,
        )? {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    Ok(high)
}
pub fn estimate_for(store: &Store, name: &str, a: &Account, effort: &str) -> Result<f64> {
    let mut q=store.db.prepare("SELECT sum(units) FROM usage WHERE effort=?1 AND account=?2 GROUP BY run ORDER BY max(id) DESC LIMIT 20")?;
    let mut rows = q
        .query_map(params![effort, name], |r| r.get::<_, f64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.sort_by(f64::total_cmp);
    Ok(rows
        .get(rows.len() / 2)
        .copied()
        .unwrap_or(if a.monthly_cap_usd.is_some() {
            match effort {
                "S" => 0.25,
                "S–M" => 0.5,
                "M" => 1.,
                "M–L" => 2.,
                _ => 3.,
            }
        } else {
            match effort {
                "S" => 150_000.,
                "S–M" => 300_000.,
                "M" => 500_000.,
                "M–L" => 900_000.,
                _ => 1_500_000.,
            }
        }))
}
pub fn validate_hours(a: &Account) -> Result<()> {
    hours(a)?;
    Ok(())
}

/// Read-only account telemetry using the same anchors and capacity estimates as scheduling.
pub fn telemetry(store: &Store, name: &str, a: &Account, now: Timestamp) -> Result<Value> {
    let mut data = state(store, name)?;
    let first: Option<String> =
        store
            .db
            .query_row("SELECT min(at) FROM usage WHERE account=?1", [name], |r| {
                r.get(0)
            })?;
    let first = first
        .and_then(|s| s.parse::<Timestamp>().ok())
        .unwrap_or(now);
    let reservation = reserved(store, name)?;
    let windows = a.windows.iter().map(|w| -> Result<Value> {
        if !data["anchors"][w].is_number() { data["anchors"][w] = json!(first.as_second()); }
        let span = seconds(w)?;
        let from = start(&data, w, span, now);
        Ok(json!({"name":w,"seconds":span,"start":Timestamp::from_second(from)?.to_string(),
            "reset":Timestamp::from_second(from+span)?.to_string(),"capacity":size(&data,a,w),
            "learned":data["sizes"][w].is_number(),"used":spent(store,name,from,now.as_second()+1)?,"reserved":reservation}))
    }).collect::<Result<Vec<_>>>()?;
    let (month_start, _) = month(now)?;
    let month_used = if a.monthly_cap_usd.is_some() {
        spent_usd(store, name, month_start, now.as_second() + 1)?
    } else {
        spent(store, name, month_start, now.as_second() + 1)?
    };
    let empty: Option<String> = store
        .db
        .query_row(
            "SELECT empty_until FROM account_state WHERE account=?1",
            [name],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(
        json!({"name":name,"windows":windows,"reserved":reservation,"reserve":a.reserve,
        "owner_hours":a.owner_hours,"monthly_cap_usd":a.monthly_cap_usd,"month_used":month_used,"empty_until":empty}),
    )
}

#[cfg(test)]
mod provider_policy_tests {
    use super::*;
    #[test]
    fn legacy_estimates_reserves_and_inflight_guesses_do_not_block_work() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let now = Timestamp::now();
        let a = Account {
            windows: vec!["5h".into()],
            guess: std::collections::BTreeMap::from([("5h".into(), 1.)]),
            reserve: 0.9,
            owner_hours: Some("00:00-23:59".into()),
            ..Default::default()
        };
        initialise(&store, "a", &a, now).unwrap();
        store.db.execute("INSERT INTO usage(at,account,units,input,output) VALUES(?1,'a',9000000,8000000,1000000)",[now.to_string()]).unwrap();
        let id = store.enqueue("p", "P-1", 1).unwrap();
        store
            .db
            .execute(
                "UPDATE run SET status='running',account='a',estimated_units=999999999 WHERE id=?1",
                [id],
            )
            .unwrap();
        assert!(can_start(&store, "a", &a, 90000000., now).unwrap());
        assert!(can_finish(&store, "a", &a, 90000000., now).unwrap());
    }
    #[test]
    fn explicit_token_budgets_use_measured_tokens_and_reset_at_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let now: Timestamp = "2026-12-01T00:00Z".parse().unwrap();
        let a = Account {
            enforce_token_budget: true,
            windows: vec!["5h".into()],
            guess: std::collections::BTreeMap::from([("5h".into(), 200.)]),
            ..Default::default()
        };
        initialise(&store, "a", &a, now).unwrap();
        store
            .db
            .execute(
                "INSERT INTO usage(at,account,units,input,output) VALUES(?1,'a',0.5,120,30)",
                [now.to_string()],
            )
            .unwrap();
        assert!(can_start(&store, "a", &a, 999999., now).unwrap());
        store
            .db
            .execute(
                "INSERT INTO usage(at,account,units,input,output) VALUES(?1,'a',0.1,40,10)",
                [now.to_string()],
            )
            .unwrap();
        assert!(!can_start(&store, "a", &a, 1., now).unwrap());
        assert!(!can_finish(&store, "a", &a, 1., now).unwrap());
        assert!(can_start(
            &store,
            "a",
            &a,
            1.,
            now.checked_add(jiff::SignedDuration::from_hours(5))
                .unwrap()
        )
        .unwrap());
    }
    #[test]
    fn monthly_budgets_use_dollar_cost_not_historical_token_units_or_guesses() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let now: Timestamp = "2026-12-01T00:00Z".parse().unwrap();
        let a = Account {
            monthly_cap_usd: Some(1.),
            ..Default::default()
        };
        store.db.execute("INSERT INTO usage(at,account,units,input,output,cost_usd) VALUES(?1,'a',1000000,900000,100000,0.5)",[now.to_string()]).unwrap();
        assert!(can_start(&store, "a", &a, 100., now).unwrap());
        store
            .db
            .execute(
                "INSERT INTO usage(at,account,units,cost_usd) VALUES(?1,'a',1000000,0.5)",
                [now.to_string()],
            )
            .unwrap();
        assert!(!can_start(&store, "a", &a, 0., now).unwrap());
        assert!(!can_finish(&store, "a", &a, 0., now).unwrap());
        assert!(can_start(&store, "a", &a, 0., "2027-01-01T00:00Z".parse().unwrap()).unwrap());
    }
    #[test]
    fn provider_resets_are_preserved_without_learning_invented_capacities() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let now: Timestamp = "2026-12-01T00:00Z".parse().unwrap();
        let a = Account::default();
        let reset = now
            .checked_add(jiff::SignedDuration::from_hours(2))
            .unwrap();
        limit(&store, "a", &a, reset, now, true, "Provider Retry-After").unwrap();
        assert!(!can_start(&store, "a", &a, 0., now).unwrap());
        assert!(blocked_reason(&store, "a", &a, 0., now, false)
            .unwrap()
            .unwrap()
            .contains("Provider Retry-After"));
        assert_eq!(next_due(&store, "a", &a, now).unwrap(), 7200);
        assert!(can_start(&store, "a", &a, 0., reset).unwrap());
        let data = state(&store, "a").unwrap();
        assert_eq!(data["verified_reset"], true);
        assert!(data.get("sizes").is_none());
    }
    #[test]
    fn upgrades_recheck_unverified_legacy_waits_and_keep_new_provider_resets() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        store.db.execute("INSERT INTO account_state(account,empty_until,learned) VALUES('legacy','2090-01-01T00:00Z','{}'),('provider','2090-01-01T00:00Z','{\"cooldown_version\":2,\"verified_reset\":true}')",[]).unwrap();
        drop(store);
        let core = crate::foreman::Foreman::open(dir.path()).unwrap();
        let store = core.store().unwrap();
        let old: Option<String> = store
            .db
            .query_row(
                "SELECT empty_until FROM account_state WHERE account='legacy'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let provider: Option<String> = store
            .db
            .query_row(
                "SELECT empty_until FROM account_state WHERE account='provider'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(old.is_none());
        assert!(provider.is_some());
    }
}
