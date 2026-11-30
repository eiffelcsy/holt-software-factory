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
}
impl Store {
    pub fn open(home: &Path) -> Result<Self> {
        std::fs::create_dir_all(home)?;
        let db = Connection::open(home.join("state.db"))?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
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
        Ok(Self { db })
    }
    pub fn event(&self, project: Option<&str>, kind: &str, detail: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO event(at,project,kind,detail) VALUES(?1,?2,?3,?4)",
            params![now(), project, kind, detail],
        )?;
        Ok(())
    }
    pub fn change(&mut self, id: i64, to: &str, detail: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        let from: String =
            tx.query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))?;
        ensure!(can_move(&from, to), "illegal run transition {from} → {to}");
        tx.execute("UPDATE run SET status=?2,summary=?3,ended=CASE WHEN ?2 IN ('merged','cancelled','needs_owner') THEN ?4 ELSE ended END WHERE id=?1",params![id,to,detail,now()])?;
        tx.execute("INSERT INTO event(at,run,project,kind,from_status,to_status,detail,undo) SELECT ?1,id,project,'run',?2,?3,?4,'reopen item or revert merge' FROM run WHERE id=?5",params![now(),from,to,detail,id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn runs(&self, active: bool) -> Result<Vec<Run>> {
        let mut q=self.db.prepare("SELECT id,project,item,step,stage,status,branch,agent,account,tries,summary,pid FROM run WHERE ?1=0 OR status NOT IN ('merged','cancelled','needs_owner') ORDER BY id DESC")?;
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
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn projects(&self) -> Result<Value> {
        let mut q = self.db.prepare(
            "SELECT name,path,paused,paused_until,approved_direction FROM project ORDER BY name",
        )?;
        let rows=q.query_map([],|r|Ok(json!({"name":r.get::<_,String>(0)?,"path":r.get::<_,String>(1)?,"paused":r.get::<_,bool>(2)?,"paused_until":r.get::<_,Option<String>>(3)?,"direction_approved":r.get::<_,Option<String>>(4)?.is_some()})))?;
        Ok(Value::Array(rows.collect::<rusqlite::Result<Vec<_>>>()?))
    }
    pub fn project_path(&self, name: &str) -> Result<std::path::PathBuf> {
        Ok(self
            .db
            .query_row("SELECT path FROM project WHERE name=?1", [name], |r| {
                r.get::<_, String>(0)
            })?
            .into())
    }
    pub fn enqueue(&self, project: &str, item: &str, step: u32) -> Result<i64> {
        self.db.execute(
            "INSERT INTO run(project,item,step,status) VALUES(?1,?2,?3,'queued')",
            params![project, item, step],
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
        self.db.execute("INSERT INTO needs_you(project,kind,item,step,payload,created,shown_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",params![project,kind,item,step,payload.to_string(),now()])?;
        Ok(self.db.last_insert_rowid())
    }
}
pub fn can_move(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        ("queued", "starting")
            | ("starting", "running")
            | ("running", "checking")
            | ("checking", "passed")
            | ("passed", "merging")
            | ("merging", "merged")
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
            | ("interrupted", "queued")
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
}
