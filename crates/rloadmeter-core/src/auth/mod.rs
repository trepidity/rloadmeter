pub mod basic;
pub mod bearer;
pub mod oidc;
pub mod saml;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::RwLock;

use crate::config::schema::{parse_duration_string, AuthConfig};

/// Shared authentication context. Read by all workers, written by auth refresh tasks.
#[derive(Clone, Debug, Default)]
pub struct AuthContext {
    pub headers: HashMap<String, String>,
    pub bind_dn: Option<String>,
    pub bind_password: Option<String>,
    pub bearer_token: Option<String>,
    pub cookies: Vec<(String, String)>,
}

/// Trait for authentication providers.
#[async_trait]
pub trait AuthProvider: Send + Sync + 'static {
    fn auth_type(&self) -> &str;
    async fn authenticate(&self) -> anyhow::Result<AuthContext>;
    async fn refresh(&self, current: &AuthContext) -> anyhow::Result<AuthContext> {
        Ok(current.clone())
    }
    fn needs_refresh(&self) -> bool {
        false
    }
    fn refresh_interval(&self) -> Duration {
        Duration::from_secs(300)
    }
}

/// Shared auth state: auth context behind RwLock + optional background refresh handle.
pub struct SharedAuth {
    pub context: Arc<RwLock<AuthContext>>,
    refresh_handle: Option<tokio::task::JoinHandle<()>>,
}

impl SharedAuth {
    /// Build shared auth from config. Authenticates immediately, starts refresh task if needed.
    pub async fn from_config(auth_config: Option<&AuthConfig>) -> anyhow::Result<Self> {
        let auth_config = match auth_config {
            Some(c) => c,
            None => {
                return Ok(Self {
                    context: Arc::new(RwLock::new(AuthContext::default())),
                    refresh_handle: None,
                });
            }
        };

        let provider: Box<dyn AuthProvider> = match auth_config {
            AuthConfig::Basic { username, password } => Box::new(basic::BasicAuthProvider::new(
                username.clone(),
                password.clone(),
            )),
            AuthConfig::Bearer { token } => {
                Box::new(bearer::BearerAuthProvider::new(token.clone()))
            }
            AuthConfig::Oidc {
                token_url,
                client_id,
                client_secret,
                scopes,
                flow,
                username,
                password,
                token_refresh_buffer,
            } => {
                let refresh_buffer =
                    parse_duration_string(token_refresh_buffer).map_err(|e| anyhow::anyhow!(e))?;
                Box::new(oidc::OidcAuthProvider::new(
                    oidc::OidcConfig {
                        token_url: token_url.clone(),
                        client_id: client_id.clone(),
                        client_secret: client_secret.clone(),
                        scopes: scopes.clone(),
                        flow: *flow,
                        username: username.clone(),
                        password: password.clone(),
                    },
                    refresh_buffer,
                ))
            }
            AuthConfig::Saml {
                idp_url,
                username,
                password,
                sp_entity_id,
                relay_state,
            } => Box::new(saml::SamlAuthProvider::new(
                idp_url.clone(),
                username.clone(),
                password.clone(),
                sp_entity_id.clone(),
                relay_state.clone(),
            )),
        };

        // Initial authentication
        let initial_ctx = provider.authenticate().await?;
        let context = Arc::new(RwLock::new(initial_ctx));

        // Start background refresh if provider needs it
        let refresh_handle = if provider.needs_refresh() {
            let ctx = Arc::clone(&context);
            let interval = provider.refresh_interval();
            Some(tokio::spawn(async move {
                let mut timer = tokio::time::interval(interval);
                timer.tick().await; // skip first immediate tick
                loop {
                    timer.tick().await;
                    let current = ctx.read().await.clone();
                    match provider.refresh(&current).await {
                        Ok(new_ctx) => {
                            *ctx.write().await = new_ctx;
                            tracing::debug!("Auth context refreshed");
                        }
                        Err(e) => {
                            tracing::warn!("Auth refresh failed: {}", e);
                        }
                    }
                }
            }))
        } else {
            None
        };

        Ok(Self {
            context,
            refresh_handle,
        })
    }
}

impl Drop for SharedAuth {
    fn drop(&mut self) {
        if let Some(handle) = self.refresh_handle.take() {
            handle.abort();
        }
    }
}
