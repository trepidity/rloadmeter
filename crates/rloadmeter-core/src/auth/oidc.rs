use std::time::Duration;

use async_trait::async_trait;
use oauth2::basic::BasicClient;
use oauth2::{
    ClientId, ClientSecret, ResourceOwnerPassword, ResourceOwnerUsername, Scope, TokenResponse,
    TokenUrl,
};

use crate::config::schema::OidcFlow;

use super::{AuthContext, AuthProvider};

pub struct OidcAuthProvider {
    config: OidcConfig,
    refresh_buffer: Duration,
}

/// Grouped config to avoid too_many_arguments.
pub struct OidcConfig {
    pub token_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub scopes: Vec<String>,
    pub flow: OidcFlow,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl OidcAuthProvider {
    pub fn new(config: OidcConfig, refresh_buffer: Duration) -> Self {
        Self {
            config,
            refresh_buffer,
        }
    }

    async fn fetch_token(&self) -> anyhow::Result<(String, Option<Duration>)> {
        let cfg = &self.config;
        let token_url = TokenUrl::new(cfg.token_url.clone())
            .map_err(|e| anyhow::anyhow!("Invalid token URL: {}", e))?;

        let client = BasicClient::new(ClientId::new(cfg.client_id.clone()))
            .set_client_secret(ClientSecret::new(cfg.client_secret.clone()))
            .set_token_uri(token_url);

        let http_client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| anyhow::anyhow!("Failed to build HTTP client: {}", e))?;

        match cfg.flow {
            OidcFlow::ClientCredentials => {
                let mut req = client.exchange_client_credentials();
                for scope in &cfg.scopes {
                    req = req.add_scope(Scope::new(scope.clone()));
                }
                let token_result = req
                    .request_async(&http_client)
                    .await
                    .map_err(|e| anyhow::anyhow!("OIDC client_credentials grant failed: {}", e))?;

                let access_token = token_result.access_token().secret().clone();
                let expires_in = token_result.expires_in();
                Ok((access_token, expires_in))
            }
            OidcFlow::ResourceOwner => {
                let username = cfg
                    .username
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("OIDC resource_owner flow requires username"))?;
                let password = cfg
                    .password
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("OIDC resource_owner flow requires password"))?;

                let ro_username = ResourceOwnerUsername::new(username.clone());
                let ro_password = ResourceOwnerPassword::new(password.clone());
                let mut req = client.exchange_password(&ro_username, &ro_password);
                for scope in &cfg.scopes {
                    req = req.add_scope(Scope::new(scope.clone()));
                }
                let token_result = req
                    .request_async(&http_client)
                    .await
                    .map_err(|e| anyhow::anyhow!("OIDC resource_owner grant failed: {}", e))?;

                let access_token = token_result.access_token().secret().clone();
                let expires_in = token_result.expires_in();
                Ok((access_token, expires_in))
            }
        }
    }
}

#[async_trait]
impl AuthProvider for OidcAuthProvider {
    fn auth_type(&self) -> &str {
        "oidc"
    }

    async fn authenticate(&self) -> anyhow::Result<AuthContext> {
        let (token, _expires_in) = self.fetch_token().await?;
        let mut headers = std::collections::HashMap::new();
        headers.insert("Authorization".to_string(), format!("Bearer {}", token));

        Ok(AuthContext {
            headers,
            bearer_token: Some(token),
            ..Default::default()
        })
    }

    async fn refresh(&self, _current: &AuthContext) -> anyhow::Result<AuthContext> {
        self.authenticate().await
    }

    fn needs_refresh(&self) -> bool {
        true
    }

    fn refresh_interval(&self) -> Duration {
        self.refresh_buffer
    }
}
