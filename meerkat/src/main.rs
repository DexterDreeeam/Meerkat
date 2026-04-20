mod commands;

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "meerkat", version, about = "File system monitor and content search")]
struct Cli {
    /// Run as daemon (internal use — spawned by `meerkat start`)
    #[arg(long, hide = true)]
    daemon: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Launch the monitoring daemon (or restart if already running)
    Start {
        #[arg(long, help = "Restart daemon if already running")]
        restart: bool,
    },
    /// Stop the running daemon
    Stop,
    /// Add a directory to monitor
    Enlist {
        /// Path to the directory to monitor
        path: PathBuf,
    },
    /// Search content across all monitored directories
    Search {
        /// Search query (substring or phrase)
        query: String,
        /// Maximum number of results
        #[arg(short, long, default_value = "50")]
        limit: usize,
        /// Output raw JSON
        #[arg(long)]
        json: bool,
    },
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let cli = Cli::parse();

    if cli.daemon {
        return run_daemon();
    }

    match cli.command {
        Some(Commands::Start { restart }) => commands::start::run(restart),
        Some(Commands::Stop)              => commands::stop::run(),
        Some(Commands::Enlist { path })   => commands::enlist::run(path),
        Some(Commands::Search { query, limit, json }) => commands::search::run(query, limit, json),
        None => {
            println!("Use `meerkat --help` for usage.");
            Ok(())
        }
    }
}

fn run_daemon() -> anyhow::Result<()> {
    use meerkat_core::config::MeerkatConfig;
    use meerkat_core::daemon::{run_ipc_server, DaemonPaths};
    use meerkat_core::storage::StorageManager;
    use std::sync::Arc;

    let root   = commands::start::meerkat_root();
    let paths  = Arc::new(DaemonPaths::new(&root));
    let config = Arc::new(MeerkatConfig::load_or_default(&root.join("config.toml")));
    let storage = Arc::new(StorageManager::open(&root)?);

    // Restore previously enlisted directories
    let _ = storage.restore_from_global();

    // Write PID
    paths.write_pid(std::process::id())?;
    log::info!("Daemon running (PID {})", std::process::id());

    run_ipc_server(storage, config, paths)
}
