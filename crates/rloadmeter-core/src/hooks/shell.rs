use std::time::Duration;

use crate::config::schema::{parse_duration_string, HooksConfig, ShellHook};

/// Execute pre-test hooks.
pub async fn run_pre_test(hooks: &HooksConfig, test_name: &str) -> anyhow::Result<()> {
    if let Some(ref hook) = hooks.pre_test {
        run_hook(hook, test_name, "pre_test").await?;
    }
    Ok(())
}

/// Execute post-test hooks.
pub async fn run_post_test(hooks: &HooksConfig, test_name: &str) -> anyhow::Result<()> {
    if let Some(ref hook) = hooks.post_test {
        run_hook(hook, test_name, "post_test").await?;
    }
    Ok(())
}

async fn run_hook(hook: &ShellHook, test_name: &str, phase: &str) -> anyhow::Result<()> {
    tracing::info!(command = %hook.command, phase = %phase, "Running shell hook");

    let mut cmd = tokio::process::Command::new("sh");
    cmd.arg("-c");

    let full_command = if hook.args.is_empty() {
        hook.command.clone()
    } else {
        format!("{} {}", hook.command, hook.args.join(" "))
    };
    cmd.arg(&full_command);

    // Set environment variables
    cmd.env("RLOADMETER_TEST_NAME", test_name);
    cmd.env("RLOADMETER_HOOK_PHASE", phase);
    for (k, v) in &hook.env {
        cmd.env(k, v);
    }

    let timeout = hook
        .timeout
        .as_ref()
        .and_then(|t| parse_duration_string(t).ok())
        .unwrap_or(Duration::from_secs(60));

    let output = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| anyhow::anyhow!("Hook '{}' timed out after {:?}", hook.command, timeout))?
        .map_err(|e| anyhow::anyhow!("Hook '{}' failed to execute: {}", hook.command, e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "Hook '{}' ({}) exited with status {}: {}",
            hook.command,
            phase,
            output.status,
            stderr.trim()
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stdout.is_empty() {
        tracing::info!(phase = %phase, "Hook output: {}", stdout.trim());
    }

    Ok(())
}
