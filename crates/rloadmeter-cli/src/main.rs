mod commands;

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
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Run(args) => args.execute().await,
        Commands::Validate(args) => args.execute(),
        Commands::Vault(args) => args.execute(),
        Commands::Report(args) => args.execute(),
    }
}
