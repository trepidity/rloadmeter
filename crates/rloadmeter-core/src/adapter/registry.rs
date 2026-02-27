use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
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

const MAX_FAILURE_LOGS: u64 = 20;

/// Thread-safe iteration counters shared across all workers.
pub struct IterationCounters {
    pub total: AtomicU64,
    pub passed: AtomicU64,
    pub failed: AtomicU64,
}

impl IterationCounters {
    pub fn new() -> Self {
        Self {
            total: AtomicU64::new(0),
            passed: AtomicU64::new(0),
            failed: AtomicU64::new(0),
        }
    }
}

/// Type-erased worker state.
pub type ErasedWorkerState = Box<dyn Any + Send>;

type SetupFn = dyn Fn(u32) -> BoxFuture<'static, Result<ErasedWorkerState>> + Send + Sync;
type ExecuteFn = dyn for<'a> Fn(&'a mut ErasedWorkerState, IterInfo) -> BoxFuture<'a, Result<IterReport>>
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
    pub iteration_counters: Arc<IterationCounters>,
}

impl Clone for AdapterCallbacks {
    fn clone(&self) -> Self {
        Self {
            protocol_name: self.protocol_name.clone(),
            setup_worker: Arc::clone(&self.setup_worker),
            execute: Arc::clone(&self.execute),
            teardown: Arc::clone(&self.teardown),
            assertion_stats: self.assertion_stats.clone(),
            iteration_counters: Arc::clone(&self.iteration_counters),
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
    let log_failures = config.assertion_options.log_failures && has_assertions;
    let test_name = config.name.clone();

    match config.protocol {
        ProtocolType::Http => {
            let http_config = config
                .http
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("HTTP test requires [test.http] config block"))?;
            let request_summary = format!("{} {}", http_config.method, http_config.url);
            let adapter = HttpAdapter::new(http_config.clone(), has_assertions, auth_context);
            Ok(erase_adapter(
                adapter,
                assertions,
                stats,
                on_failure,
                log_failures,
                test_name,
                request_summary,
            ))
        }
        ProtocolType::Ldap => {
            let ldap_config = config
                .ldap
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("LDAP test requires [test.ldap] config block"))?;
            let request_summary = format!(
                "{} {:?} base_dn='{}' filter='{}'",
                ldap_config.url,
                ldap_config.operation,
                ldap_config.base_dn.as_deref().unwrap_or(""),
                ldap_config.filter.as_deref().unwrap_or(""),
            );
            let adapter = LdapAdapter::new(ldap_config.clone(), has_assertions, auth_context);
            Ok(erase_adapter(
                adapter,
                assertions,
                stats,
                on_failure,
                log_failures,
                test_name,
                request_summary,
            ))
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
    log_failures: bool,
    test_name: String,
    request_summary: String,
) -> AdapterCallbacks {
    let adapter_setup = adapter.clone();
    let adapter_exec = adapter.clone();
    let adapter_td = adapter.clone();

    let exec_assertions = assertions.clone();
    let exec_stats = stats.clone();
    let failure_log_count = Arc::new(AtomicU64::new(0));
    let iter_counters = Arc::new(IterationCounters::new());
    let exec_iter_counters = iter_counters.clone();

    let setup_test_name = test_name.clone();

    AdapterCallbacks {
        protocol_name: adapter.protocol_name().to_string(),
        setup_worker: Arc::new(move |worker_id| {
            let a = adapter_setup.clone();
            let test_name = setup_test_name.clone();
            Box::pin(async move {
                tracing::info!(test = %test_name, worker = worker_id, "Worker started");
                let state = a.setup_worker(worker_id).await?;
                Ok(Box::new(state) as ErasedWorkerState)
            })
        }),
        execute: Arc::new(move |erased_state, info| {
            let a = adapter_exec.clone();
            let assertions = exec_assertions.clone();
            let stats = exec_stats.clone();
            let failure_log_count = failure_log_count.clone();
            let iter_counters = exec_iter_counters.clone();
            let test_name = test_name.clone();
            let request_summary = request_summary.clone();
            Box::pin(async move {
                let state = erased_state
                    .downcast_mut::<A::WorkerState>()
                    .ok_or_else(|| anyhow::anyhow!("Worker state type mismatch"))?;

                let result = match a.execute(state, &info).await {
                    Ok(r) => r,
                    Err(e) => {
                        iter_counters.total.fetch_add(1, Ordering::Relaxed);
                        iter_counters.failed.fetch_add(1, Ordering::Relaxed);
                        tracing::info!(
                            test = %test_name,
                            worker = info.worker_id,
                            seq = info.runner_seq,
                            status = "error",
                            "Iteration completed",
                        );
                        return Err(e);
                    }
                };

                let mut iteration_passed = true;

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
                            iteration_passed = false;
                            if log_failures {
                                let n = failure_log_count.fetch_add(1, Ordering::Relaxed);
                                if n < MAX_FAILURE_LOGS {
                                    let failed_msgs: Vec<&str> = eval
                                        .results
                                        .iter()
                                        .filter(|r| !r.passed)
                                        .filter_map(|r| r.message.as_deref())
                                        .collect();
                                    tracing::warn!(
                                        test = %test_name,
                                        request = %request_summary,
                                        response = %response.summary(),
                                        "Assertion failure: {}",
                                        failed_msgs.join("; "),
                                    );
                                } else if n == MAX_FAILURE_LOGS {
                                    tracing::warn!(
                                        test = %test_name,
                                        "Assertion failure logging capped at {} entries",
                                        MAX_FAILURE_LOGS,
                                    );
                                }
                            }
                            match on_failure {
                                AssertionFailureAction::Record => {
                                    // code 0 = assertion failure (not a real HTTP status)
                                    Status::client_error(0)
                                }
                                AssertionFailureAction::Error => {
                                    iter_counters.total.fetch_add(1, Ordering::Relaxed);
                                    iter_counters.failed.fetch_add(1, Ordering::Relaxed);
                                    tracing::info!(
                                        test = %test_name,
                                        worker = info.worker_id,
                                        seq = info.runner_seq,
                                        duration_ms = result.duration.as_millis() as u64,
                                        status = "assertion_fail",
                                        "Iteration completed",
                                    );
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

                iter_counters.total.fetch_add(1, Ordering::Relaxed);
                if iteration_passed {
                    iter_counters.passed.fetch_add(1, Ordering::Relaxed);
                } else {
                    iter_counters.failed.fetch_add(1, Ordering::Relaxed);
                }

                tracing::info!(
                    test = %test_name,
                    worker = info.worker_id,
                    seq = info.runner_seq,
                    duration_ms = result.duration.as_millis() as u64,
                    status = if iteration_passed { "ok" } else { "assertion_fail" },
                    "Iteration completed",
                );

                Ok(IterReport {
                    duration: result.duration,
                    status,
                    bytes: result.bytes,
                    items: result.items,
                })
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
        iteration_counters: iter_counters,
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
