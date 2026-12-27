//! SQLite operational state. Status transitions and their audit events are atomic.
use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{path::Path, time::Duration};
pub fn now() -> String {
    jiff::Timestamp::now().to_string()
}
pub struct Store {
    pub db: Connection,
    home: std::path::PathBuf,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: i64,
    pub project: String,
    pub item: String,
    pub step: u32,
    pub stage: String,
    pub status: String,
    pub branch: Option<String>,
    pub agent: Option<String>,
    pub account: Option<String>,
    pub tries: u32,
    pub summary: Option<String>,
    pub pid: Option<u32>,
    /// Started by an owner action rather than automatically (SPEC §7.9).
    pub owner_started: bool,
    /// A bug item that must be built or shipped before this queued run may start.
    pub hold: Option<String>,
    pub started: Option<String>,
    pub ended: Option<String>,
}
impl Store {
    pub fn open(home: &Path) -> Result<Self> {
        std::fs::create_dir_all(home)?;
        let db = Connection::open(home.join("state.db"))?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        let mut version: u32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(version <= 13, "state database is newer than this binary");
        if version == 0 {
            db.execute_batch("BEGIN;
CREATE TABLE IF NOT EXISTS project(name TEXT PRIMARY KEY,path TEXT NOT NULL UNIQUE,paused INTEGER NOT NULL DEFAULT 1,paused_until TEXT,approved_direction TEXT);
CREATE TABLE IF NOT EXISTS run(id INTEGER PRIMARY KEY,project TEXT NOT NULL,item TEXT NOT NULL,step INTEGER NOT NULL,stage TEXT NOT NULL DEFAULT 'build',branch TEXT,agent TEXT,account TEXT,model TEXT,runner TEXT,status TEXT NOT NULL,tries INTEGER NOT NULL DEFAULT 0,pid INTEGER,started TEXT,ended TEXT,summary TEXT);
CREATE TABLE IF NOT EXISTS event(id INTEGER PRIMARY KEY,at TEXT NOT NULL,run INTEGER,project TEXT,kind TEXT NOT NULL,from_status TEXT,to_status TEXT,detail TEXT,undo TEXT);
CREATE TABLE IF NOT EXISTS usage(id INTEGER PRIMARY KEY,at TEXT NOT NULL,run INTEGER,account TEXT NOT NULL,stage TEXT,effort TEXT,input INTEGER,output INTEGER,cache_read INTEGER,cache_write INTEGER,units REAL NOT NULL);
CREATE TABLE IF NOT EXISTS account_state(account TEXT PRIMARY KEY,empty_until TEXT,learned TEXT);
CREATE TABLE IF NOT EXISTS needs_you(id INTEGER PRIMARY KEY,project TEXT NOT NULL,kind TEXT NOT NULL,item TEXT,step INTEGER,payload TEXT NOT NULL,created TEXT NOT NULL,shown_at TEXT,answered_at TEXT,answer TEXT);
CREATE TABLE IF NOT EXISTS lock(name TEXT PRIMARY KEY,run INTEGER NOT NULL,since TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS metric(project TEXT,at TEXT,name TEXT,value REAL);
CREATE UNIQUE INDEX IF NOT EXISTS active_step ON run(project,item,step) WHERE status NOT IN ('merged','cancelled','needs_owner');
PRAGMA user_version=1;COMMIT;")?;
            version = 1;
        }
        if version < 2 {
            db.execute_batch("BEGIN;ALTER TABLE run ADD COLUMN process_token TEXT; PRAGMA user_version=2;COMMIT;")?;
        }
        if version < 3 {
            db.execute_batch("BEGIN;ALTER TABLE run ADD COLUMN estimated_units REAL NOT NULL DEFAULT 0;PRAGMA user_version=3;COMMIT;")?;
        }
        if version < 4 {
            db.execute_batch(
                "BEGIN;ALTER TABLE run ADD COLUMN merge_head TEXT;PRAGMA user_version=4;COMMIT;",
            )?;
        }
        if version < 5 {
            db.execute_batch(
                "BEGIN;ALTER TABLE run ADD COLUMN host_state TEXT;PRAGMA user_version=5;COMMIT;",
            )?;
        }
        if version < 6 {
            db.execute_batch("BEGIN;ALTER TABLE run ADD COLUMN retry_note TEXT;CREATE TABLE review(id INTEGER PRIMARY KEY,project TEXT NOT NULL,build_run INTEGER NOT NULL,review_run INTEGER NOT NULL,risk TEXT NOT NULL,mode TEXT NOT NULL,passed INTEGER NOT NULL,caught INTEGER NOT NULL,findings TEXT NOT NULL,diff TEXT NOT NULL);PRAGMA user_version=6;COMMIT;")?;
        }
        if version < 7 {
            db.execute_batch("BEGIN;CREATE TABLE publication(project TEXT NOT NULL,version TEXT NOT NULL,payload TEXT NOT NULL,status TEXT NOT NULL DEFAULT 'queued',attempts INTEGER NOT NULL DEFAULT 0,last_try TEXT,error TEXT,PRIMARY KEY(project,version));PRAGMA user_version=7;COMMIT;")?;
        }
        if version < 8 {
            db.execute_batch("BEGIN;ALTER TABLE run ADD COLUMN force_start INTEGER NOT NULL DEFAULT 0;PRAGMA user_version=8;COMMIT;")?;
        }
        if version < 9 {
            // force_start now means "started by an owner action"; owner_at bounds how long that click stays live.
            db.execute_batch(
                "BEGIN;ALTER TABLE run ADD COLUMN owner_at TEXT;PRAGMA user_version=9;COMMIT;",
            )?;
        }
        if version < 10 {
            db.execute_batch(
                "BEGIN;ALTER TABLE usage ADD COLUMN cost_usd REAL;PRAGMA user_version=10;COMMIT;",
            )?;
        }
        if version < 11 {
            // A diagnosed main bug holds the failed run until that bug item is built or shipped.
            db.execute_batch(
                "BEGIN;ALTER TABLE run ADD COLUMN hold TEXT;PRAGMA user_version=11;COMMIT;",
            )?;
        }
        if version < 12 {
            // main's head before a merge, so a later undo can revert exactly that run.
            db.execute_batch(
                "BEGIN;ALTER TABLE run ADD COLUMN merge_base TEXT;PRAGMA user_version=12;COMMIT;",
            )?;
        }
        if version < 13 {
            // Operational indexes to eliminate full-table scans on UI polls, usage, and scheduling.
            db.execute_batch(
                "BEGIN;
CREATE INDEX IF NOT EXISTS idx_run_project_id ON run(project, id DESC);
CREATE INDEX IF NOT EXISTS idx_run_project_status ON run(project, status);
CREATE INDEX IF NOT EXISTS idx_run_account_status ON run(account, status);
CREATE INDEX IF NOT EXISTS idx_event_project_id ON event(project, id DESC);
CREATE INDEX IF NOT EXISTS idx_event_run_id ON event(run, id DESC);
CREATE INDEX IF NOT EXISTS idx_event_at ON event(at);
CREATE INDEX IF NOT EXISTS idx_usage_account_at ON usage(account, at);
CREATE INDEX IF NOT EXISTS idx_usage_at ON usage(at);
CREATE INDEX IF NOT EXISTS idx_usage_run ON usage(run);
CREATE INDEX IF NOT EXISTS idx_needs_you_open ON needs_you(project, answered_at);
CREATE INDEX IF NOT EXISTS idx_review_project_id ON review(project, id DESC);
CREATE INDEX IF NOT EXISTS idx_metric_project_name ON metric(project, name);
PRAGMA user_version=13;COMMIT;",
            )?;
        }
        Ok(Self {
            db,
            home: home.into(),
        })
    }
    pub fn claim(&mut self, id: i64, names: &[String]) -> Result<bool> {
        let tx = self.db.transaction()?;
        for name in names {
            let owner: Option<i64> = tx
                .query_row("SELECT run FROM lock WHERE name=?1", [name], |r| r.get(0))
                .optional()?;
            if owner.is_some_and(|owner| owner != id) {
                return Ok(false);
            }
        }
        for name in names {
            tx.execute(
                "INSERT OR IGNORE INTO lock(name,run,since) VALUES(?1,?2,?3)",
                params![name, id, now()],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }
    pub fn event(&self, project: Option<&str>, kind: &str, detail: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO event(at,project,kind,detail) VALUES(?1,?2,?3,?4)",
            params![now(), project, kind, detail],
        )?;
        Ok(())
    }
    pub fn change(&mut self, id: i64, to: &str, detail: &str) -> Result<()> {
        self.change_with_locks(id, to, detail, &[])
    }
    pub fn start(&mut self, id: i64, locks: &[String]) -> Result<()> {
        self.change_with_locks(id, "starting", "dispatching with resource claims", locks)
    }
    fn change_with_locks(
        &mut self,
        id: i64,
        to: &str,
        detail: &str,
        locks: &[String],
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        let from: String =
            tx.query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))?;
        ensure!(can_move(&from, to), "illegal run transition {from} → {to}");
        for name in locks {
            tx.execute(
                "INSERT INTO lock(name,run,since) VALUES(?1,?2,?3)",
                params![name, id, now()],
            )?;
        }
        if matches!(
            to,
            "merged"
                | "cancelled"
                | "failed"
                | "needs_owner"
                | "interrupted"
                | "queued"
                | "waiting_owner"
                | "waiting_review"
        ) {
            tx.execute("DELETE FROM lock WHERE run=?1", [id])?;
        }
        tx.execute("UPDATE run SET status=?2,summary=?3,ended=CASE WHEN ?2 IN ('merged','cancelled','needs_owner') THEN ?4 ELSE ended END WHERE id=?1",params![id,to,detail,now()])?;
        tx.execute("INSERT INTO event(at,run,project,kind,from_status,to_status,detail,undo) SELECT ?1,id,project,'run',?2,?3,?4,'reopen item or revert merge' FROM run WHERE id=?5",params![now(),from,to,detail,id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn runs(&self, active: bool) -> Result<Vec<Run>> {
        let mut q=self.db.prepare("SELECT id,project,item,step,stage,status,branch,agent,account,tries,summary,pid,force_start,hold,started,ended FROM run WHERE ?1=0 OR status NOT IN ('merged','cancelled','needs_owner') ORDER BY id DESC")?;
        let rows = q.query_map([active], |r| {
            Ok(Run {
                id: r.get(0)?,
                project: r.get(1)?,
                item: r.get(2)?,
                step: r.get(3)?,
                stage: r.get(4)?,
                status: r.get(5)?,
                branch: r.get(6)?,
                agent: r.get(7)?,
                account: r.get(8)?,
                tries: r.get(9)?,
                summary: r.get(10)?,
                pid: r.get(11)?,
                owner_started: r.get(12)?,
                hold: r.get(13)?,
                started: r.get(14)?,
                ended: r.get(15)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn projects(&self) -> Result<Value> {
        let mut q = self.db.prepare(
            "SELECT name,path,paused,paused_until,approved_direction FROM project ORDER BY name",
        )?;
        // Scheduling stops when direction.md differs from the approved text, so approval means they match.
        let rows=q.query_map([],|r|{
            let path=r.get::<_,String>(1)?;
            let approved=r.get::<_,Option<String>>(4)?.is_some_and(|text|std::fs::read_to_string(Path::new(&path).join(".factory/direction.md")).is_ok_and(|current|current==text));
            Ok(json!({"name":r.get::<_,String>(0)?,"path":path,"paused":r.get::<_,bool>(2)?,"paused_until":r.get::<_,Option<String>>(3)?,"direction_approved":approved}))
        })?;
        Ok(Value::Array(rows.collect::<rusqlite::Result<Vec<_>>>()?))
    }
    pub fn project_path(&self, name: &str) -> Result<std::path::PathBuf> {
        let trimmed = name.trim();
        anyhow::ensure!(
            !trimmed.is_empty(),
            "No project selected yet — add or create a project first."
        );
        self.db
            .query_row("SELECT path FROM project WHERE name=?1", [trimmed], |r| {
                r.get::<_, String>(0)
            })
            .map(Into::into)
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => {
                    anyhow::anyhow!(
                        "Project '{trimmed}' not found — add or select a project first."
                    )
                }
                other => other.into(),
            })
    }
    pub fn enqueue(&self, project: &str, item: &str, step: u32) -> Result<i64> {
        self.db.execute(
            "INSERT INTO run(project,item,step,status) VALUES(?1,?2,?3,'queued')",
            params![project, item, step],
        )?;
        Ok(self.db.last_insert_rowid())
    }
    pub fn enqueue_checking(&self, project: &str, item: &str, step: u32) -> Result<i64> {
        self.db.execute(
            "INSERT INTO run(project,item,step,status,agent) VALUES(?1,?2,?3,'checking','owner')",
            params![project, item, step],
        )?;
        Ok(self.db.last_insert_rowid())
    }
    /// Mark a queued run as started by an owner action: it may use subscriptions and skips soft pacing.
    pub fn owner_start(&self, id: i64) -> Result<()> {
        self.db.execute(
            "UPDATE run SET force_start=1,owner_at=?2 WHERE id=?1",
            params![id, now()],
        )?;
        Ok(())
    }
    pub fn owner_started(&self, id: i64) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT force_start FROM run WHERE id=?1", [id], |r| {
                r.get(0)
            })?)
    }
    /// An owner action not dispatched within 15 minutes is no longer attended; it becomes automatic work.
    /// Runs of a paused project keep their click until Start.
    pub fn expire_owner_starts(&self) -> Result<usize> {
        let cutoff = jiff::Timestamp::now()
            .checked_sub(jiff::SignedDuration::from_mins(15))?
            .to_string();
        let ids: Vec<i64> = self
            .db
            .prepare("SELECT id FROM run WHERE status='queued' AND force_start=1 AND (owner_at IS NULL OR owner_at<?1) AND project NOT IN (SELECT name FROM project WHERE paused=1)")?
            .query_map([&cutoff], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in &ids {
            self.db.execute("UPDATE run SET force_start=0,owner_at=NULL,summary='Your start expired after 15 minutes without a free worker; press Start now again' WHERE id=?1",[id])?;
            self.db.execute("INSERT INTO event(at,run,project,kind,detail) SELECT ?2,id,project,'owner_start_expired','' FROM run WHERE id=?1",params![id, now()])?;
        }
        Ok(ids.len())
    }
    pub fn enqueue_stage(&self, project: &str, item: &str, stage: &str) -> Result<i64> {
        self.db.execute(
            "INSERT INTO run(project,item,step,stage,status) VALUES(?1,?2,0,?3,'queued')",
            params![project, item, stage],
        )?;
        Ok(self.db.last_insert_rowid())
    }
    pub fn ask(
        &self,
        project: &str,
        kind: &str,
        item: Option<&str>,
        step: Option<u32>,
        payload: &Value,
    ) -> Result<i64> {
        let existing:Option<i64>=self.db.query_row("SELECT id FROM needs_you WHERE project=?1 AND kind=?2 AND item IS ?3 AND step IS ?4 AND answered_at IS NULL",params![project,kind,item,step],|r|r.get(0)).optional()?;
        if let Some(id) = existing {
            self.db.execute(
                "UPDATE needs_you SET payload=?2 WHERE id=?1",
                params![id, payload.to_string()],
            )?;
            return Ok(id);
        }
        let machine = crate::config::MachineConfig::load(&self.home)?;
        // Direction and status answers follow the owner's own click, so they are not held for a sitting.
        let shown = if matches!(kind, "direction" | "status") || machine.owner.sittings.is_empty() {
            Some(now())
        } else {
            None
        };
        self.db.execute("INSERT INTO needs_you(project,kind,item,step,payload,created,shown_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![project,kind,item,step,payload.to_string(),now(),shown])?;
        Ok(self.db.last_insert_rowid())
    }
}
pub fn can_move(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        ("queued", "starting")
            | ("queued", "waiting_review")
            | ("starting", "running")
            | ("running", "checking")
            | ("checking", "passed")
            | ("checking", "waiting_review")
            | ("waiting_review", "passed")
            | ("waiting_review", "failed")
            | ("waiting_review", "waiting_owner")
            | ("waiting_review", "queued")
            | ("passed", "merging")
            | ("merging", "merged")
            | ("merging", "passed")
            | ("merging", "waiting_owner")
            | ("passed", "waiting_owner")
            | ("waiting_owner", "passed")
            | ("waiting_owner", "queued")
            | ("checking", "failed")
            | ("running", "failed")
            | ("passed", "failed")
            | ("starting", "failed")
            | ("merging", "failed")
            | ("failed", "queued")
            | ("failed", "needs_owner")
            | ("queued", "needs_owner")
            | ("needs_owner", "queued")
            | ("interrupted", "queued")
            | ("interrupted", "needs_owner")
            | ("interrupted", "passed")
            | ("passed", "interrupted")
    ) || (matches!(from, "starting" | "running" | "checking" | "merging") && to == "interrupted")
        || (!matches!(from, "merged" | "cancelled") && to == "cancelled")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn illegal_transition_rolls_back() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open(d.path()).unwrap();
        let id = s.enqueue("p", "H-1", 1).unwrap();
        assert!(s.change(id, "merged", "wrong").is_err());
        assert_eq!(s.runs(false).unwrap()[0].status, "queued");
        let count: i64 =
            s.db.query_row("SELECT count(*) FROM event", [], |r| r.get(0))
                .unwrap();
        assert_eq!(count, 0);
        for status in [
            "starting", "running", "checking", "passed", "merging", "merged",
        ] {
            s.change(id, status, "test").unwrap();
        }
        assert!(s.runs(true).unwrap().is_empty());
    }
    #[test]
    fn an_unattended_owner_start_expires() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let fresh = s.enqueue("p", "H-1", 1).unwrap();
        let stale = s.enqueue("p", "H-2", 1).unwrap();
        s.owner_start(fresh).unwrap();
        s.owner_start(stale).unwrap();
        s.db.execute(
            "UPDATE run SET owner_at='2000-01-01T00:00:00Z' WHERE id=?1",
            [stale],
        )
        .unwrap();
        assert_eq!(s.expire_owner_starts().unwrap(), 1);
        assert!(s.owner_started(fresh).unwrap());
        assert!(!s.owner_started(stale).unwrap());
    }
}

#[cfg(test)]
mod resource_tests {
    use super::*;
    #[test]
    fn resource_claim_and_dispatch_are_atomic() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open(d.path()).unwrap();
        let a = s.enqueue("p", "P-1", 1).unwrap();
        let b = s.enqueue("q", "Q-1", 1).unwrap();
        let locks = vec!["device:board".to_string()];
        s.start(a, &locks).unwrap();
        assert!(s.start(b, &locks).is_err());
        assert_eq!(
            s.runs(false)
                .unwrap()
                .iter()
                .find(|r| r.id == b)
                .unwrap()
                .status,
            "queued"
        );
        s.change(a, "interrupted", "test").unwrap();
        s.start(b, &locks).unwrap();
    }
}
