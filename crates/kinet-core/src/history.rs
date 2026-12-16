//! Download history (SQLite), stored next to the settings file.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use crate::paths;

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    pub id: i64,
    pub title: String,
    pub channel: Option<String>,
    pub url: String,
    pub thumbnail: Option<String>,
    pub preset: String,
    pub path: Option<PathBuf>,
    /// Unix seconds.
    pub finished_at: i64,
}

pub struct History {
    conn: Connection,
}

impl History {
    pub fn open() -> rusqlite::Result<Self> {
        let path = paths::history_db_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::open_at(&path)
    }

    pub fn open_at(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY,
                title TEXT NOT NULL,
                channel TEXT,
                url TEXT NOT NULL,
                thumbnail TEXT,
                preset TEXT NOT NULL,
                path TEXT,
                finished_at INTEGER NOT NULL
            );",
        )?;
        Ok(Self { conn })
    }

    /// Insert an entry; `id` of the argument is ignored.
    pub fn add(&self, e: &HistoryEntry) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO history (title, channel, url, thumbnail, preset, path, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                e.title,
                e.channel,
                e.url,
                e.thumbnail,
                e.preset,
                e.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                e.finished_at,
            ],
        )?;
        Ok(())
    }

    /// Newest first; `filter` matches title or channel case-insensitively.
    pub fn list(&self, filter: &str) -> rusqlite::Result<Vec<HistoryEntry>> {
        let like = format!("%{}%", filter.trim());
        let mut stmt = self.conn.prepare(
            "SELECT id, title, channel, url, thumbnail, preset, path, finished_at
             FROM history
             WHERE title LIKE ?1 OR IFNULL(channel, '') LIKE ?1
             ORDER BY finished_at DESC, id DESC",
        )?;
        stmt.query_map([like], |r| {
            Ok(HistoryEntry {
                id: r.get(0)?,
                title: r.get(1)?,
                channel: r.get(2)?,
                url: r.get(3)?,
                thumbnail: r.get(4)?,
                preset: r.get(5)?,
                path: r.get::<_, Option<String>>(6)?.map(PathBuf::from),
                finished_at: r.get(7)?,
            })
        })?
        .collect()
    }

    pub fn remove(&self, id: i64) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM history WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM history", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, at: i64) -> HistoryEntry {
        HistoryEntry {
            id: 0,
            title: title.into(),
            channel: Some("Chan".into()),
            url: "https://youtu.be/x".into(),
            thumbnail: None,
            preset: "MP4".into(),
            path: Some(PathBuf::from("C:/v.mp4")),
            finished_at: at,
        }
    }

    #[test]
    fn persists_across_reopen() {
        let path = std::env::temp_dir().join(format!("kinet-hist-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        History::open_at(&path).unwrap().add(&entry("Kept", 5)).unwrap();
        let again = History::open_at(&path).unwrap().list("").unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].path, Some(PathBuf::from("C:/v.mp4")));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn add_list_filter_remove() {
        let h = History::in_memory().unwrap();
        h.add(&entry("Alpha", 1)).unwrap();
        h.add(&entry("Beta", 2)).unwrap();
        let all = h.list("").unwrap();
        assert_eq!(all.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Beta", "Alpha"]);
        assert_eq!(h.list("alp").unwrap().len(), 1);
        h.remove(all[0].id).unwrap();
        assert_eq!(h.list("").unwrap().len(), 1);
        h.clear().unwrap();
        assert!(h.list("").unwrap().is_empty());
    }
}
