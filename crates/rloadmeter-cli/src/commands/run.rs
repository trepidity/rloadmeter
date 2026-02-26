use std::path::PathBuf;

use clap::Args;

#[derive(Args)]
pub struct RunArgs {
    /// Path to the TOML configuration file
    pub config: PathBuf,
    /// Vault password (overrides RLOADMETER_VAULT_PASSWORD env var)
    #[arg(long)]
    pub vault_password: Option<String>,
}

impl RunArgs {
    pub async fn execute(&self) -> anyhow::Result<()> {
        rloadmeter_core::runner::run_from_config(&self.config, self.vault_password.as_deref()).await
    }
}
