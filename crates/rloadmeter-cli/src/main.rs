mod commands;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "rloadmeter")]
#[command(about = "High-performance, configuration-driven load testing tool")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run a load test from a TOML configuration file
    Run(commands::run::RunArgs),
    /// Validate a TOML configuration file without running the test
    Validate(commands::validate::ValidateArgs),
    /// Manage the encrypted credential vault
    Vault(commands::vault::VaultArgs),
    /// Analyze trend data and detect regressions
    Report(commands::report::ReportArgs),
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    // Extract log file path if this is a Run command
    let log_file = match &cli.command {
        Commands::Run(args) => args.log_file.as_ref(),
        _ => None,
    };

    init_tracing(log_file)?;

    match cli.command {
        Commands::Run(args) => args.execute().await,
        Commands::Validate(args) => args.execute(),
        Commands::Vault(args) => args.execute(),
        Commands::Report(args) => args.execute(),
    }
}

fn init_tracing(log_file: Option<&PathBuf>) -> anyhow::Result<()> {
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    if let Some(path) = log_file {
        let file = std::fs::File::create(path).map_err(|e| {
            anyhow::anyhow!("Failed to create log file '{}': {}", path.display(), e)
        })?;
        tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .with_target(false)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .init();
        eprintln!("Logging to {}", path.display());
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .with_target(false)
            .init();
    }

    Ok(())
}
