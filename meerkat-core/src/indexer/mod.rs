//! Incremental file indexer: reads file content and writes to FTS DB.
//! Full implementation in next milestone.

pub struct IndexerManager;

impl IndexerManager {
    pub fn new() -> Self { Self }
}

impl Default for IndexerManager {
    fn default() -> Self { Self::new() }
}
