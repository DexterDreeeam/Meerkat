CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS content USING fts5(
    file_id    UNINDEXED,
    chunk_idx  UNINDEXED,
    line_start UNINDEXED,
    body,
    tokenize = 'trigram'
);

CREATE TABLE IF NOT EXISTS file_chunks (
    file_id     INTEGER NOT NULL PRIMARY KEY,
    chunk_count INTEGER NOT NULL DEFAULT 1
);
