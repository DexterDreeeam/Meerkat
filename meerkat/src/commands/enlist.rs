use anyhow::{bail, Result};
use std::path::PathBuf;
use meerkat_core::daemon::DaemonPaths;
use super::start::{meerkat_root, send_ipc_command};

pub fn run(path: PathBuf) -> Result<()> {
    let root  = meerkat_root();
    let paths = DaemonPaths::new(&root);

    let port = match paths.read_port() {
        Some(p) => p,
        None    => bail!("Daemon is not running. Start it first with: meerkat start"),
    };

    let abs_path = path.canonicalize()
        .unwrap_or_else(|_| path.clone())
        .to_string_lossy()
        .to_string();

    let req = serde_json::json!({
        "id":  2u64,
        "cmd": { "type": "enlist", "path": abs_path }
    });

    let resp = send_ipc_command(port, &req.to_string())?;
    println!("{}", resp);
    Ok(())
}
