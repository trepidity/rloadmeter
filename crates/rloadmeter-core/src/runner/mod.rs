pub mod multi;
pub mod suite;

use std::num::NonZeroU32;
use std::path::Path;

use rlt::cli::BenchCli;

use std::sync::atomic::Ordering;

use crate::adapter::registry::{build_adapter_callbacks, build_adapter_callbacks_for_validation};
use crate::auth::SharedAuth;
use crate::config::load_config;
use crate::config::schema::{parse_duration_string, TestConfig};
use crate::config::vault_ref;
use crate::hooks;
use crate::vault::Vault;
use suite::DynamicBenchSuite;

/// Run a load test from a TOML config file path.
pub async fn run_from_config(
    config_path: &Path,
    vault_password: Option<&str>,
    quit_manually: bool,
) -> anyhow::Result<()> {
    let mut config = load_config(config_path)?;

    // Load vault if configured
    let vault = load_vault_if_needed(&config, vault_password)?;
    if vault.is_some() {
        tracing::info!("Vault loaded successfully");
    }

    // Resolve @vault: references
    vault_ref::resolve_vault_refs(&mut config, vault.as_ref())?;

    if config.tests.len() > 1 {
        // Multi-protocol: run all tests concurrently
        multi::run_multi(&config.tests, quit_manually).await
    } else {
        let test = &config.tests[0];
        run_single_test(test, quit_manually).await
    }
}

/// Run a single test definition.
async fn run_single_test(test: &TestConfig, quit_manually: bool) -> anyhow::Result<()> {
    tracing::info!(name = %test.name, protocol = ?test.protocol, "Starting load test");

    // Run pre-test hooks
    if let Some(ref hooks_cfg) = test.hooks {
        hooks::shell::run_pre_test(hooks_cfg, &test.name).await?;
    }

    // Set up authentication
    let shared_auth = SharedAuth::from_config(test.auth.as_ref()).await?;
    if test.auth.is_some() {
        tracing::info!("Authentication configured");
    }

    let callbacks = build_adapter_callbacks(test, shared_auth.context.clone())?;
    let assertion_stats = callbacks.assertion_stats.clone();
    let iteration_counters = callbacks.iteration_counters.clone();

    if !test.assertions.is_empty() {
        tracing::info!(
            count = test.assertions.len(),
            mode = ?test.assertion_options.mode,
            "Assertions configured"
        );
    }

    let suite = DynamicBenchSuite { callbacks };
    let bench_cli = build_bench_cli(test, quit_manually)?;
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

    // Print assertion report after rlt finishes
    if let Some(stats) = assertion_stats {
        let report = stats.report();
        eprint!("{}", report);
    }

    // Run post-test hooks
    if let Some(ref hooks_cfg) = test.hooks {
        hooks::shell::run_post_test(hooks_cfg, &test.name).await?;
    }

    // shared_auth drops here, aborting any refresh tasks
    drop(shared_auth);

    Ok(())
}

/// Load vault if the config references a vault file.
fn load_vault_if_needed(
    config: &crate::config::schema::RootConfig,
    vault_password: Option<&str>,
) -> anyhow::Result<Option<Vault>> {
    let vault_file = config.global.as_ref().and_then(|g| g.vault_file.as_ref());

    let vault_file = match vault_file {
        Some(f) => f,
        None => return Ok(None),
    };

    let password = match vault_password {
        Some(pw) => pw.to_string(),
        None => std::env::var("RLOADMETER_VAULT_PASSWORD").map_err(|_| {
            anyhow::anyhow!(
                "Vault file '{}' configured but no password provided. \
                 Set RLOADMETER_VAULT_PASSWORD or pass --vault-password",
                vault_file.display()
            )
        })?,
    };

    let vault = Vault::load(vault_file, &password)?;
    Ok(Some(vault))
}

/// Build rlt's BenchCli from our TOML test configuration.
fn build_bench_cli(test: &TestConfig, quit_manually: bool) -> anyhow::Result<BenchCli> {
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

/// Validate a config file without running the test.
pub fn validate_config(config_path: &Path) -> anyhow::Result<()> {
    let config = load_config(config_path)?;

    for test in &config.tests {
        build_adapter_callbacks_for_validation(test)?;
    }

    println!("Config is valid: {} test(s) defined", config.tests.len());
    for test in &config.tests {
        let assertion_info = if test.assertions.is_empty() {
            String::new()
        } else {
            format!(", {} assertion(s)", test.assertions.len())
        };
        let auth_info = match &test.auth {
            Some(auth) => {
                let auth_type = match auth {
                    crate::config::schema::AuthConfig::Basic { .. } => "basic",
                    crate::config::schema::AuthConfig::Bearer { .. } => "bearer",
                    crate::config::schema::AuthConfig::Oidc { .. } => "oidc",
                    crate::config::schema::AuthConfig::Saml { .. } => "saml",
                };
                format!(", auth={}", auth_type)
            }
            None => String::new(),
        };
        println!(
            "  - '{}' ({:?}, concurrency={}, {}{}{})",
            test.name,
            test.protocol,
            test.concurrency,
            match (&test.duration, &test.iterations) {
                (Some(d), _) => format!("duration={}", d),
                (_, Some(n)) => format!("iterations={}", n),
                _ => "no termination".to_string(),
            },
            auth_info,
            assertion_info,
        );
    }
    Ok(())
}
