//! Batch owner questions at configured sittings and write one daily digest, without polling.
use super::Foreman;
use crate::config::MachineConfig;
use anyhow::Result;
use rusqlite::OptionalExtension;
use std::time::Duration;
pub fn tick(core: &Foreman, machine: &MachineConfig) -> Result<Duration> {
    tick_at(core, machine, jiff::Timestamp::now())
}
fn tick_at(core: &Foreman, machine: &MachineConfig, instant: jiff::Timestamp) -> Result<Duration> {
    if machine.owner.sittings.is_empty() {
        return Ok(Duration::from_secs(86400));
    }
    let tz = if machine.owner.tz == "local" {
        jiff::tz::TimeZone::system()
    } else {
        jiff::tz::TimeZone::get(&machine.owner.tz)?
    };
    let local = instant.to_zoned(tz.clone());
    let mut due = None;
    let mut next = Duration::from_secs(86400);
    for sitting in &machine.owner.sittings {
        let minute = super::pace::minutes(sitting)?;
        let date = local.date();
        let candidate = date
            .at((minute / 60) as i8, (minute % 60) as i8, 0, 0)
            .to_zoned(tz.clone())?
            .timestamp();
        if candidate <= instant {
            due = Some(due.map_or(candidate, |prior: jiff::Timestamp| prior.max(candidate)));
        } else {
            next = next.min(Duration::from_secs(
                (candidate.as_second() - instant.as_second()).max(1) as u64,
            ));
        }
        let tomorrow = date
            .tomorrow()?
            .at((minute / 60) as i8, (minute % 60) as i8, 0, 0)
            .to_zoned(tz.clone())?
            .timestamp();
        next = next.min(Duration::from_secs(
            (tomorrow.as_second() - instant.as_second()).max(1) as u64,
        ));
    }
    if let Some(due) = due {
        let last: Option<String> = core
            .store()?
            .db
            .query_row(
                "SELECT at FROM event WHERE kind='owner_sitting' ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if last
            .as_deref()
            .and_then(|t| t.parse::<jiff::Timestamp>().ok())
            .map_or(true, |t| t < due)
        {
            let shown = core.store()?.db.execute(
                "UPDATE needs_you SET shown_at=?1 WHERE answered_at IS NULL AND shown_at IS NULL AND julianday(created)<=julianday(?2)",
                rusqlite::params![instant.to_string(),due.to_string()],
            )?;
            let day = local.date().to_string();
            let sent: i64 = core.store()?.db.query_row(
                "SELECT count(*) FROM event WHERE kind='daily_digest' AND detail=?1",
                [&day],
                |r| r.get(0),
            )?;
            if sent == 0 {
                let text = super::report::digest(core)?;
                crate::records::write_atomic(
                    &core.home.join("digests").join(format!("{day}.md")),
                    &text,
                )?;
                core.store()?.event(None, "daily_digest", &day)?;
            }
            core.store()?.db.execute(
                "INSERT INTO event(at,kind,detail) VALUES(?1,'owner_sitting',?2)",
                rusqlite::params![instant.to_string(), format!("{shown} questions shown")],
            )?;
            core.notify();
            if shown > 0 {
                if let Some(notifier) = &machine.notifier {
                    let result: anyhow::Result<serde_json::Value> = crate::adapter::call(
                        notifier,
                        "notify",
                        &serde_json::json!({"title":"Holt needs you","body":format!("{shown} decisions are ready"),"open_url":null}),
                    );
                    if let Err(error) = result {
                        core.store()?
                            .event(None, "notification_error", &error.to_string())?;
                    }
                }
            }
        }
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sittings_only_show_questions_created_before_them_and_digest_once() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let machine: MachineConfig = serde_json::from_value(
            serde_json::json!({"owner":{"sittings":["09:00","17:00"],"tz":"UTC"}}),
        )
        .unwrap();
        machine.save(dir.path()).unwrap();
        for (item, created) in [
            ("T-1", "2026-12-01T08:00:00Z"),
            ("T-2", "2026-12-01T10:00:00Z"),
        ] {
            let id = core
                .store()
                .unwrap()
                .ask("test", "failed", Some(item), None, &serde_json::json!({}))
                .unwrap();
            core.store()
                .unwrap()
                .db
                .execute(
                    "UPDATE needs_you SET created=?2 WHERE id=?1",
                    rusqlite::params![id, created],
                )
                .unwrap();
        }
        let morning = "2026-12-01T11:00:00Z".parse().unwrap();
        tick_at(&core, &machine, morning).unwrap();
        tick_at(&core, &machine, morning).unwrap();
        let shown: i64 = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT count(*) FROM needs_you WHERE shown_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(shown, 1);
        tick_at(&core, &machine, "2026-12-01T18:00:00Z".parse().unwrap()).unwrap();
        let shown: i64 = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT count(*) FROM needs_you WHERE shown_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(shown, 2);
        let digests: i64 = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT count(*) FROM event WHERE kind='daily_digest'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(digests, 1);
    }
}
