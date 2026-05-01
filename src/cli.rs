use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "rgrid",
    version,
    about = "The European grid in your terminal.",
    long_about = "Three-pane TUI over the European generation mix with a Claude-powered chat \
                  pane that has tool access to the cached data."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    #[arg(
        long,
        env = "RGRID_MODEL",
        default_value = crate::claude::DEFAULT_MODEL,
        global = true
    )]
    pub model: String,

    #[arg(long, global = true, env = "RGRID_CACHE")]
    pub cache_dir: Option<std::path::PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Download the OPSD CSV mirror into the cache and parse it.
    Sync {
        #[arg(long, env = "RGRID_SOURCE_URL")]
        source: Option<String>,
        /// Re-parse from the cached CSV without re-downloading.
        #[arg(long)]
        offline: bool,
    },
    /// Ask Claude a one-shot question and print the answer.
    Ask {
        question: String,
        #[arg(long, default_value = "DE")]
        country: String,
    },
}
