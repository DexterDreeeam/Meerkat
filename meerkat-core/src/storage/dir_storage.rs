use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use crate::storage::{
    error::StorageError,
    meta_db::{FileRecord, MetaDb, MetaStats},
    fts_db::{ContentChunk, FtsDb, FtsRow, FtsStats},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirStats {
    pub sha256:      String,
    pub root_path:   PathBuf,
    pub store_path:  PathBuf,
    pub meta:        MetaStats,
    pub fts:         FtsStats,
}

pub struct DirStorage {
    pub sha256:     String,
    pub root_path:  PathBuf,
    pub store_path: PathBuf,
    meta:           MetaDb,
    fts:            FtsDb,
}

impl DirStorage {
    /// Open both DBs (create if not exist), run migrations.
    pub fn open(store_path: &Path, root_path: &Path, sha256: &str) -> Result<Self, StorageError> {
        std::fs::create_dir_all(store_path)?;
        let meta = MetaDb::open(&store_path.join("meta.db"))?;
        let fts  = FtsDb::open(&store_path.join("fts.db"))?;
        Ok(Self {
            sha256:     sha256.to_string(),
            root_path:  root_path.to_path_buf(),
            store_path: store_path.to_path_buf(),
            meta,
            fts,
        })
    }

    pub fn meta(&self) -> &MetaDb { &self.meta }
    pub fn fts(&self)  -> &FtsDb  { &self.fts  }

    /// Atomically update file metadata and FTS content.
    pub fn upsert_file(
        &self,
        file:    &FileRecord,
        content: &str,
    ) -> Result<(), StorageError> {
        let file_id = self.meta.upsert_file(file)?;
        let chunks  = chunk_content(file_id, content, 1000, 50);
        self.fts.replace_file(file_id, &chunks)?;
        Ok(())
    }

    /// Remove a file from both meta and FTS.
    pub fn remove_file(&self, rel_path: &str) -> Result<(), StorageError> {
        if let Some(rec) = self.meta.get_by_rel_path(rel_path)? {
            if let Some(file_id) = rec.id {
                self.fts.delete_file(file_id)?;
            }
            self.meta.delete_by_rel_path(rel_path)?;
        }
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<FtsRow>, StorageError> {
        self.fts.search(query, limit)
    }

    pub fn stats(&self) -> Result<DirStats, StorageError> {
        Ok(DirStats {
            sha256:     self.sha256.clone(),
            root_path:  self.root_path.clone(),
            store_path: self.store_path.clone(),
            meta:       self.meta.stats()?,
            fts:        self.fts.stats()?,
        })
    }
}

/// Split content into overlapping chunks of `chunk_lines` lines with `overlap` lines.
fn chunk_content(
    file_id:     i64,
    content:     &str,
    chunk_lines: usize,
    overlap:     usize,
) -> Vec<ContentChunk> {
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return vec![ContentChunk {
            file_id,
            chunk_idx:  0,
            line_start: 1,
            body:       String::new(),
        }];
    }

    let mut chunks = Vec::new();
    let step = chunk_lines.saturating_sub(overlap).max(1);
    let mut start = 0usize;
    let mut chunk_idx = 0u32;

    while start < lines.len() {
        let end = (start + chunk_lines).min(lines.len());
        let body = lines[start..end].join("\n");
        chunks.push(ContentChunk {
            file_id,
            chunk_idx,
            line_start: (start + 1) as u32,
            body,
        });
        chunk_idx += 1;
        if end == lines.len() { break; }
        start += step;
    }

    chunks
}
