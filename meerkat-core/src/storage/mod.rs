pub mod error;
pub mod path_hash;
pub mod schema;
pub mod global_db;
pub mod meta_db;
pub mod fts_db;
pub mod dir_storage;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use error::StorageError;
use global_db::GlobalDb;
use dir_storage::{DirStats, DirStorage};
use path_hash::path_hash;

#[derive(Debug, Clone)]
pub struct DirStorageInfo {
    pub sha256:     String,
    pub root_path:  PathBuf,
    pub store_path: PathBuf,
}

pub struct StorageManager {
    pub root:   PathBuf,
    global:     GlobalDb,
    dir_stores: RwLock<HashMap<String, Arc<DirStorage>>>,
}

impl StorageManager {
    /// Open or create ~/.meerkat structure and global.db.
    pub fn open(root: &Path) -> Result<Self, StorageError> {
        std::fs::create_dir_all(root)?;
        std::fs::create_dir_all(root.join("indices"))?;
        let global = GlobalDb::open(&root.join("global.db"))?;
        Ok(Self {
            root:       root.to_path_buf(),
            global,
            dir_stores: RwLock::new(HashMap::new()),
        })
    }

    pub fn global(&self) -> &GlobalDb { &self.global }

    /// Compute where a directory's storage folder lives (deterministic, no side effects).
    pub fn storage_path_for(&self, path: &Path) -> PathBuf {
        self.root.join("indices").join(path_hash(path))
    }

    /// Get or open the DirStorage for a given directory.
    /// Creates indices/<full-sha256>/ and both DBs if they don't exist.
    /// Registers in global.db if not already enlisted.
    pub fn get_or_open_dir(&self, path: &Path) -> Result<Arc<DirStorage>, StorageError> {
        let sha = path_hash(path);
        {
            let guard = self.dir_stores.read().unwrap();
            if let Some(ds) = guard.get(&sha) {
                return Ok(Arc::clone(ds));
            }
        }
        // Not open yet — open it
        let store_path = self.root.join("indices").join(&sha);
        let canonical  = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let path_str   = canonical.to_string_lossy();

        // Register in global.db (idempotent)
        self.global.insert_enlisted_dir(&path_str, &sha)?;

        let ds = Arc::new(DirStorage::open(&store_path, &canonical, &sha)?);
        {
            let mut guard = self.dir_stores.write().unwrap();
            guard.insert(sha, Arc::clone(&ds));
        }
        Ok(ds)
    }

    /// Get an already-open DirStorage by its full sha256 string.
    pub fn get_by_hash(&self, sha256: &str) -> Option<Arc<DirStorage>> {
        let guard = self.dir_stores.read().unwrap();
        guard.get(sha256).map(Arc::clone)
    }

    /// Remove a directory: close handles, delete storage folder, remove from global.db.
    pub fn remove_dir(&self, path: &Path) -> Result<(), StorageError> {
        let sha = path_hash(path);
        {
            let mut guard = self.dir_stores.write().unwrap();
            guard.remove(&sha);
        }
        let store_path = self.root.join("indices").join(&sha);
        if store_path.exists() {
            std::fs::remove_dir_all(&store_path)?;
        }
        self.global.remove_enlisted(&sha)?;
        Ok(())
    }

    /// List all open DirStorages.
    pub fn list_dirs(&self) -> Vec<DirStorageInfo> {
        let guard = self.dir_stores.read().unwrap();
        guard.values().map(|ds| DirStorageInfo {
            sha256:     ds.sha256.clone(),
            root_path:  ds.root_path.clone(),
            store_path: ds.store_path.clone(),
        }).collect()
    }

    /// Restore previously enlisted directories from global.db (called on daemon startup).
    pub fn restore_from_global(&self) -> Result<Vec<Arc<DirStorage>>, StorageError> {
        let enlisted = self.global.list_enlisted()?;
        let mut result = Vec::new();
        for dir in enlisted {
            let path = PathBuf::from(&dir.path);
            match self.get_or_open_dir(&path) {
                Ok(ds) => result.push(ds),
                Err(e) => log::warn!("Failed to restore dir {}: {}", dir.path, e),
            }
        }
        Ok(result)
    }

    pub fn all_stats(&self) -> Vec<Result<DirStats, StorageError>> {
        let guard = self.dir_stores.read().unwrap();
        guard.values().map(|ds| ds.stats()).collect()
    }
}

