use std::sync::Arc;

use async_trait::async_trait;
use reqwest::{Client, Method};
use rlt::IterInfo;
use tokio::sync::RwLock;
use tokio::time::Instant;

use super::{AdapterResult, HttpResponseData, ProtocolAdapter, ResponseData};
use crate::auth::AuthContext;
use crate::config::schema::{parse_duration_string, HttpConfig};
use crate::hooks::per_iter;

/// HTTP(S) protocol adapter using reqwest.
#[derive(Clone)]
pub struct HttpAdapter {
    config: HttpConfig,
    capture_response: bool,
    auth_context: Arc<RwLock<AuthContext>>,
}

impl HttpAdapter {
    pub fn new(
        config: HttpConfig,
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

pub struct HttpWorkerState {
    pub client: Client,
    pub method: Method,
    pub worker_id: u32,
}

#[async_trait]
impl ProtocolAdapter for HttpAdapter {
    type WorkerState = HttpWorkerState;

    fn protocol_name(&self) -> &str {
        "http"
    }

    fn capture_response_data(&self) -> bool {
        self.capture_response
    }

    async fn setup_worker(&self, worker_id: u32) -> anyhow::Result<Self::WorkerState> {
        let timeout =
            parse_duration_string(&self.config.timeout).map_err(|e| anyhow::anyhow!(e))?;

        let redirect_policy = if self.config.follow_redirects {
            reqwest::redirect::Policy::limited(self.config.max_redirects as usize)
        } else {
            reqwest::redirect::Policy::none()
        };

        let mut builder = Client::builder().timeout(timeout).redirect(redirect_policy);

        // Apply TLS configuration
        if let Some(ref tls) = self.config.tls {
            if !tls.verify_certificates {
                builder = builder.danger_accept_invalid_certs(true);
            }
            if let Some(ref ca) = tls.ca_cert {
                let cert_pem = tokio::fs::read(ca).await?;
                let cert = reqwest::Certificate::from_pem(&cert_pem)?;
                builder = builder.add_root_certificate(cert);
            }
            if let (Some(ref cert_path), Some(ref key_path)) = (&tls.client_cert, &tls.client_key) {
                let cert_pem = tokio::fs::read(cert_path).await?;
                let key_pem = tokio::fs::read(key_path).await?;
                let mut combined = cert_pem;
                combined.extend_from_slice(&key_pem);
                let identity = reqwest::Identity::from_pem(&combined)?;
                builder = builder.identity(identity);
            }
        }

        let client = builder.build()?;
        let method: Method =
            self.config.method.parse().map_err(|e| {
                anyhow::anyhow!("Invalid HTTP method '{}': {}", self.config.method, e)
            })?;

        Ok(HttpWorkerState {
            client,
            method,
            worker_id,
        })
    }

    async fn execute(
        &self,
        state: &mut Self::WorkerState,
        info: &IterInfo,
    ) -> anyhow::Result<AdapterResult> {
        // Apply per-iteration template substitution to URL, headers, and body
        let (url, headers, body) = per_iter::substitute_http(
            &self.config.url,
            &self.config.headers,
            self.config.body.as_deref(),
            state.worker_id,
            info,
        );

        let mut req = state.client.request(state.method.clone(), &url);

        // Apply substituted headers
        for (k, v) in &headers {
            req = req.header(k.as_str(), v.as_str());
        }

        // Apply auth headers (read lock, minimal contention)
        {
            let auth = self.auth_context.read().await;
            for (k, v) in &auth.headers {
                req = req.header(k.as_str(), v.as_str());
            }
            // Apply cookies from auth (SAML cookie replay)
            for (name, value) in &auth.cookies {
                req = req.header("Cookie", format!("{}={}", name, value));
            }
        }

        // Apply body (already template-substituted)
        if let Some(ref body) = body {
            req = req.body(body.clone());
        }

        let start = Instant::now();
        let resp = req.send().await?;
        let status_code = resp.status().as_u16();
        let duration = start.elapsed();

        // Capture headers before consuming body
        let headers: Vec<(String, String)> = if self.capture_response {
            resp.headers()
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_lowercase(),
                        v.to_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };

        let body_bytes = resp.bytes().await?;
        let bytes = body_bytes.len() as u64;

        let response_data = if self.capture_response {
            Some(ResponseData::Http(HttpResponseData {
                status_code,
                headers,
                body: body_bytes.to_vec(),
                duration,
            }))
        } else {
            None
        };

        Ok(AdapterResult {
            duration,
            bytes,
            items: 1,
            response_data,
        })
    }
}
