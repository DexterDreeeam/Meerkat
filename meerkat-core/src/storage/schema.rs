use rusqlite::Connection;
use crate::storage::error::StorageError;

pub struct Migration {
    pub version: u32,
    pub sql: &'static str,
}

pub const GLOBAL_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("migrations/global_v1.sql"),
    },
];

pub const META_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("migrations/meta_v1.sql"),
    },
];

pub const FTS_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("migrations/fts_v1.sql"),
    },
];

pub fn run_migrations(
    conn: &Connection,
    migrations: &[Migration],
) -> Result<(), StorageError> {
    // Read current version
    let version: u32 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    for m in migrations.iter().filter(|m| m.version > version) {
        conn.execute_batch(m.sql).map_err(|e| StorageError::MigrationFailed {
            version: m.version,
            reason: e.to_string(),
        })?;
        conn.execute(
            "INSERT INTO schema_version(version) VALUES (?1)",
            rusqlite::params![m.version],
        )?;
    }
    Ok(())
}
