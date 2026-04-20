use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Returns the full 64-char lowercase hex SHA256 of the canonical path string.
/// If canonicalization fails, falls back to lexical normalization.
pub fn path_hash(path: &Path) -> String {
    let resolved = canonicalize_or_normalize(path);
    let input = resolved.to_string_lossy();
    let digest = Sha256::digest(input.as_bytes());
    format!("{:x}", digest)
}

fn canonicalize_or_normalize(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| {
        // Lexical normalization: resolve . and .. without hitting the filesystem
        let mut normalized = PathBuf::new();
        for component in path.components() {
            use std::path::Component;
            match component {
                Component::CurDir => {}
                Component::ParentDir => { normalized.pop(); }
                c => normalized.push(c),
            }
        }
        normalized
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_64_chars() {
        let h = path_hash(Path::new("/some/test/path"));
        assert_eq!(h.len(), 64);
    }

    #[test]
    fn same_path_same_hash() {
        let p = Path::new("/some/test/path");
        assert_eq!(path_hash(p), path_hash(p));
    }

    #[test]
    fn different_paths_different_hashes() {
        let h1 = path_hash(Path::new("/path/a"));
        let h2 = path_hash(Path::new("/path/b"));
        assert_ne!(h1, h2);
    }

    #[test]
    fn hash_only_lowercase_hex() {
        let h = path_hash(Path::new("/any/path"));
        assert!(h.chars().all(|c| c.is_ascii_hexdigit() && !c.is_uppercase()));
    }
}
