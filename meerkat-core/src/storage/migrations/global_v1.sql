CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS enlisted_dirs (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    path         TEXT    NOT NULL UNIQUE,
    path_sha256  TEXT    NOT NULL UNIQUE,
    enlisted_at  INTEGER NOT NULL,
    scan_status  TEXT    NOT NULL DEFAULT 'pending'
        CHECK(scan_status IN ('pending','scanning','ready','error'))
);

CREATE TABLE IF NOT EXISTS scan_checkpoints (
    dir_id           INTEGER NOT NULL REFERENCES enlisted_dirs(id) ON DELETE CASCADE,
    last_scanned_dir TEXT    NOT NULL DEFAULT '',
    files_processed  INTEGER NOT NULL DEFAULT 0,
    bytes_processed  INTEGER NOT NULL DEFAULT 0,
    updated_at       INTEGER NOT NULL,
    PRIMARY KEY (dir_id)
);
