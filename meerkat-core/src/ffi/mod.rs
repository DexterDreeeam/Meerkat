//! C-compatible FFI exports for loading meerkat-core as a DLL from
//! non-Rust hosts (e.g. future GUI written in C# or Python).

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

/// Opaque handle returned to C callers.
pub struct MeerkatHandle {
    _storage: std::sync::Arc<crate::storage::StorageManager>,
    _config:  std::sync::Arc<crate::config::MeerkatConfig>,
}

/// # Safety
/// `config_path` must be a valid null-terminated UTF-8 string or null.
#[no_mangle]
pub unsafe extern "C" fn meerkat_create(config_path: *const c_char) -> *mut MeerkatHandle {
    let root = meerkat_root();
    let cfg_path = root.join("config.toml");

    let config = if !config_path.is_null() {
        let s = unsafe { CStr::from_ptr(config_path) }.to_string_lossy();
        crate::config::MeerkatConfig::load_or_default(std::path::Path::new(s.as_ref()))
    } else {
        crate::config::MeerkatConfig::load_or_default(&cfg_path)
    };

    let storage = match crate::storage::StorageManager::open(&root) {
        Ok(s)  => std::sync::Arc::new(s),
        Err(_) => return ptr::null_mut(),
    };

    Box::into_raw(Box::new(MeerkatHandle {
        _storage: storage,
        _config:  std::sync::Arc::new(config),
    }))
}

/// # Safety
/// `handle` must be a valid pointer previously returned by `meerkat_create`, or null.
#[no_mangle]
pub unsafe extern "C" fn meerkat_destroy(handle: *mut MeerkatHandle) {
    if !handle.is_null() {
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// Returns a JSON string with daemon status. Caller must free with `meerkat_free_string`.
/// # Safety
/// `handle` must be valid.
#[no_mangle]
pub unsafe extern "C" fn meerkat_status(_handle: *const MeerkatHandle) -> *mut c_char {
    if _handle.is_null() { return ptr::null_mut(); }
    let json = r#"{"status":"ok"}"#;
    CString::new(json).map(|s| s.into_raw()).unwrap_or(ptr::null_mut())
}

/// # Safety
/// `ptr` must be a string previously returned by a meerkat_* function.
#[no_mangle]
pub unsafe extern "C" fn meerkat_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(unsafe { CString::from_raw(ptr) });
    }
}

fn meerkat_root() -> std::path::PathBuf {
    dirs_next::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(".meerkat")
}
