use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use crate::storage::{error::StorageError, schema::{run_migrations, FTS_MIGRATIONS}};

#[derive(Debug, Clone)]
pub struct ContentChunk {
    pub file_id:    i64,
    pub chunk_idx:  u32,
    pub line_start: u32,
    pub body:       String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FtsRow {
    pub file_id:    i64,
    pub chunk_idx:  u32,
    pub line_start: u32,
    pub snippet:    String,
    pub rank:       f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FtsStats {
    pub total_chunks: i64,
    pub total_files:  i64,
}

pub struct FtsDb {
    conn: Mutex<Connection>,
}

impl FtsDb {
    pub fn open(db_path: &Path) -> Result<Self, StorageError> {
        let conn = Connection::open(db_path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        run_migrations(&conn, FTS_MIGRATIONS)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    /// Delete all chunks for a file_id, then insert new chunks in one transaction.
    pub fn replace_file(&self, file_id: i64, chunks: &[ContentChunk]) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap();
        let tx = conn.unchecked_transaction()?;
        tx.execute("DELETE FROM content WHERE file_id=?1", params![file_id])?;
        tx.execute("DELETE FROM file_chunks WHERE file_id=?1", params![file_id])?;
        for chunk in chunks {
            tx.execute(
                "INSERT INTO content(file_id, chunk_idx, line_start, body) VALUES(?1,?2,?3,?4)",
                params![chunk.file_id, chunk.chunk_idx, chunk.line_start, chunk.body],
            )?;
        }
        if !chunks.is_empty() {
            tx.execute(
                "INSERT INTO file_chunks(file_id, chunk_count) VALUES(?1,?2)
                 ON CONFLICT(file_id) DO UPDATE SET chunk_count=excluded.chunk_count",
                params![file_id, chunks.len() as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_file(&self, file_id: i64) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM content WHERE file_id=?1", params![file_id])?;
        conn.execute("DELETE FROM file_chunks WHERE file_id=?1", params![file_id])?;
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<FtsRow>, StorageError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT file_id, chunk_idx, line_start,
                    snippet(content, 3, '[', ']', '...', 16),
                    rank
             FROM content
             WHERE body MATCH ?1
             ORDER BY rank
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![query, limit as i64], |r| {
            Ok(FtsRow {
                file_id:    r.get(0)?,
                chunk_idx:  r.get::<_, i64>(1)? as u32,
                line_start: r.get::<_, i64>(2)? as u32,
                snippet:    r.get(3)?,
                rank:       r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn batch_replace(
        &self,
        batch: &[(i64, Vec<ContentChunk>)],
    ) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap();
        let tx = conn.unchecked_transaction()?;
        for (file_id, chunks) in batch {
            tx.execute("DELETE FROM content WHERE file_id=?1", params![file_id])?;
            tx.execute("DELETE FROM file_chunks WHERE file_id=?1", params![file_id])?;
            for chunk in chunks {
                tx.execute(
                    "INSERT INTO content(file_id, chunk_idx, line_start, body) VALUES(?1,?2,?3,?4)",
                    params![chunk.file_id, chunk.chunk_idx, chunk.line_start, chunk.body],
                )?;
            }
            if !chunks.is_empty() {
                tx.execute(
                    "INSERT INTO file_chunks(file_id, chunk_count) VALUES(?1,?2)
                     ON CONFLICT(file_id) DO UPDATE SET chunk_count=excluded.chunk_count",
                    params![file_id, chunks.len() as i64],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn stats(&self) -> Result<FtsStats, StorageError> {
        let conn = self.conn.lock().unwrap();
        let total_chunks = conn.query_row("SELECT COUNT(*) FROM content", [], |r| r.get(0))?;
        let total_files  = conn.query_row("SELECT COUNT(*) FROM file_chunks", [], |r| r.get(0))?;
        Ok(FtsStats { total_chunks, total_files })
    }
}
