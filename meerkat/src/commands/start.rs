use anyhow::{bail, Result};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use meerkat_core::config::MeerkatConfig;
use meerkat_core::daemon::{is_daemon_running, DaemonPaths};

pub fn run(restart: bool) -> Result<()> {
    let root  = meerkat_root();
    let paths = DaemonPaths::new(&root);

    if is_daemon_running(&paths) {
        if !restart {
            let pid = paths.read_pid().unwrap_or(0);
            println!("Daemon already running (PID {})", pid);
            return Ok(());
        }
        println!("Stopping existing daemon...");
        stop_daemon(&paths)?;
        std::thread::sleep(Duration::from_millis(500));
    }

    // Ensure config exists
    let cfg_path = root.join("config.toml");
    if !cfg_path.exists() {
        let cfg = MeerkatConfig::default();
        cfg.save(&cfg_path)?;
    }

    // Spawn daemon as detached subprocess
    let exe = std::env::current_exe()?;
    let child = std::process::Command::new(&exe)
        .arg("--daemon")
        .spawn()?;

    let pid = child.id();
    paths.write_pid(pid)?;
    println!("Daemon started (PID {})", pid);

    // Wait for daemon to write port file (up to 5s)
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if paths.read_port().is_some() {
            println!("Daemon ready on port {}", paths.read_port().unwrap());
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("Daemon did not become ready within 5 seconds")
}

fn stop_daemon(paths: &DaemonPaths) -> Result<()> {
    if let Some(port) = paths.read_port() {
        let _ = send_ipc_command(port, "stop");
    }
    Ok(())
}

pub(crate) fn send_ipc_command(port: u16, cmd_json: &str) -> Result<String> {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;

    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    writeln!(stream, "{}", cmd_json)?;
    let mut reader = BufReader::new(stream);
    let mut line   = String::new();
    reader.read_line(&mut line)?;
    Ok(line.trim().to_string())
}

pub(crate) fn meerkat_root() -> PathBuf {
    dirs_next::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".meerkat")
}
