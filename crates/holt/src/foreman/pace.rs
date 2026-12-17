//! Anchored account windows, in-flight reservations and owner-hour/weekly allocation.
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
fn overlap(a: &Account, from: i64, to: i64) -> Result<f64> {
    let Some((begin, end)) = hours(a)? else {
        return Ok(0.);
    };
    if to <= from {
        return Ok(0.);
    }
    let tz = jiff::tz::TimeZone::system();
    let mut at = from;
    let mut inside = 0;
    while at < to {
        let next = (at + 60 - at.rem_euclid(60)).min(to);
        let local = Timestamp::from_second(at)?.to_zoned(tz.clone());
        let m = local.hour() as i16 * 60 + local.minute() as i16;
        if if begin < end {
            (begin..end).contains(&m)
        } else {
            m >= begin || m < end
        } {
            inside += next - at;
        }
        at = next;
    }
    Ok(inside as f64 / (to - from) as f64)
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
/// Finish verification of already-built work without waiting on the soft pacing line.
pub fn can_finish(
    store: &Store,
    name: &str,
    a: &Account,
    estimate: f64,
    now: Timestamp,
) -> Result<bool> {
    available(store, name, a, estimate, now, false)
}
/// Returns true when the owner has explicitly unlocked an account to Unlimited (>= 500B per window
/// with no USD monthly cap). Unlimited accounts bypass synthetic window pacing and subscription
/// auto-run gating so Holt uses the exact model the owner routed without stalling or switching.
#[must_use]
pub fn is_unlimited(a: &Account) -> bool {
    a.monthly_cap_usd.is_none()
        && !a.guess.is_empty()
        && a.guess.values().all(|&v| v >= 500_000_000_000.0)
}
fn available(
    store: &Store,
    name: &str,
    a: &Account,
    estimate: f64,
    now: Timestamp,
    paced: bool,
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
        .is_some_and(|t| t > now)
    {
        return Ok(false);
    }
    // When the owner explicitly sets an account to Unlimited (>= 500B) with no monthly cap,
    // bypass synthetic window pacing and stale learned sizes completely.
    if is_unlimited(a) {
        return Ok(true);
    }
    let outstanding = reserved(store, name)?;
    if let Some(cap) = a.monthly_cap_usd {
        let (start, end) = month(now)?;
        let used = spent(store, name, start, end)? + outstanding;
        let allowed = cap * (now.as_second() - start) as f64 / (end - start) as f64;
        return Ok((!paced || used <= allowed + estimate) && used + estimate <= cap);
    }
    let data = state(store, name)?;
    let mut windows = a
        .windows
        .iter()
        .map(|w| Ok((w, seconds(w)?)))
        .collect::<Result<Vec<_>>>()?;
    windows.sort_by_key(|(_, s)| *s);
    for (w, span) in &windows {
        let begin = start(&data, w, *span, now);
        let end = begin + span;
        let used = spent(store, name, begin, end)? + outstanding;
        let mut share = size(&data, a, w) * (1. - a.reserve * overlap(a, begin, end)?);
        if let Some((week, week_span)) = windows.last().filter(|(_, s)| s > span) {
            let week_start = start(&data, week, *week_span, now);
            let week_end = week_start + week_span;
            let remaining = (size(&data, a, week) - spent(store, name, week_start, begin)?).max(0.);
            let mut weight = 0.;
            let mut cursor = begin;
            while cursor < week_end {
                let stop = (cursor + span).min(week_end);
                weight += (stop - cursor) as f64 / (*span as f64)
                    * (1. - a.reserve * overlap(a, cursor, stop)?);
                cursor = stop;
            }
            if weight > 0. {
                share = share.min(remaining * (1. - a.reserve * overlap(a, begin, end)?) / weight);
            }
        }
        let elapsed = (now.as_second() - begin).clamp(0, *span) as f64 / (*span as f64);
        let allowed = if elapsed >= 0.85 {
            size(&data, a, w)
        } else {
            share * elapsed + estimate
        };
        let capacity = if !paced && elapsed < 0.85 {
            size(&data, a, w) * (1. - a.reserve * overlap(a, begin, end)?)
        } else {
            size(&data, a, w)
        };
        if (paced && used > allowed) || used + estimate > capacity {
            return Ok(false);
        }
    }
    Ok(true)
}
/// Record a provider-reported window percentage and reset without manufacturing token counts.
pub fn limit(
    store: &Store,
    name: &str,
    a: &Account,
    reset: Timestamp,
    now: Timestamp,
) -> Result<()> {
    let mut data = state(store, name)?;
    let until = (reset.as_second() - now.as_second()).max(0);
    let mut windows = a
        .windows
        .iter()
        .map(|w| Ok((w, seconds(w)?)))
        .collect::<Result<Vec<_>>>()?;
    windows.sort_by_key(|(_, span)| *span);
    if let Some((w, span)) = windows
        .iter()
        .find(|(_, span)| *span >= until)
        .or_else(|| windows.last())
    {
        let begin = start(&data, w, *span, now);
        let observed = spent(store, name, begin, now.as_second() + 1)?;
        if observed > 0. {
            let prior = data["sizes"][*w].as_f64();
            data["sizes"][*w] = json!(prior.map_or(observed, |p| p * 0.7 + observed * 0.3));
        }
        data["anchors"][*w] = json!(reset.as_second() - span);
    }
    store.db.execute("INSERT INTO account_state(account,empty_until,learned) VALUES(?1,?2,?3) ON CONFLICT(account) DO UPDATE SET empty_until=excluded.empty_until,learned=excluded.learned",params![name,reset.to_string(),data.to_string()])?;
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reservations_and_resets_are_deterministic() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let now: Timestamp = "2026-12-01T00:00Z".parse().unwrap();
        let mut a = Account {
            windows: vec!["5h".into()],
            ..Account::default()
        };
        a.guess.insert("5h".into(), 200.);
        initialise(&s, "a", &a, now).unwrap();
        assert!(can_start(&s, "a", &a, 150., now).unwrap());
        let id = s.enqueue("p", "P-1", 1).unwrap();
        s.db.execute(
            "UPDATE run SET account='a',estimated_units=150,status='running' WHERE id=?1",
            [id],
        )
        .unwrap();
        assert!(!can_start(&s, "a", &a, 150., now).unwrap());
        assert!(!can_start(
            &s,
            "a",
            &a,
            150.,
            now.checked_add(jiff::SignedDuration::from_hours(5))
                .unwrap()
        )
        .unwrap());
    }
    #[test]
    fn owner_hours_reduce_the_available_window_share() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let now = Timestamp::now();
        let mut free = Account {
            windows: vec!["5h".into()],
            reserve: 0.,
            owner_hours: Some("00:00-23:59".into()),
            ..Account::default()
        };
        free.guess.insert("5h".into(), 1000.);
        initialise(&s, "a", &free, now).unwrap();
        s.db.execute(
            "INSERT INTO usage(at,account,stage,units) VALUES(?1,'a','build',400)",
            [now.to_string()],
        )
        .unwrap();
        let later = now
            .checked_add(jiff::SignedDuration::from_hours(2))
            .unwrap();
        assert!(can_start(&s, "a", &free, 10., later).unwrap());
        free.reserve = 0.8;
        assert!(!can_start(&s, "a", &free, 10., later).unwrap());
        assert!(!can_finish(&s, "a", &free, 10., later).unwrap());
    }
    #[test]
    fn empty_accounts_and_monthly_caps_wait() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let now: Timestamp = "2026-12-01T00:00Z".parse().unwrap();
        let a = Account::default();
        assert!(can_start(&s, "a", &a, 150000., now).unwrap());
        s.db.execute(
            "INSERT INTO account_state(account,empty_until) VALUES('a','2026-12-02T00:00:00Z')",
            [],
        )
        .unwrap();
        assert!(!can_start(&s, "a", &a, 150000., now).unwrap());
        let monthly = Account {
            monthly_cap_usd: Some(1.),
            ..Account::default()
        };
        assert!(!can_start(&s, "usd", &monthly, 2., now).unwrap());
        assert!(!can_finish(&s, "usd", &monthly, 2., now).unwrap());
        s.db.execute(
            "INSERT INTO usage(at,account,stage,units) VALUES(?1,'usd','build',0.5)",
            [now.to_string()],
        )
        .unwrap();
        assert!(!can_start(&s, "usd", &monthly, 0.2, now).unwrap());
        assert!(can_finish(&s, "usd", &monthly, 0.2, now).unwrap());
        assert!(!can_finish(&s, "usd", &monthly, 0.6, now).unwrap());
    }
}

#[cfg(test)]
mod wake_tests {
    use super::*;
    #[test]
    fn pacing_wakes_when_capacity_returns_before_window_reset() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let now: Timestamp = "2026-12-01T00:00Z".parse().unwrap();
        let mut account = Account {
            windows: vec!["5h".into()],
            ..Account::default()
        };
        account.guess.insert("5h".into(), 2000000.);
        initialise(&store, "a", &account, now).unwrap();
        store
            .db
            .execute(
                "INSERT INTO usage(at,account,units) VALUES(?1,'a',300000)",
                [now.to_string()],
            )
            .unwrap();
        assert!(!can_start(&store, "a", &account, 150000., now).unwrap());
        let due = next_start(&store, "a", &account, 150000., now).unwrap();
        assert!(due < 18000);
        assert!(can_start(
            &store,
            "a",
            &account,
            150000.,
            now.checked_add(jiff::SignedDuration::from_secs(due as i64))
                .unwrap()
        )
        .unwrap());
    }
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
    let month_used = spent(store, name, month_start, now.as_second() + 1)?;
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
