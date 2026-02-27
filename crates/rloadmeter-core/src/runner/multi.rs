use std::num::NonZeroU32;
use std::sync::atomic::Ordering;

use rlt::cli::BenchCli;
use tokio::task::JoinSet;

use super::suite::DynamicBenchSuite;
use crate::adapter::registry::build_adapter_callbacks;
use crate::auth::SharedAuth;
use crate::config::schema::{parse_duration_string, TestConfig};
use crate::hooks;

/// Run multiple tests concurrently via tokio::JoinSet.
pub async fn run_multi(tests: &[TestConfig], quit_manually: bool) -> anyhow::Result<()> {
    if tests.is_empty() {
        anyhow::bail!("No tests to run");
    }

    if tests.len() == 1 {
        return run_one(&tests[0], quit_manually).await;
    }

    tracing::info!(
        count = tests.len(),
        "Running {} tests concurrently",
        tests.len()
    );

    let mut join_set = JoinSet::new();

    for test in tests.iter().cloned() {
        join_set.spawn(async move {
            let name = test.name.clone();
            match run_one(&test, quit_manually).await {
                Ok(()) => {
                    tracing::info!(name = %name, "Test completed");
                    Ok(name)
                }
                Err(e) => {
                    tracing::error!(name = %name, error = %e, "Test failed");
                    Err(anyhow::anyhow!("Test '{}' failed: {}", name, e))
                }
            }
        });
    }

    let mut errors = Vec::new();
    while let Some(result) = join_set.join_next().await {
        match result {
            Ok(Ok(name)) => tracing::info!(name = %name, "Test finished successfully"),
            Ok(Err(e)) => errors.push(e),
            Err(e) => errors.push(anyhow::anyhow!("Task panicked: {}", e)),
        }
    }

    if !errors.is_empty() {
        let msgs: Vec<String> = errors.iter().map(|e| e.to_string()).collect();
        anyhow::bail!("{} test(s) failed:\n  {}", errors.len(), msgs.join("\n  "));
    }

    Ok(())
}

async fn run_one(test: &TestConfig, quit_manually: bool) -> anyhow::Result<()> {
    tracing::info!(name = %test.name, protocol = ?test.protocol, "Starting test");

    // Run pre-test hooks
    if let Some(ref hooks_cfg) = test.hooks {
        hooks::shell::run_pre_test(hooks_cfg, &test.name).await?;
    }

    // Set up auth
    let shared_auth = SharedAuth::from_config(test.auth.as_ref()).await?;
    let callbacks = build_adapter_callbacks(test, shared_auth.context.clone())?;
    let assertion_stats = callbacks.assertion_stats.clone();
    let iteration_counters = callbacks.iteration_counters.clone();

    let suite = DynamicBenchSuite { callbacks };
    let bench_cli = build_bench_cli_quiet(test, quit_manually)?;
    rlt::cli::run(bench_cli, suite).await?;

    // Log iteration summary
    let total = iteration_counters.total.load(Ordering::Relaxed);
    let passed = iteration_counters.passed.load(Ordering::Relaxed);
    let failed = iteration_counters.failed.load(Ordering::Relaxed);
    tracing::info!(
        test = %test.name,
        total_iterations = total,
        passed = passed,
        failed = failed,
        "Test complete",
    );

    // Print assertion report
    if let Some(stats) = assertion_stats {
        let report = stats.report();
        eprint!("{}", report);
    }

    // Run post-test hooks
    if let Some(ref hooks_cfg) = test.hooks {
        hooks::shell::run_post_test(hooks_cfg, &test.name).await?;
    }

    drop(shared_auth);
    Ok(())
}

/// Build BenchCli in quiet mode for multi-test (no TUI).
fn build_bench_cli_quiet(test: &TestConfig, quit_manually: bool) -> anyhow::Result<BenchCli> {
    use clap::Parser;

    let mut args: Vec<String> = vec!["rloadmeter".to_string()];

    if quit_manually {
        args.push("--quit-manually".to_string());
    }

    args.push("-c".to_string());
    args.push(test.concurrency.to_string());

    if let Some(ref d) = test.duration {
        parse_duration_string(d).map_err(|e| anyhow::anyhow!(e))?;
        args.push("-d".to_string());
        args.push(d.clone());
    }

    if let Some(n) = test.iterations {
        args.push("-n".to_string());
        args.push(n.to_string());
    }

    if test.warmup > 0 {
        args.push("-w".to_string());
        args.push(test.warmup.to_string());
    }

    if let Some(rate) = test.rate {
        if let Some(nz) = NonZeroU32::new(rate) {
            args.push("-r".to_string());
            args.push(nz.to_string());
        }
    }

    Ok(BenchCli::parse_from(&args))
}
