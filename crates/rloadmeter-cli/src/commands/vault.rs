use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Args)]
pub struct VaultArgs {
    #[command(subcommand)]
    pub command: VaultCommand,
}

#[derive(Subcommand)]
pub enum VaultCommand {
    /// Create a new empty vault file
    Create {
        /// Path to the vault file to create
        file: PathBuf,
    },
    /// Add or update a secret in the vault
    Add {
        /// Path to the vault file
        file: PathBuf,
        /// Key name for the secret
        key: String,
        /// Secret value (if omitted, will prompt interactively)
        #[arg(long)]
        value: Option<String>,
    },
    /// Retrieve a secret from the vault
    Get {
        /// Path to the vault file
        file: PathBuf,
        /// Key name to retrieve
        key: String,
    },
    /// List all key names in the vault
    List {
        /// Path to the vault file
        file: PathBuf,
    },
    /// Remove a secret from the vault
    Remove {
        /// Path to the vault file
        file: PathBuf,
        /// Key name to remove
        key: String,
    },
}

impl VaultArgs {
    pub fn execute(&self) -> anyhow::Result<()> {
        match &self.command {
            VaultCommand::Create { file } => {
                let password = prompt_new_password()?;
                rloadmeter_core::vault::Vault::create(file, &password)?;
                println!("Vault created: {}", file.display());
                Ok(())
            }
            VaultCommand::Add { file, key, value } => {
                let password = prompt_password("Vault password: ")?;
                let mut vault = rloadmeter_core::vault::Vault::load(file, &password)?;

                let value = match value {
                    Some(v) => v.clone(),
                    None => rpassword::prompt_password(format!("Value for '{}': ", key))
                        .map_err(|e| anyhow::anyhow!("Failed to read secret value: {}", e))?,
                };
                vault.set(key.clone(), value);
                vault.save(file, &password)?;
                println!("Secret '{}' saved", key);
                Ok(())
            }
            VaultCommand::Get { file, key } => {
                let password = prompt_password("Vault password: ")?;
                let vault = rloadmeter_core::vault::Vault::load(file, &password)?;

                match vault.get(key) {
                    Some(value) => println!("{}", value),
                    None => anyhow::bail!("Key '{}' not found in vault", key),
                }
                Ok(())
            }
            VaultCommand::List { file } => {
                let password = prompt_password("Vault password: ")?;
                let vault = rloadmeter_core::vault::Vault::load(file, &password)?;

                let keys = vault.keys();
                if keys.is_empty() {
                    println!("Vault is empty");
                } else {
                    println!("Keys ({}):", keys.len());
                    for key in keys {
                        println!("  - {}", key);
                    }
                }
                Ok(())
            }
            VaultCommand::Remove { file, key } => {
                let password = prompt_password("Vault password: ")?;
                let mut vault = rloadmeter_core::vault::Vault::load(file, &password)?;

                if vault.remove(key) {
                    vault.save(file, &password)?;
                    println!("Secret '{}' removed", key);
                } else {
                    anyhow::bail!("Key '{}' not found in vault", key);
                }
                Ok(())
            }
        }
    }
}

fn prompt_password(prompt: &str) -> anyhow::Result<String> {
    // Check env var first for CI
    if let Ok(pw) = std::env::var("RLOADMETER_VAULT_PASSWORD") {
        return Ok(pw);
    }
    rpassword::prompt_password(prompt)
        .map_err(|e| anyhow::anyhow!("Failed to read password: {}", e))
}

fn prompt_new_password() -> anyhow::Result<String> {
    if let Ok(pw) = std::env::var("RLOADMETER_VAULT_PASSWORD") {
        return Ok(pw);
    }
    let p1 = rpassword::prompt_password("New vault password: ")
        .map_err(|e| anyhow::anyhow!("Failed to read password: {}", e))?;
    let p2 = rpassword::prompt_password("Confirm password: ")
        .map_err(|e| anyhow::anyhow!("Failed to read password: {}", e))?;
    if p1 != p2 {
        anyhow::bail!("Passwords do not match");
    }
    Ok(p1)
}
