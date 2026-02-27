use std::path::PathBuf;

use clap::Args;

#[derive(Args)]
pub struct RunArgs {
    /// Path to the TOML configuration file
    pub config: PathBuf,
    /// Vault password (overrides RLOADMETER_VAULT_PASSWORD env var)
    #[arg(long)]
    pub vault_password: Option<String>,
    /// Keep the TUI open after the test finishes (press 'q' to quit)
    #[arg(long)]
    pub quit_manually: bool,
    /// Write log output to a file instead of stderr (avoids TUI conflicts)
    #[arg(long)]
    pub log_file: Option<PathBuf>,
}

impl RunArgs {
    pub async fn execute(&self) -> anyhow::Result<()> {
        rloadmeter_core::runner::run_from_config(
            &self.config,
            self.vault_password.as_deref(),
            self.quit_manually,
        )
        .await
    }
}
