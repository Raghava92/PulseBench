//! SQLite storage: transactional, WAL-journalled, one database per contender.
//!
//! Startup reads only note heads; bodies are loaded when a note is opened.

use crate::fixture::{self, Fixture};
use crate::model::{DataRow, Note, NoteHead, Priority, Status, Task};
use crate::search::normalize;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::fmt;
use std::path::Path;

const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notes (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    folder TEXT NOT NULL,
    tags TEXT NOT NULL,
    body TEXT NOT NULL,
    archived INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    priority INTEGER NOT NULL,
    status INTEGER NOT NULL,
    due_day INTEGER NOT NULL,
    reminder_day INTEGER
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS data_rows (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    category TEXT NOT NULL,
    region TEXT NOT NULL,
    amount_cents INTEGER NOT NULL,
    quantity INTEGER NOT NULL,
    score_milli INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;
";

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
    /// The database holds a value the model cannot represent.
    Corrupt(String),
    /// The database was written by a newer schema than this build knows.
    NewerSchema(i64),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(e) => write!(f, "database error: {e}"),
            Self::Json(e) => write!(f, "stored JSON is invalid: {e}"),
            Self::Corrupt(what) => write!(f, "database holds an invalid value: {what}"),
            Self::NewerSchema(v) => write!(f, "database schema {v} is newer than this build"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digests {
    pub notes: String,
    pub tasks: String,
    pub rows: String,
}

pub struct Store {
    conn: Connection,
}

fn note_head(row: &Row<'_>) -> rusqlite::Result<NoteHead> {
    Ok(NoteHead {
        id: row.get(0)?,
        title: row.get(1)?,
        folder: row.get(2)?,
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // WAL + NORMAL: a killed process loses at most the last transactions,
        // never corrupts the file.
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::NewerSchema(version));
        }
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION};"))?;
        Ok(Self { conn })
    }

    pub fn is_seeded(&self) -> Result<bool> {
        Ok(self.setting("fixture_seed")?.is_some())
    }

    /// Replaces all content with the fixture, atomically. Settings other than
    /// the fixture identity are kept.
    pub fn seed(&mut self, f: &Fixture) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute_batch("DELETE FROM notes; DELETE FROM tasks; DELETE FROM data_rows;")?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO notes (id, title, folder, tags, body, archived, updated_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for n in &f.notes {
                stmt.execute(params![
                    n.id,
                    n.title,
                    n.folder,
                    serde_json::to_string(&n.tags)?,
                    n.body,
                    n.archived,
                    n.updated_ms
                ])?;
            }
            let mut stmt = tx.prepare(
                "INSERT INTO tasks (id, title, priority, status, due_day, reminder_day)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for t in &f.tasks {
                stmt.execute(params![
                    t.id,
                    t.title,
                    t.priority.as_i64(),
                    t.status.as_i64(),
                    t.due_day,
                    t.reminder_day
                ])?;
            }
            let mut stmt = tx.prepare(
                "INSERT INTO data_rows (id, name, category, region, amount_cents, quantity, score_milli)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for r in &f.rows {
                stmt.execute(params![
                    r.id,
                    r.name,
                    r.category,
                    r.region,
                    r.amount_cents,
                    r.quantity,
                    r.score_milli
                ])?;
            }
            let mut stmt =
                tx.prepare("INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)")?;
            stmt.execute(params!["fixture_seed", f.seed.to_string()])?;
            stmt.execute(params!["fixture_profile", f.profile])?;
            stmt.execute(params!["fixture_schema", f.schema_version.to_string()])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Non-archived note heads in ascending id order; an empty or blank query
    /// lists all of them.
    pub fn note_heads(&self, query: &str) -> Result<Vec<NoteHead>> {
        let needle = normalize(query);
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, title, folder FROM notes
             WHERE archived = 0
               AND (?1 = '' OR instr(lower(title), ?1) > 0 OR instr(lower(body), ?1) > 0)
             ORDER BY id",
        )?;
        let heads = stmt
            .query_map(params![needle], note_head)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(heads)
    }

    /// Ids of every note (archived included) matching the query: the same
    /// rule as `search::search_note_ids`.
    pub fn search_note_ids(&self, query: &str) -> Result<Vec<String>> {
        let needle = normalize(query);
        let mut stmt = self.conn.prepare_cached(
            "SELECT id FROM notes
             WHERE ?1 = '' OR instr(lower(title), ?1) > 0 OR instr(lower(body), ?1) > 0
             ORDER BY id",
        )?;
        let ids = stmt
            .query_map(params![needle], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(ids)
    }

    pub fn search_row_ids(&self, query: &str) -> Result<Vec<u32>> {
        let needle = normalize(query);
        let mut stmt = self.conn.prepare_cached(
            "SELECT id FROM data_rows
             WHERE ?1 = '' OR instr(lower(name), ?1) > 0
                OR instr(lower(category), ?1) > 0 OR instr(lower(region), ?1) > 0
             ORDER BY id",
        )?;
        let ids = stmt
            .query_map(params![needle], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<u32>>>()?;
        Ok(ids)
    }

    fn read_note(row: &Row<'_>) -> rusqlite::Result<(Note, String)> {
        let tags: String = row.get(3)?;
        Ok((
            Note {
                id: row.get(0)?,
                title: row.get(1)?,
                folder: row.get(2)?,
                tags: Vec::new(),
                body: row.get(4)?,
                archived: row.get(5)?,
                updated_ms: row.get(6)?,
            },
            tags,
        ))
    }

    fn finish_note((mut note, tags): (Note, String)) -> Result<Note> {
        note.tags = serde_json::from_str(&tags)?;
        Ok(note)
    }

    pub fn note(&self, id: &str) -> Result<Option<Note>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, title, folder, tags, body, archived, updated_ms FROM notes WHERE id = ?1",
        )?;
        stmt.query_row(params![id], Self::read_note)
            .optional()?
            .map(Self::finish_note)
            .transpose()
    }

    pub fn all_notes(&self) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, folder, tags, body, archived, updated_ms FROM notes ORDER BY id",
        )?;
        let raw = stmt
            .query_map([], Self::read_note)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        raw.into_iter().map(Self::finish_note).collect()
    }

    /// Returns false when no note has that id.
    pub fn save_note_body(&self, id: &str, body: &str, updated_ms: i64) -> Result<bool> {
        let changed = self
            .conn
            .prepare_cached("UPDATE notes SET body = ?2, updated_ms = ?3 WHERE id = ?1")?
            .execute(params![id, body, updated_ms])?;
        Ok(changed == 1)
    }

    /// The id a new note gets: one past the highest existing `n-NNNN`.
    pub fn next_note_id(&self) -> Result<String> {
        let last: Option<String> = self
            .conn
            .query_row("SELECT id FROM notes ORDER BY id DESC LIMIT 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        let number = match last.as_deref().and_then(|id| id.strip_prefix("n-")) {
            Some(digits) => digits
                .parse::<u32>()
                .map_err(|_| StoreError::Corrupt(format!("note id {last:?}")))?
                .checked_add(1)
                .ok_or_else(|| StoreError::Corrupt("note ids exhausted".to_string()))?,
            None => 1,
        };
        Ok(format!("n-{number:04}"))
    }

    /// Inserts an empty, non-archived note. Fails if the id already exists.
    pub fn create_note(&self, id: &str, title: &str, folder: &str, now_ms: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO notes (id, title, folder, tags, body, archived, updated_ms)
             VALUES (?1, ?2, ?3, '[]', ?4, 0, ?5)",
            params![id, title, folder, format!("# {title}\n\n"), now_ms],
        )?;
        Ok(())
    }

    /// Returns false when no note has that id.
    pub fn rename_note(&self, id: &str, title: &str) -> Result<bool> {
        let changed = self
            .conn
            .execute("UPDATE notes SET title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(changed == 1)
    }

    /// Returns false when no note has that id.
    pub fn set_note_archived(&self, id: &str, archived: bool) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE notes SET archived = ?2 WHERE id = ?1",
            params![id, archived],
        )?;
        Ok(changed == 1)
    }

    /// Returns false when no task has that id.
    pub fn set_task_priority(&self, id: &str, priority: Priority) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE tasks SET priority = ?2 WHERE id = ?1",
            params![id, priority.as_i64()],
        )?;
        Ok(changed == 1)
    }

    /// Returns false when no task has that id.
    pub fn set_task_due(&self, id: &str, due_day: i32) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE tasks SET due_day = ?2 WHERE id = ?1",
            params![id, due_day],
        )?;
        Ok(changed == 1)
    }

    /// Marks every listed task done in one transaction: all or none.
    /// Returns how many rows changed.
    pub fn complete_tasks(&mut self, ids: &[String]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut changed = 0usize;
        {
            let mut stmt = tx.prepare("UPDATE tasks SET status = ?2 WHERE id = ?1")?;
            for id in ids {
                changed += stmt.execute(params![id, Status::Done.as_i64()])?;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn tasks(&self) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, priority, status, due_day, reminder_day FROM tasks ORDER BY id",
        )?;
        let raw = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i32>(4)?,
                    row.get::<_, Option<i32>>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        raw.into_iter()
            .map(|(id, title, priority, status, due_day, reminder_day)| {
                Ok(Task {
                    priority: Priority::from_i64(priority)
                        .ok_or_else(|| StoreError::Corrupt(format!("priority {priority} in {id}")))?,
                    status: Status::from_i64(status)
                        .ok_or_else(|| StoreError::Corrupt(format!("status {status} in {id}")))?,
                    id,
                    title,
                    due_day,
                    reminder_day,
                })
            })
            .collect()
    }

    /// Returns false when no task has that id.
    pub fn set_task_status(&self, id: &str, status: Status) -> Result<bool> {
        let changed = self
            .conn
            .prepare_cached("UPDATE tasks SET status = ?2 WHERE id = ?1")?
            .execute(params![id, status.as_i64()])?;
        Ok(changed == 1)
    }

    pub fn all_rows(&self) -> Result<Vec<DataRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, category, region, amount_cents, quantity, score_milli
             FROM data_rows ORDER BY id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(DataRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    category: row.get(2)?,
                    region: row.get(3)?,
                    amount_cents: row.get(4)?,
                    quantity: row.get(5)?,
                    score_milli: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT value FROM settings WHERE key = ?1")?
            .query_row(params![key], |row| row.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn
            .prepare_cached("INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)")?
            .execute(params![key, value])?;
        Ok(())
    }

    /// Digests of the stored records, comparable with `Fixture::expected`.
    pub fn digests(&self) -> Result<Digests> {
        let (notes, tasks, rows) =
            fixture::digests(&self.all_notes()?, &self.tasks()?, &self.all_rows()?)?;
        Ok(Digests { notes, tasks, rows })
    }

    /// SQLite's own structural check; true when the file is sound.
    pub fn integrity_ok(&self) -> Result<bool> {
        let verdict: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        Ok(verdict == "ok")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{generate, Profile, DEFAULT_SEED};
    use crate::search;

    fn seeded() -> (Store, Fixture) {
        let fixture = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        let mut store = Store::open_in_memory().unwrap();
        store.seed(&fixture).unwrap();
        (store, fixture)
    }

    fn temp_db(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pulsebench-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pulsebench.db");
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn seeded_digests_match_fixture() {
        let (store, fixture) = seeded();
        let d = store.digests().unwrap();
        assert_eq!(d.notes, fixture.expected.notes_sha256);
        assert_eq!(d.tasks, fixture.expected.tasks_sha256);
        assert_eq!(d.rows, fixture.expected.rows_sha256);
        assert!(store.is_seeded().unwrap());
        assert!(store.integrity_ok().unwrap());
    }

    #[test]
    fn sql_search_equals_the_pure_contract() {
        let (store, fixture) = seeded();
        for expected in &fixture.expected.searches {
            assert_eq!(
                store.search_note_ids(&expected.query).unwrap(),
                expected.note_ids,
                "notes for {:?}",
                expected.query
            );
            assert_eq!(
                store.search_row_ids(&expected.query).unwrap(),
                expected.row_ids,
                "rows for {:?}",
                expected.query
            );
        }
        // Every single word of the vocabulary agrees too.
        for word in ["pulse", "MICA", " Commit ", ""] {
            assert_eq!(
                store.search_note_ids(word).unwrap(),
                search::search_note_ids(&fixture.notes, word)
            );
        }
    }

    #[test]
    fn note_heads_hide_archived_notes() {
        let (store, fixture) = seeded();
        let live = fixture.notes.iter().filter(|n| !n.archived).count();
        assert!(live < fixture.notes.len(), "fixture should contain archived notes");
        assert_eq!(store.note_heads("").unwrap().len(), live);
    }

    #[test]
    fn edits_persist_across_reopen() {
        let path = temp_db("persist");
        let fixture = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        {
            let mut store = Store::open(&path).unwrap();
            store.seed(&fixture).unwrap();
            assert!(store.save_note_body("n-0001", "edited body", 42).unwrap());
            assert!(store.set_task_status("t-0001", Status::Done).unwrap());
            store.set_setting("theme", "dark").unwrap();
            assert!(!store.save_note_body("n-9999", "x", 1).unwrap());
            assert!(!store.set_task_status("t-9999", Status::Done).unwrap());
        }
        let store = Store::open(&path).unwrap();
        let note = store.note("n-0001").unwrap().unwrap();
        assert_eq!((note.body.as_str(), note.updated_ms), ("edited body", 42));
        assert_eq!(store.tasks().unwrap()[0].status, Status::Done);
        assert_eq!(store.setting("theme").unwrap().as_deref(), Some("dark"));
        assert_eq!(store.note("n-9999").unwrap(), None);
        // Untouched records are still exactly the fixture's.
        assert_eq!(store.digests().unwrap().rows, fixture.expected.rows_sha256);
        assert!(store.integrity_ok().unwrap());
    }

    #[test]
    fn reseed_restores_fixture_and_keeps_settings() {
        let (mut store, fixture) = seeded();
        store.save_note_body("n-0003", "changed", 1).unwrap();
        store.set_setting("theme", "dark").unwrap();
        assert_ne!(store.digests().unwrap().notes, fixture.expected.notes_sha256);
        store.seed(&fixture).unwrap();
        assert_eq!(store.digests().unwrap().notes, fixture.expected.notes_sha256);
        assert_eq!(store.setting("theme").unwrap().as_deref(), Some("dark"));
    }

    #[test]
    fn refuses_a_newer_schema() {
        let path = temp_db("newer");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA user_version=99;").unwrap();
        }
        assert!(matches!(Store::open(&path), Err(StoreError::NewerSchema(99))));
    }

    #[test]
    fn hostile_query_text_is_data_not_sql() {
        let (store, _) = seeded();
        let ids = store.search_note_ids("'; DROP TABLE notes; --").unwrap();
        assert!(ids.is_empty());
        assert_eq!(store.all_notes().unwrap().len(), 100);
    }
}
