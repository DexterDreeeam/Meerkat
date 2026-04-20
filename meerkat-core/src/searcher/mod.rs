//! Fan-out searcher: queries all per-directory FTS DBs, merges results.
//! Full implementation in next milestone.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub path:        PathBuf,
    pub line_number: u32,
    pub snippet:     String,
    pub score:       f64,
    pub dir_root:    PathBuf,
}
