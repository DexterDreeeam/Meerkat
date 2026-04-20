use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use crate::storage::{error::StorageError, schema::{run_migrations, META_MIGRATIONS}};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    pub id:          Option<i64>,
    pub rel_path:    String,
    pub mtime_ns:    i64,
    pub size_bytes:  i64,
    pub xxhash64:    Option<i64>,
    pub status:      FileStatus,
    pub chunk_count: u32,
    pub indexed_at:  i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Pending,
    Indexed,
    TooLarge,
    Binary,
    Failed,
}

impl FileStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            FileStatus::Pending  => "pending",
            FileStatus::Indexed  => "indexed",
            FileStatus::TooLarge => "too_large",
            FileStatus::Binary   => "binary",
            FileStatus::Failed   => "failed",
        }
    }
}

impl std::str::FromStr for FileStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pending"   => Ok(FileStatus::Pending),
            "indexed"   => Ok(FileStatus::Indexed),
            "too_large" => Ok(FileStatus::TooLarge),
            "binary"    => Ok(FileStatus::Binary),
            "failed"    => Ok(FileStatus::Failed),
            other       => Err(format!("unknown file status: {}", other)),
        }
    }
}

/// Lightweight key used for delta detection (avoid loading full record).
#[derive(Debug)]
pub struct DeltaKey {
    pub id:       i64,
    pub mtime_ns: i64,
    pub xxhash64: Option<i64>,
    pub status:   FileStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaStats {
    pub total_files:   i64,
    pub indexed_files: i64,
    pub pending_files: i64,
    pub failed_files:  i64,
}

pub struct MetaDb {
    conn: Mutex<Connection>,
}

impl MetaDb {
    pub fn open(db_path: &Path) -> Result<Self, StorageError> {
        let conn = Connection::open(db_path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
        run_migrations(&conn, META_MIGRATIONS)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn upsert_file(&self, rec: &FileRecord) -> Result<i64, StorageError> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO files(rel_path, mtime_ns, size_bytes, xxhash64, status, chunk_count, indexed_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(rel_path) DO UPDATE SET
               mtime_ns=excluded.mtime_ns,
               size_bytes=excluded.size_bytes,
               xxhash64=excluded.xxhash64,
               status=excluded.status,
               chunk_count=excluded.chunk_count,
               indexed_at=excluded.indexed_at",
            params![
                rec.rel_path, rec.mtime_ns, rec.size_bytes,
                rec.xxhash64, rec.status.as_str(), rec.chunk_count, rec.indexed_at
            ],
        )?;
        let id = conn.query_row(
            "SELECT id FROM files WHERE rel_path=?1",
            params![rec.rel_path],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn get_by_rel_path(&self, rel_path: &str) -> Result<Option<FileRecord>, StorageError> {
        let conn = self.conn.lock().unwrap();
        let result = conn.query_row(
            "SELECT id,rel_path,mtime_ns,size_bytes,xxhash64,status,chunk_count,indexed_at
             FROM files WHERE rel_path=?1",
            params![rel_path],
            map_file_record,
        );
        match result {
            Ok(r)                                   => Ok(Some(r)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e)                                  => Err(e.into()),
        }
    }

    pub fn get_delta_key(&self, rel_path: &str) -> Result<Option<DeltaKey>, StorageError> {
        let conn = self.conn.lock().unwrap();
        let result = conn.query_row(
            "SELECT id, mtime_ns, xxhash64, status FROM files WHERE rel_path=?1",
            params![rel_path],
            |r| {
                let status_str: String = r.get(3)?;
                Ok(DeltaKey {
                    id:       r.get(0)?,
                    mtime_ns: r.get(1)?,
                    xxhash64: r.get(2)?,
                    status:   status_str.parse().unwrap_or(FileStatus::Failed),
                })
            },
        );
        match result {
            Ok(k)                                   => Ok(Some(k)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e)                                  => Err(e.into()),
        }
    }

    pub fn delete_by_rel_path(&self, rel_path: &str) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM files WHERE rel_path=?1", params![rel_path])?;
        Ok(())
    }

    pub fn list_by_status(&self, status: FileStatus, limit: usize) -> Result<Vec<FileRecord>, StorageError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id,rel_path,mtime_ns,size_bytes,xxhash64,status,chunk_count,indexed_at
             FROM files WHERE status=?1 LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![status.as_str(), limit as i64], map_file_record)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn batch_upsert(&self, records: &[FileRecord]) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap();
        let tx = conn.unchecked_transaction()?;
        for rec in records {
            tx.execute(
                "INSERT INTO files(rel_path,mtime_ns,size_bytes,xxhash64,status,chunk_count,indexed_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7)
                 ON CONFLICT(rel_path) DO UPDATE SET
                   mtime_ns=excluded.mtime_ns, size_bytes=excluded.size_bytes,
                   xxhash64=excluded.xxhash64, status=excluded.status,
                   chunk_count=excluded.chunk_count, indexed_at=excluded.indexed_at",
                params![
                    rec.rel_path, rec.mtime_ns, rec.size_bytes,
                    rec.xxhash64, rec.status.as_str(), rec.chunk_count, rec.indexed_at
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn stats(&self) -> Result<MetaStats, StorageError> {
        let conn = self.conn.lock().unwrap();
        let total   = conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))?;
        let indexed = conn.query_row("SELECT COUNT(*) FROM files WHERE status='indexed'", [], |r| r.get(0))?;
        let pending = conn.query_row("SELECT COUNT(*) FROM files WHERE status='pending'", [], |r| r.get(0))?;
        let failed  = conn.query_row("SELECT COUNT(*) FROM files WHERE status='failed'", [], |r| r.get(0))?;
        Ok(MetaStats { total_files: total, indexed_files: indexed, pending_files: pending, failed_files: failed })
    }
}

fn map_file_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<FileRecord> {
    let status_str: String = r.get(5)?;
    Ok(FileRecord {
        id:          Some(r.get(0)?),
        rel_path:    r.get(1)?,
        mtime_ns:    r.get(2)?,
        size_bytes:  r.get(3)?,
        xxhash64:    r.get(4)?,
        status:      status_str.parse().unwrap_or(FileStatus::Failed),
        chunk_count: r.get::<_, i64>(6)? as u32,
        indexed_at:  r.get(7)?,
    })
}
