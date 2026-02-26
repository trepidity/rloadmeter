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
