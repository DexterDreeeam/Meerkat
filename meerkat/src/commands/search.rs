use anyhow::{bail, Result};
use meerkat_core::daemon::DaemonPaths;
use super::start::{meerkat_root, send_ipc_command};

pub fn run(query: String, limit: usize, json_output: bool) -> Result<()> {
    let root  = meerkat_root();
    let paths = DaemonPaths::new(&root);

    let port = match paths.read_port() {
        Some(p) => p,
        None    => bail!("Daemon is not running. Start it first with: meerkat start"),
    };

    let req = serde_json::json!({
        "id":  3u64,
        "cmd": { "type": "search", "query": query, "limit": limit }
    });

    let resp_str = send_ipc_command(port, &req.to_string())?;

    if json_output {
        println!("{}", resp_str);
        return Ok(());
    }

    // Pretty-print results
    let resp: serde_json::Value = serde_json::from_str(&resp_str)?;
    if let Some(results) = resp["result"]["Ok"]["results"].as_array() {
        if results.is_empty() {
            println!("No results found for: {}", query);
        } else {
            println!("Found {} result(s):\n", results.len());
            for r in results {
                let path    = r["path"].as_str().unwrap_or("?");
                let line    = r["line"].as_u64().unwrap_or(0);
                let snippet = r["snippet"].as_str().unwrap_or("");
                println!("{}:{}", path, line);
                println!("  {}", snippet);
                println!();
            }
        }
    } else if let Some(err) = resp["result"]["Err"].as_str() {
        bail!("Search error: {}", err);
    }

    Ok(())
}
