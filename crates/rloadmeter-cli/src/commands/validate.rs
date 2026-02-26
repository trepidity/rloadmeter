use std::path::PathBuf;

use clap::Args;

#[derive(Args)]
pub struct ValidateArgs {
    /// Path to the TOML configuration file
    pub config: PathBuf,
}

impl ValidateArgs {
    pub fn execute(&self) -> anyhow::Result<()> {
        rloadmeter_core::runner::validate_config(&self.config)
    }
}
