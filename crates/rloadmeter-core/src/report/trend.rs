use std::path::Path;

/// A single data point appended after each test run.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TrendEntry {
    pub timestamp: String,
    pub test_name: String,
    pub iterations: u64,
    pub duration_secs: f64,
    pub avg_latency_ms: f64,
    pub p50_latency_ms: f64,
    pub p99_latency_ms: f64,
    pub success_rate: f64,
    pub rps: f64,
}

/// Trend data file: append-only JSON array.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TrendData {
    pub entries: Vec<TrendEntry>,
}

impl TrendData {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Load from file or create empty if not found.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        if path.exists() {
            let content = std::fs::read_to_string(path)?;
            let data: TrendData = serde_json::from_str(&content)?;
            Ok(data)
        } else {
            Ok(Self::new())
        }
    }

    /// Append an entry and save.
    pub fn append_and_save(&mut self, entry: TrendEntry, path: &Path) -> anyhow::Result<()> {
        self.entries.push(entry);
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Detect regressions in the last N entries.
    /// Returns warnings if recent metrics are significantly worse than the baseline.
    pub fn detect_regressions(&self, window: usize) -> Vec<TrendWarning> {
        let mut warnings = Vec::new();
        if self.entries.len() < 2 {
            return warnings;
        }

        let recent = &self.entries[self.entries.len().saturating_sub(window)..];
        if recent.len() < 2 {
            return warnings;
        }

        let latest = recent.last().unwrap();
        let baseline_entries = &recent[..recent.len() - 1];
        if baseline_entries.is_empty() {
            return warnings;
        }

        let avg_p99: f64 = baseline_entries
            .iter()
            .map(|e| e.p99_latency_ms)
            .sum::<f64>()
            / baseline_entries.len() as f64;
        let avg_rps: f64 =
            baseline_entries.iter().map(|e| e.rps).sum::<f64>() / baseline_entries.len() as f64;

        // Warn if p99 increased by >20%
        if avg_p99 > 0.0 && latest.p99_latency_ms > avg_p99 * 1.2 {
            warnings.push(TrendWarning {
                metric: "p99_latency".to_string(),
                message: format!(
                    "p99 latency {:.1}ms is {:.0}% higher than rolling average {:.1}ms",
                    latest.p99_latency_ms,
                    ((latest.p99_latency_ms / avg_p99) - 1.0) * 100.0,
                    avg_p99,
                ),
            });
        }

        // Warn if RPS dropped by >20%
        if avg_rps > 0.0 && latest.rps < avg_rps * 0.8 {
            warnings.push(TrendWarning {
                metric: "rps".to_string(),
                message: format!(
                    "RPS {:.1} is {:.0}% lower than rolling average {:.1}",
                    latest.rps,
                    (1.0 - (latest.rps / avg_rps)) * 100.0,
                    avg_rps,
                ),
            });
        }

        warnings
    }
}

impl Default for TrendData {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TrendWarning {
    pub metric: String,
    pub message: String,
}

impl std::fmt::Display for TrendWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[REGRESSION] {}", self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn make_entry(p99: f64, rps: f64) -> TrendEntry {
        TrendEntry {
            timestamp: Utc::now().to_rfc3339(),
            test_name: "test".into(),
            iterations: 1000,
            duration_secs: 10.0,
            avg_latency_ms: 50.0,
            p50_latency_ms: 40.0,
            p99_latency_ms: p99,
            success_rate: 1.0,
            rps,
        }
    }

    #[test]
    fn test_no_regression() {
        let mut data = TrendData::new();
        data.entries.push(make_entry(100.0, 500.0));
        data.entries.push(make_entry(105.0, 490.0));
        data.entries.push(make_entry(110.0, 480.0));
        let warnings = data.detect_regressions(10);
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_latency_regression() {
        let mut data = TrendData::new();
        data.entries.push(make_entry(100.0, 500.0));
        data.entries.push(make_entry(100.0, 500.0));
        data.entries.push(make_entry(200.0, 500.0)); // p99 doubled
        let warnings = data.detect_regressions(10);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].metric == "p99_latency");
    }

    #[test]
    fn test_rps_regression() {
        let mut data = TrendData::new();
        data.entries.push(make_entry(100.0, 500.0));
        data.entries.push(make_entry(100.0, 500.0));
        data.entries.push(make_entry(100.0, 200.0)); // RPS dropped
        let warnings = data.detect_regressions(10);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].metric == "rps");
    }
}
