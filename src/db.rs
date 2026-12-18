//! SQLite store. A task row is one time segment; `elapsed IS NULL` marks the
//! single active segment (enforced by a partial unique index).

use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const SCHEMA: &str = "
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS clients (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    rate REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS tasks (
    id        INTEGER PRIMARY KEY,
    client_id INTEGER NOT NULL REFERENCES clients(id),
    comment   TEXT NOT NULL,
    start     INTEGER NOT NULL,   -- unix seconds
    elapsed   INTEGER             -- seconds; NULL = active
);
CREATE UNIQUE INDEX IF NOT EXISTS one_active ON tasks((elapsed IS NULL)) WHERE elapsed IS NULL;
";

#[derive(Debug, Clone)]
pub struct Task {
    pub id: i64,
    pub client: String,
    pub rate: f64,
    pub comment: String,
    pub start: i64,
    pub elapsed: Option<i64>,
}

impl Task {
    /// Elapsed seconds, counting a running segment up to `now`.
    pub fn secs(&self, now: i64) -> i64 {
        self.elapsed.unwrap_or(now - self.start)
    }
}

#[derive(Debug, Default, Clone)]
pub struct Filter {
    pub client: Option<String>,
    pub id: Option<i64>,
    pub comment: Option<String>,
    /// [start, end) unix seconds
    pub range: Option<(i64, i64)>,
}

/// Partial update for `edit`. `start` is local "YYYY-MM-DD HH:MM" (converted by caller).
#[derive(Debug, Default)]
pub struct TaskPatch {
    pub client: Option<String>,
    pub comment: Option<String>,
    pub start: Option<i64>,
    pub elapsed: Option<i64>,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Crash recovery: any segment left open is zeroed rather than billed for hours.
    pub fn recover_open(&self) -> Result<usize> {
        Ok(self.conn.execute("UPDATE tasks SET elapsed = 0 WHERE elapsed IS NULL", [])?)
    }

    pub fn add_client(&self, name: &str, rate: f64) -> Result<()> {
        self.conn
            .execute("INSERT INTO clients (name, rate) VALUES (?1, ?2)", params![name, rate])
            .with_context(|| format!("adding client {name:?} (already exists?)"))?;
        Ok(())
    }

    fn client_id(&self, name: &str) -> Result<i64> {
        self.conn
            .query_row("SELECT id FROM clients WHERE name = ?1", [name], |r| r.get(0))
            .optional()?
            .ok_or_else(|| anyhow!("no client named {name:?}; add it with `client add`"))
    }

    pub fn start_task(&self, client: &str, comment: &str, now: i64) -> Result<i64> {
        if self.active()?.is_some() {
            bail!("a task is already running; end it first");
        }
        let cid = self.client_id(client)?;
        self.conn.execute(
            "INSERT INTO tasks (client_id, comment, start) VALUES (?1, ?2, ?3)",
            params![cid, comment, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn end_active(&self, now: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE tasks SET elapsed = MAX(0, ?1 - start) WHERE elapsed IS NULL",
            [now],
        )?)
    }

    pub fn active(&self) -> Result<Option<Task>> {
        Ok(self.query("WHERE t.elapsed IS NULL", [])?.into_iter().next())
    }

    pub fn list(&self, f: &Filter) -> Result<Vec<Task>> {
        self.query(
            "WHERE (?1 IS NULL OR c.name = ?1)
               AND (?2 IS NULL OR t.id = ?2)
               AND (?3 IS NULL OR t.comment = ?3)
               AND (?4 IS NULL OR t.start >= ?4)
               AND (?5 IS NULL OR t.start < ?5)",
            params![
                f.client,
                f.id,
                f.comment,
                f.range.map(|r| r.0),
                f.range.map(|r| r.1)
            ],
        )
    }

    fn query(&self, where_: &str, p: impl rusqlite::Params) -> Result<Vec<Task>> {
        let sql = format!(
            "SELECT t.id, c.name, c.rate, t.comment, t.start, t.elapsed
             FROM tasks t JOIN clients c ON c.id = t.client_id
             {where_} ORDER BY t.start, t.id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(p, |r| {
            Ok(Task {
                id: r.get(0)?,
                client: r.get(1)?,
                rate: r.get(2)?,
                comment: r.get(3)?,
                start: r.get(4)?,
                elapsed: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn remove_task(&self, id: i64) -> Result<()> {
        if self.conn.execute("DELETE FROM tasks WHERE id = ?1", [id])? == 0 {
            bail!("no task with id {id}");
        }
        Ok(())
    }

    /// Delete every segment of a (client, comment) pair.
    pub fn remove_comment(&self, client: &str, comment: &str) -> Result<usize> {
        let cid = self.client_id(client)?;
        Ok(self.conn.execute(
            "DELETE FROM tasks WHERE client_id = ?1 AND comment = ?2",
            params![cid, comment],
        )?)
    }

    pub fn edit_task(&self, id: i64, p: &TaskPatch) -> Result<()> {
        let cid = p.client.as_deref().map(|c| self.client_id(c)).transpose()?;
        let n = self.conn.execute(
            "UPDATE tasks SET
                client_id = COALESCE(?2, client_id),
                comment   = COALESCE(?3, comment),
                start     = COALESCE(?4, start),
                elapsed   = COALESCE(?5, elapsed)
             WHERE id = ?1",
            params![id, cid, p.comment, p.start, p.elapsed],
        )?;
        if n == 0 {
            bail!("no task with id {id}");
        }
        Ok(())
    }
}
