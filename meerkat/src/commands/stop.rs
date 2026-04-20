use anyhow::{bail, Result};
use meerkat_core::daemon::DaemonPaths;
use super::start::{meerkat_root, send_ipc_command};

pub fn run() -> Result<()> {
    let root  = meerkat_root();
    let paths = DaemonPaths::new(&root);

    let port = match paths.read_port() {
        Some(p) => p,
        None    => bail!("No daemon appears to be running (no port file found)"),
    };

    let id = 1u64;
    let req = serde_json::json!({ "id": id, "cmd": { "type": "stop" } });
    let _   = send_ipc_command(port, &req.to_string());
    println!("Stop signal sent to daemon");
    Ok(())
}
