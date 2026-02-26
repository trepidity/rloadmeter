use crate::config::schema::{AuthConfig, RootConfig, TestConfig};
use crate::vault::store::{resolve_vault_ref, Vault};

/// Resolve all `@vault:key` references in a config tree.
pub fn resolve_vault_refs(config: &mut RootConfig, vault: Option<&Vault>) -> anyhow::Result<()> {
    for test in &mut config.tests {
        resolve_test_refs(test, vault)?;
    }
    Ok(())
}

fn resolve_test_refs(test: &mut TestConfig, vault: Option<&Vault>) -> anyhow::Result<()> {
    if let Some(ref mut auth) = test.auth {
        match auth {
            AuthConfig::Basic {
                ref mut username,
                ref mut password,
            } => {
                *username = resolve_vault_ref(username, vault)?;
                *password = resolve_vault_ref(password, vault)?;
            }
            AuthConfig::Bearer { ref mut token } => {
                *token = resolve_vault_ref(token, vault)?;
            }
            AuthConfig::Oidc {
                ref mut client_secret,
                ref mut password,
                ..
            } => {
                *client_secret = resolve_vault_ref(client_secret, vault)?;
                if let Some(ref mut pw) = password {
                    *pw = resolve_vault_ref(pw, vault)?;
                }
            }
            AuthConfig::Saml {
                ref mut password, ..
            } => {
                *password = resolve_vault_ref(password, vault)?;
            }
        }
    }
    Ok(())
}
