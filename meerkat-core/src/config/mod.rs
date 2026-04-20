use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeerkatConfig {
    /// Max file size to index (bytes). Files larger than this are skipped.
    pub max_file_size_bytes: u64,

    /// File extensions to index (lowercase, without dot).
    pub extensions: HashSet<String>,

    /// Directory names to exclude from scanning.
    pub exclude_dirs: Vec<String>,

    /// Number of file watcher worker threads (shards).
    pub watcher_workers: usize,

    /// Debounce window in milliseconds (suppress duplicate events per path).
    pub debounce_ms: u64,

    /// Scanner batch size: number of files per DB transaction.
    pub scan_batch_size: usize,

    /// Maximum lines per FTS chunk (overlapping chunks for large files).
    pub chunk_lines: usize,

    /// Overlap between consecutive chunks (lines).
    pub chunk_overlap: usize,

    /// IPC listen port (TCP 127.0.0.1).
    pub ipc_port: u16,
}

impl Default for MeerkatConfig {
    fn default() -> Self {
        let mut extensions = HashSet::new();
        for ext in &[
            "cpp", "hpp", "h", "c", "cc", "cxx",
            "cs", "java", "kt", "kts",
            "rs", "go", "py", "rb", "js", "ts",
            "txt", "md", "toml", "yaml", "yml", "json",
            "xml", "html", "css", "sh", "bat", "ps1",
        ] {
            extensions.insert(ext.to_string());
        }
        Self {
            max_file_size_bytes: 1024 * 1024,   // 1 MB
            extensions,
            exclude_dirs: vec![
                ".git".to_string(),
                ".svn".to_string(),
                "node_modules".to_string(),
                "target".to_string(),
                ".idea".to_string(),
                ".vs".to_string(),
                "__pycache__".to_string(),
            ],
            watcher_workers: num_cpus(),
            debounce_ms: 150,
            scan_batch_size: 200,
            chunk_lines: 1000,
            chunk_overlap: 50,
            ipc_port: 17897,
        }
    }
}

impl MeerkatConfig {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let cfg  = toml::from_str(&text)?;
        Ok(cfg)
    }

    pub fn load_or_default(path: &Path) -> Self {
        Self::load(path).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let text = toml::to_string_pretty(self)?;
        std::fs::write(path, text)?;
        Ok(())
    }

    pub fn is_excluded_dir(&self, name: &str) -> bool {
        self.exclude_dirs.iter().any(|e| e == name)
    }

    pub fn is_indexable_extension(&self, ext: &str) -> bool {
        self.extensions.contains(&ext.to_lowercase())
    }
}

fn num_cpus() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}
