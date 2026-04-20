use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Directory not found in registry: {0}")]
    DirNotFound(String),

    #[error("Migration failed at version {version}: {reason}")]
    MigrationFailed { version: u32, reason: String },

    #[error("Path encoding error: {0}")]
    PathEncoding(String),

    #[error("Database already open: {0}")]
    AlreadyOpen(String),
}
