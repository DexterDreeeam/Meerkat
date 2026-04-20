pub mod ipc;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ipc::{IpcCommand, IpcRequest, IpcResponse};
use crate::config::MeerkatConfig;
use crate::storage::StorageManager;

pub struct DaemonPaths {
    pub root:      PathBuf,
    pub pid_file:  PathBuf,
    pub port_file: PathBuf,
}

impl DaemonPaths {
    pub fn new(root: &Path) -> Self {
        Self {
            root:      root.to_path_buf(),
            pid_file:  root.join("daemon.pid"),
            port_file: root.join("daemon.port"),
        }
    }

    pub fn read_pid(&self) -> Option<u32> {
        std::fs::read_to_string(&self.pid_file)
            .ok()
            .and_then(|s| s.trim().parse().ok())
    }

    pub fn read_port(&self) -> Option<u16> {
        std::fs::read_to_string(&self.port_file)
            .ok()
            .and_then(|s| s.trim().parse().ok())
    }

    pub fn write_pid(&self, pid: u32) -> std::io::Result<()> {
        std::fs::write(&self.pid_file, pid.to_string())
    }

    pub fn write_port(&self, port: u16) -> std::io::Result<()> {
        std::fs::write(&self.port_file, port.to_string())
    }

    pub fn cleanup(&self) {
        let _ = std::fs::remove_file(&self.pid_file);
        let _ = std::fs::remove_file(&self.port_file);
    }
}

pub fn is_daemon_running(paths: &DaemonPaths) -> bool {
    if let Some(pid) = paths.read_pid() {
        is_pid_alive(pid)
    } else {
        false
    }
}

fn is_pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        unsafe { libc::kill(pid as i32, 0) == 0 }
    }
    #[cfg(windows)]
    {
        unsafe {
            let handle = windows_sys::Win32::System::Threading::OpenProcess(
                windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            );
            if handle == 0 { return false; }
            let mut exit_code: u32 = 0;
            let alive = windows_sys::Win32::System::Threading::GetExitCodeProcess(handle, &mut exit_code) != 0
                && exit_code == 259; // STILL_ACTIVE
            windows_sys::Win32::Foundation::CloseHandle(handle);
            alive
        }
    }
}

/// Run the daemon's IPC server loop. Blocks until Stop is received.
pub fn run_ipc_server(
    storage: Arc<StorageManager>,
    config:  Arc<MeerkatConfig>,
    paths:   Arc<DaemonPaths>,
) -> anyhow::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", config.ipc_port))?;
    let actual_port = listener.local_addr()?.port();
    paths.write_port(actual_port)?;
    log::info!("IPC server listening on 127.0.0.1:{}", actual_port);

    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let storage = Arc::clone(&storage);
                let paths   = Arc::clone(&paths);
                std::thread::spawn(move || handle_client(s, storage, paths));
            }
            Err(e) => log::warn!("IPC accept error: {}", e),
        }
    }
    Ok(())
}

fn handle_client(
    stream:  TcpStream,
    storage: Arc<StorageManager>,
    paths:   Arc<DaemonPaths>,
) {
    let mut writer = stream.try_clone().expect("clone stream");
    let reader = BufReader::new(stream);
    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let req: IpcRequest = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let _ = writeln!(writer, "{}", serde_json::to_string(
                    &IpcResponse::err(0, format!("parse error: {}", e))
                ).unwrap());
                continue;
            }
        };

        let resp = dispatch(req.id, req.cmd, &storage, &paths);
        let _ = writeln!(writer, "{}", serde_json::to_string(&resp).unwrap());
    }
}

fn dispatch(
    id:      u64,
    cmd:     IpcCommand,
    storage: &StorageManager,
    paths:   &DaemonPaths,
) -> IpcResponse {
    match cmd {
        IpcCommand::Ping => IpcResponse::ok(id, serde_json::json!("pong")),

        IpcCommand::Stop => {
            paths.cleanup();
            std::process::exit(0);
        }

        IpcCommand::Enlist { path } => {
            let p = PathBuf::from(&path);
            match storage.get_or_open_dir(&p) {
                Ok(_)  => IpcResponse::ok(id, serde_json::json!({ "enlisted": path })),
                Err(e) => IpcResponse::err(id, e.to_string()),
            }
        }

        IpcCommand::Status => {
            let dirs: Vec<_> = storage.list_dirs().iter().map(|d| {
                serde_json::json!({
                    "path":  d.root_path.to_string_lossy(),
                    "sha256": d.sha256,
                })
            }).collect();
            IpcResponse::ok(id, serde_json::json!({ "dirs": dirs }))
        }

        IpcCommand::Search { query, limit } => {
            let mut all_results = Vec::new();
            for dir_info in storage.list_dirs() {
                if let Some(ds) = storage.get_by_hash(&dir_info.sha256) {
                    match ds.search(&query, limit) {
                        Ok(rows) => {
                            for row in rows {
                                if let Some(rec) = ds.meta().get_by_rel_path(&row.file_id.to_string()).ok().flatten() {
                                    all_results.push(serde_json::json!({
                                        "path":    dir_info.root_path.join(&rec.rel_path).to_string_lossy(),
                                        "line":    row.line_start,
                                        "snippet": row.snippet,
                                        "score":   row.rank,
                                    }));
                                }
                            }
                        }
                        Err(e) => log::warn!("Search error in {}: {}", dir_info.sha256, e),
                    }
                }
            }
            IpcResponse::ok(id, serde_json::json!({ "results": all_results }))
        }
    }
}
