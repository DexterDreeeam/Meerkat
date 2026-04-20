//! Filesystem watcher: monitors enlisted directories for changes,
//! debounces events, routes to per-shard workers.
//!
//! Full implementation in next milestone.

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum WatchEvent {
    Created(PathBuf),
    Modified(PathBuf),
    Deleted(PathBuf),
    Renamed { from: PathBuf, to: PathBuf },
}

pub struct WatcherManager;

impl WatcherManager {
    pub fn new() -> Self { Self }
}

impl Default for WatcherManager {
    fn default() -> Self { Self::new() }
}
