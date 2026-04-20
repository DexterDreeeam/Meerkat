CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS files (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    rel_path     TEXT    NOT NULL UNIQUE,
    mtime_ns     INTEGER NOT NULL,
    size_bytes   INTEGER NOT NULL,
    xxhash64     INTEGER,
    status       TEXT    NOT NULL DEFAULT 'pending'
        CHECK(status IN ('pending','indexed','too_large','binary','failed')),
    chunk_count  INTEGER NOT NULL DEFAULT 1,
    indexed_at   INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_files_relpath ON files(rel_path);
CREATE        INDEX IF NOT EXISTS idx_files_mtime   ON files(mtime_ns);
CREATE        INDEX IF NOT EXISTS idx_files_status  ON files(status);
