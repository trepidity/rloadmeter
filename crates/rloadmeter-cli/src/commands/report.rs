use std::path::PathBuf;

use clap::Args;

#[derive(Args)]
pub struct ReportArgs {
    /// Path to the trend data JSON file
    pub trend_file: PathBuf,
    /// Number of entries in rolling window for regression detection
    #[arg(long, default_value = "10")]
    pub window: usize,
}

impl ReportArgs {
    pub fn execute(&self) -> anyhow::Result<()> {
        let data = rloadmeter_core::report::trend::TrendData::load(&self.trend_file)?;

        println!("Trend data: {} entries", data.entries.len());

        if data.entries.is_empty() {
            println!("No entries to analyze.");
            return Ok(());
        }

        // Show latest entry
        let latest = data.entries.last().unwrap();
        println!("\nLatest run:");
        println!("  Test: {}", latest.test_name);
        println!("  Timestamp: {}", latest.timestamp);
        println!("  Iterations: {}", latest.iterations);
        println!("  RPS: {:.1}", latest.rps);
        println!("  Avg latency: {:.1}ms", latest.avg_latency_ms);
        println!("  p50 latency: {:.1}ms", latest.p50_latency_ms);
        println!("  p99 latency: {:.1}ms", latest.p99_latency_ms);
        println!("  Success rate: {:.1}%", latest.success_rate * 100.0);

        // Check for regressions
        let warnings = data.detect_regressions(self.window);
        if warnings.is_empty() {
            println!("\nNo regressions detected.");
        } else {
            println!("\nRegressions detected:");
            for w in &warnings {
                println!("  {}", w);
            }
        }

        Ok(())
    }
}
