use anyhow::{Context, Result};
use clap::Parser;
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::{self, Write};
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing_subscriber::EnvFilter;

use rgrid::app::{run as run_app, App};
use rgrid::ask;
use rgrid::claude::ClaudeClient;
use rgrid::cli::{Cli, Command};
use rgrid::data::cache::CacheDir;
use rgrid::data::model::{default_countries, Dataset};
use rgrid::data::opsd::OpsdSource;

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();
    let cli = Cli::parse();
    let cache = match cli.cache_dir.clone() {
        Some(p) => CacheDir::at(p)?,
        None => CacheDir::discover()?,
    };

    match cli.command {
        Some(Command::Sync { source, offline }) => sync(&cache, source, offline).await,
        Some(Command::Ask { question, country }) => {
            ask_cmd(&cache, &cli.model, &country, &question).await
        }
        None => tui(&cache, &cli.model).await,
    }
}

fn init_tracing() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("rgrid=info,warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .try_init();
}

async fn sync(cache: &CacheDir, source: Option<String>, offline: bool) -> Result<()> {
    let url = source.unwrap_or_else(|| OpsdSource::DEFAULT_URL.into());
    let opsd = OpsdSource::from_url(url.clone());
    let dataset = if offline {
        let raw = cache.raw_path("opsd_60min_singleindex.csv");
        anyhow::ensure!(
            raw.exists(),
            "no cached CSV at {}; run without --offline first",
            raw.display()
        );
        rgrid::data::opsd::parse_singleindex(&raw, &url)?
    } else {
        opsd.fetch(cache).await?
    };
    cache.save_dataset(&dataset)?;
    let countries: Vec<&String> = dataset.series.keys().collect();
    let total_days: usize = dataset.series.values().map(Vec::len).sum();
    println!(
        "synced {} country series, {} day-rows total → {}",
        countries.len(),
        total_days,
        cache.dataset_path().display()
    );
    Ok(())
}

async fn ask_cmd(cache: &CacheDir, model: &str, country: &str, question: &str) -> Result<()> {
    let dataset = load_or_empty(cache);
    let client = ClaudeClient::from_env(model)?;
    ask::run(client, Arc::new(dataset), country, question).await
}

async fn tui(cache: &CacheDir, model: &str) -> Result<()> {
    let dataset = Arc::new(load_or_empty(cache));
    let claude = ClaudeClient::from_env(model).ok();
    let (tx, rx) = mpsc::channel(128);

    let app = App::new(default_countries(), dataset, claude, tx);

    enable_raw_mode().context("enable raw mode")?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).context("enter alternate screen")?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("init terminal")?;

    let result = run_app(&mut terminal, app, rx).await;

    disable_raw_mode().ok();
    execute!(io::stdout(), LeaveAlternateScreen).ok();
    io::stdout().flush().ok();

    result
}

fn load_or_empty(cache: &CacheDir) -> Dataset {
    match cache.load_dataset() {
        Ok(Some(ds)) => ds,
        Ok(None) => {
            tracing::warn!("no dataset cached — run `rgrid sync`");
            Dataset {
                source: "<empty — run `rgrid sync`>".into(),
                fetched_at: chrono::Utc::now(),
                series: Default::default(),
            }
        }
        Err(e) => {
            tracing::error!("cache load failed: {e}");
            Dataset::default()
        }
    }
}
