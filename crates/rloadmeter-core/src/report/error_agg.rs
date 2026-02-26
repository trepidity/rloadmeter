use std::collections::HashMap;

/// Categorized error report.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ErrorCategoryReport {
    pub categories: HashMap<String, u64>,
    pub total_errors: u64,
}

impl ErrorCategoryReport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Categorize an error message and increment the counter.
    pub fn record(&mut self, error_msg: &str) {
        let category = categorize_error(error_msg);
        *self.categories.entry(category).or_insert(0) += 1;
        self.total_errors += 1;
    }
}

fn categorize_error(msg: &str) -> String {
    let lower = msg.to_lowercase();
    if lower.contains("timeout") || lower.contains("timed out") {
        "timeout".to_string()
    } else if lower.contains("connection refused")
        || lower.contains("connection reset")
        || lower.contains("connection closed")
        || lower.contains("dns")
    {
        "connection".to_string()
    } else if lower.contains("assertion failure") {
        "assertion_failure".to_string()
    } else if lower.contains("status 4") || lower.contains("client error") {
        "4xx".to_string()
    } else if lower.contains("status 5") || lower.contains("server error") {
        "5xx".to_string()
    } else {
        "other".to_string()
    }
}

impl std::fmt::Display for ErrorCategoryReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.total_errors == 0 {
            return Ok(());
        }
        writeln!(f, "\n--- Error Categories ---")?;
        writeln!(f, "Total errors: {}", self.total_errors)?;
        let mut sorted: Vec<_> = self.categories.iter().collect();
        sorted.sort_by(|a, b| b.1.cmp(a.1));
        for (category, count) in sorted {
            let pct = (*count as f64 / self.total_errors as f64) * 100.0;
            writeln!(f, "  {}: {} ({:.1}%)", category, count, pct)?;
        }
        Ok(())
    }
}
