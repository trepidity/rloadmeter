use std::any::Any;
use std::sync::Arc;

use anyhow::Result;
use futures::future::BoxFuture;
use rlt::{IterInfo, IterReport, Status};

use tokio::sync::RwLock;

use super::http::HttpAdapter;
use super::ldap::LdapAdapter;
use super::ProtocolAdapter;
use crate::assertion::compile::CompiledAssertionSet;
use crate::assertion::stats::AssertionStatsCollector;
use crate::assertion::ResponseData;
use crate::auth::AuthContext;
use crate::config::schema::{AssertionFailureAction, ProtocolType, TestConfig};

/// Type-erased worker state.
pub type ErasedWorkerState = Box<dyn Any + Send>;

type SetupFn = dyn Fn(u32) -> BoxFuture<'static, Result<ErasedWorkerState>> + Send + Sync;
type ExecuteFn = dyn Fn(ErasedWorkerState, IterInfo) -> BoxFuture<'static, Result<(ErasedWorkerState, IterReport)>>
    + Send
    + Sync;
type TeardownFn = dyn Fn(ErasedWorkerState) -> BoxFuture<'static, Result<()>> + Send + Sync;

/// Callbacks that erase the concrete ProtocolAdapter type.
pub struct AdapterCallbacks {
    pub protocol_name: String,
    pub setup_worker: Arc<SetupFn>,
    pub execute: Arc<ExecuteFn>,
    pub teardown: Arc<TeardownFn>,
    pub assertion_stats: Option<Arc<AssertionStatsCollector>>,
}

impl Clone for AdapterCallbacks {
    fn clone(&self) -> Self {
        Self {
            protocol_name: self.protocol_name.clone(),
            setup_worker: Arc::clone(&self.setup_worker),
            execute: Arc::clone(&self.execute),
            teardown: Arc::clone(&self.teardown),
            assertion_stats: self.assertion_stats.clone(),
        }
    }
}

/// Build adapter callbacks from a test config with shared auth context.
pub fn build_adapter_callbacks(
    config: &TestConfig,
    auth_context: Arc<RwLock<AuthContext>>,
) -> Result<AdapterCallbacks> {
    // Compile assertions if any are configured
    let has_assertions = !config.assertions.is_empty();
    let (assertions, stats) = if has_assertions {
        let compiled =
            CompiledAssertionSet::compile(&config.assertions, &config.assertion_options)?;
        let names = compiled.display_names();
        let stats = Arc::new(AssertionStatsCollector::new(names));
        (Some(Arc::new(compiled)), Some(stats))
    } else {
        (None, None)
    };

    let on_failure = config.assertion_options.on_failure;

    match config.protocol {
        ProtocolType::Http => {
            let http_config = config
                .http
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("HTTP test requires [test.http] config block"))?;
            let adapter = HttpAdapter::new(http_config.clone(), has_assertions, auth_context);
            Ok(erase_adapter(adapter, assertions, stats, on_failure))
        }
        ProtocolType::Ldap => {
            let ldap_config = config
                .ldap
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("LDAP test requires [test.ldap] config block"))?;
            let adapter = LdapAdapter::new(ldap_config.clone(), has_assertions, auth_context);
            Ok(erase_adapter(adapter, assertions, stats, on_failure))
        }
        ProtocolType::Custom => {
            anyhow::bail!(
                "Custom protocol adapters must be compiled in. \
                 See examples/custom_adapter/ for how to implement one."
            )
        }
    }
}

/// Build adapter callbacks for config validation only (no auth needed).
pub fn build_adapter_callbacks_for_validation(config: &TestConfig) -> Result<AdapterCallbacks> {
    let dummy_auth = Arc::new(RwLock::new(AuthContext::default()));
    build_adapter_callbacks(config, dummy_auth)
}

/// Type-erases a concrete ProtocolAdapter into AdapterCallbacks.
/// When assertions are configured, evaluates them per-iteration and maps results to rlt Status.
fn erase_adapter<A: ProtocolAdapter>(
    adapter: A,
    assertions: Option<Arc<CompiledAssertionSet>>,
    stats: Option<Arc<AssertionStatsCollector>>,
    on_failure: AssertionFailureAction,
) -> AdapterCallbacks {
    let adapter_setup = adapter.clone();
    let adapter_exec = adapter.clone();
    let adapter_td = adapter.clone();

    let exec_assertions = assertions.clone();
    let exec_stats = stats.clone();

    AdapterCallbacks {
        protocol_name: adapter.protocol_name().to_string(),
        setup_worker: Arc::new(move |worker_id| {
            let a = adapter_setup.clone();
            Box::pin(async move {
                let state = a.setup_worker(worker_id).await?;
                Ok(Box::new(state) as ErasedWorkerState)
            })
        }),
        execute: Arc::new(move |erased_state, info| {
            let a = adapter_exec.clone();
            let assertions = exec_assertions.clone();
            let stats = exec_stats.clone();
            Box::pin(async move {
                let mut state = *erased_state
                    .downcast::<A::WorkerState>()
                    .map_err(|_| anyhow::anyhow!("Worker state type mismatch"))?;

                let result = a.execute(&mut state, &info).await?;

                let status = match (&assertions, &result.response_data) {
                    // Assertions configured + response data available
                    (Some(assertion_set), Some(response)) => {
                        let eval = assertion_set.evaluate(response);
                        if let Some(ref collector) = stats {
                            collector.record(&eval);
                        }
                        if eval.passed {
                            status_from_response(response)
                        } else {
                            match on_failure {
                                AssertionFailureAction::Record => {
                                    // code 0 = assertion failure (not a real HTTP status)
                                    Status::client_error(0)
                                }
                                AssertionFailureAction::Error => {
                                    let msgs: Vec<String> = eval
                                        .results
                                        .iter()
                                        .filter(|r| !r.passed)
                                        .filter_map(|r| r.message.clone())
                                        .collect();
                                    return Err(anyhow::anyhow!(
                                        "Assertion failure: {}",
                                        msgs.join("; ")
                                    ));
                                }
                            }
                        }
                    }
                    // No assertions -- derive status from response
                    (None, Some(response)) => status_from_response(response),
                    // No response data captured -- assume success
                    (_, None) => Status::success(0),
                };

                let report = IterReport {
                    duration: result.duration,
                    status,
                    bytes: result.bytes,
                    items: result.items,
                };
                Ok((Box::new(state) as ErasedWorkerState, report))
            })
        }),
        teardown: Arc::new(move |erased_state| {
            let a = adapter_td.clone();
            Box::pin(async move {
                let state = *erased_state
                    .downcast::<A::WorkerState>()
                    .map_err(|_| anyhow::anyhow!("Worker state type mismatch"))?;
                a.teardown_worker(state).await
            })
        }),
        assertion_stats: stats,
    }
}

/// Derive rlt Status from response data (no assertion override).
fn status_from_response(response: &ResponseData) -> Status {
    match response {
        ResponseData::Http(http) => match http.status_code {
            200..=299 => Status::success(http.status_code as i64),
            400..=499 => Status::client_error(http.status_code as i64),
            500..=599 => Status::server_error(http.status_code as i64),
            _ => Status::error(http.status_code as i64),
        },
        ResponseData::Ldap(ldap) => {
            if ldap.result_code == 0 {
                Status::success(0)
            } else {
                Status::error(ldap.result_code as i64)
            }
        }
    }
}
