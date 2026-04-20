use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use crate::storage::{error::StorageError, schema::{run_migrations, GLOBAL_MIGRATIONS}};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnlistedDir {
    pub id:          i64,
    pub path:        String,
    pub path_sha256: String,
    pub enlisted_at: i64,
    pub scan_status: ScanStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanStatus {
    Pending,
    Scanning,
    Ready,
    Error,
}

impl ScanStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            ScanStatus::Pending  => "pending",
            ScanStatus::Scanning => "scanning",
            ScanStatus::Ready    => "ready",
            ScanStatus::Error    => "error",
        }
    }
}

impl std::str::FromStr for ScanStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pending"  => Ok(ScanStatus::Pending),
            "scanning" => Ok(ScanStatus::Scanning),
            "ready"    => Ok(ScanStatus::Ready),
            "error"    => Ok(ScanStatus::Error),
            other      => Err(format!("unknown scan_status: {}", other)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    pub last_scanned_dir: String,
    pub files_processed:  i64,
    pub bytes_processed:  i64,
    pub updated_at:       i64,
}

pub struct GlobalDb {
    conn: Mutex<Connection>,
}

impl GlobalDb {
    pub fn open(db_path: &Path) -> Result<Self, StorageError> {
        let conn = Connection::open(db_path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;")?;
        run_migrations(&conn, GLOBAL_MIGRATIONS)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn insert_enlisted_dir(&self, path: &str, sha256: &str) -> Result<i64, StorageError> {
        let conn = self.conn.lock().unwrap();
        let now = now_ms();
        conn.execute(
            "INSERT OR IGNORE INTO enlisted_dirs(path, path_sha256, enlisted_at, scan_status) VALUES(?1,?2,?3,'pending')",
            params![path, sha256, now],
        )?;
        let id = conn.query_row(
            "SELECT id FROM enlisted_dirs WHERE path_sha256 = ?1",
            params![sha256],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn update_scan_status(&self, id: i64, status: ScanStatus) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE enlisted_dirs SET scan_status=?1 WHERE id=?2",
            params![status.as_str(), id],
        )?;
        Ok(())
    }

    pub fn upsert_checkpoint(&self, dir_id: i64, cp: &Checkpoint) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO scan_checkpoints(dir_id,last_scanned_dir,files_processed,bytes_processed,updated_at)
             VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(dir_id) DO UPDATE SET
               last_scanned_dir=excluded.last_scanned_dir,
               files_processed=excluded.files_processed,
               bytes_processed=excluded.bytes_processed,
               updated_at=excluded.updated_at",
            params![dir_id, cp.last_scanned_dir, cp.files_processed, cp.bytes_processed, cp.updated_at],
        )?;
        Ok(())
    }

    pub fn get_checkpoint(&self, dir_id: i64) -> Result<Option<Checkpoint>, StorageError> {
        let conn = self.conn.lock().unwrap();
        let result = conn.query_row(
            "SELECT last_scanned_dir, files_processed, bytes_processed, updated_at
             FROM scan_checkpoints WHERE dir_id=?1",
            params![dir_id],
            |r| Ok(Checkpoint {
                last_scanned_dir: r.get(0)?,
                files_processed:  r.get(1)?,
                bytes_processed:  r.get(2)?,
                updated_at:       r.get(3)?,
            }),
        );
        match result {
            Ok(cp)                                  => Ok(Some(cp)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e)                                  => Err(e.into()),
        }
    }

    pub fn list_enlisted(&self) -> Result<Vec<EnlistedDir>, StorageError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, path, path_sha256, enlisted_at, scan_status FROM enlisted_dirs ORDER BY enlisted_at",
        )?;
        let rows = stmt.query_map([], |r| {
            let status_str: String = r.get(4)?;
            Ok(EnlistedDir {
                id:          r.get(0)?,
                path:        r.get(1)?,
                path_sha256: r.get(2)?,
                enlisted_at: r.get(3)?,
                scan_status: status_str.parse().unwrap_or(ScanStatus::Error),
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn remove_enlisted(&self, sha256: &str) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM enlisted_dirs WHERE path_sha256=?1", params![sha256])?;
        Ok(())
    }

    pub fn get_by_sha256(&self, sha256: &str) -> Result<Option<EnlistedDir>, StorageError> {
        let conn = self.conn.lock().unwrap();
        let result = conn.query_row(
            "SELECT id, path, path_sha256, enlisted_at, scan_status FROM enlisted_dirs WHERE path_sha256=?1",
            params![sha256],
            |r| {
                let status_str: String = r.get(4)?;
                Ok(EnlistedDir {
                    id:          r.get(0)?,
                    path:        r.get(1)?,
                    path_sha256: r.get(2)?,
                    enlisted_at: r.get(3)?,
                    scan_status: status_str.parse().unwrap_or(ScanStatus::Error),
                })
            },
        );
        match result {
            Ok(d)                                   => Ok(Some(d)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e)                                  => Err(e.into()),
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
