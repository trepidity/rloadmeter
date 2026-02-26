use std::sync::Arc;

use async_trait::async_trait;
use ldap3::{Ldap, LdapConnAsync, LdapConnSettings, Scope, SearchEntry};
use rlt::IterInfo;
use tokio::sync::RwLock;
use tokio::time::Instant;

use super::{AdapterResult, LdapEntry, LdapResponseData, ProtocolAdapter, ResponseData};
use crate::auth::AuthContext;
use crate::config::schema::{LdapConfig, LdapOperation, LdapScope};

/// LDAP/LDAPS protocol adapter using ldap3.
#[derive(Clone)]
pub struct LdapAdapter {
    config: LdapConfig,
    capture_response: bool,
    auth_context: Arc<RwLock<AuthContext>>,
}

impl LdapAdapter {
    pub fn new(
        config: LdapConfig,
        capture_response: bool,
        auth_context: Arc<RwLock<AuthContext>>,
    ) -> Self {
        Self {
            config,
            capture_response,
            auth_context,
        }
    }
}

pub struct LdapWorkerState {
    pub ldap: Ldap,
}

#[async_trait]
impl ProtocolAdapter for LdapAdapter {
    type WorkerState = LdapWorkerState;

    fn protocol_name(&self) -> &str {
        "ldap"
    }

    fn capture_response_data(&self) -> bool {
        self.capture_response
    }

    async fn setup_worker(&self, _worker_id: u32) -> anyhow::Result<Self::WorkerState> {
        let mut settings = LdapConnSettings::new();

        // TLS settings
        if let Some(ref tls) = self.config.tls {
            if !tls.verify_certificates {
                settings = settings.set_no_tls_verify(true);
            }
        }

        let (conn, mut ldap) = LdapConnAsync::with_settings(settings, &self.config.url)
            .await
            .map_err(|e| {
                anyhow::anyhow!("LDAP connection failed to '{}': {}", self.config.url, e)
            })?;

        // Drive the connection in the background
        ldap3::drive!(conn);

        // Bind using auth context credentials
        let auth = self.auth_context.read().await;
        if let (Some(ref dn), Some(ref pw)) = (&auth.bind_dn, &auth.bind_password) {
            ldap.simple_bind(dn, pw)
                .await
                .map_err(|e| anyhow::anyhow!("LDAP bind failed: {}", e))?
                .success()
                .map_err(|e| anyhow::anyhow!("LDAP bind rejected: {}", e))?;
        }

        Ok(LdapWorkerState { ldap })
    }

    async fn execute(
        &self,
        state: &mut Self::WorkerState,
        _info: &IterInfo,
    ) -> anyhow::Result<AdapterResult> {
        let start = Instant::now();

        match self.config.operation {
            LdapOperation::Search => self.execute_search(state, start).await,
            LdapOperation::Bind => self.execute_bind(state, start).await,
            LdapOperation::Compare => {
                anyhow::bail!("LDAP compare operation not yet implemented")
            }
        }
    }

    async fn teardown_worker(&self, mut state: Self::WorkerState) -> anyhow::Result<()> {
        let _ = state.ldap.unbind().await;
        Ok(())
    }
}

impl LdapAdapter {
    async fn execute_search(
        &self,
        state: &mut LdapWorkerState,
        start: Instant,
    ) -> anyhow::Result<AdapterResult> {
        let base_dn = self.config.base_dn.as_deref().unwrap_or("");
        let filter = self.config.filter.as_deref().unwrap_or("(objectClass=*)");
        let scope = match self.config.scope {
            LdapScope::Base => Scope::Base,
            LdapScope::One => Scope::OneLevel,
            LdapScope::Subtree => Scope::Subtree,
        };
        let attrs: Vec<&str> = self.config.attributes.iter().map(|s| s.as_str()).collect();

        let (results, _res) = state
            .ldap
            .search(base_dn, scope, filter, attrs)
            .await
            .map_err(|e| anyhow::anyhow!("LDAP search failed: {}", e))?
            .success()
            .map_err(|e| anyhow::anyhow!("LDAP search error: {}", e))?;

        let duration = start.elapsed();

        let response_data = if self.capture_response {
            let entries: Vec<LdapEntry> = results
                .iter()
                .map(|entry| {
                    let se = SearchEntry::construct(entry.clone());
                    LdapEntry {
                        dn: se.dn,
                        attributes: se.attrs.into_iter().collect(),
                    }
                })
                .collect();
            let items = entries.len();
            Some((
                ResponseData::Ldap(LdapResponseData {
                    entries,
                    result_code: 0,
                    duration,
                }),
                items as u64,
            ))
        } else {
            None
        };

        let (resp, items) = match response_data {
            Some((data, count)) => (Some(data), count),
            None => (None, results.len() as u64),
        };

        Ok(AdapterResult {
            duration,
            bytes: 0, // LDAP doesn't have a simple byte count
            items,
            response_data: resp,
        })
    }

    async fn execute_bind(
        &self,
        state: &mut LdapWorkerState,
        start: Instant,
    ) -> anyhow::Result<AdapterResult> {
        let auth = self.auth_context.read().await;
        let dn = auth.bind_dn.as_deref().unwrap_or("");
        let pw = auth.bind_password.as_deref().unwrap_or("");

        let result = state
            .ldap
            .simple_bind(dn, pw)
            .await
            .map_err(|e| anyhow::anyhow!("LDAP bind failed: {}", e))?;

        let duration = start.elapsed();
        let result_code = result.rc;

        let response_data = if self.capture_response {
            Some(ResponseData::Ldap(LdapResponseData {
                entries: vec![],
                result_code,
                duration,
            }))
        } else {
            None
        };

        Ok(AdapterResult {
            duration,
            bytes: 0,
            items: 1,
            response_data,
        })
    }
}
