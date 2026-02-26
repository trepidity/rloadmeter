use std::sync::atomic::{AtomicU64, Ordering};

use super::AssertionSetResult;

const MAX_FAILURE_SAMPLES: usize = 20;

/// Thread-safe assertion stats collector shared across all workers via Arc.
/// Uses AtomicU64 with Relaxed ordering for counters (eventual consistency is fine for stats).
/// Only takes a mutex lock for the first N failure sample messages.
pub struct AssertionStatsCollector {
    total_evaluated: AtomicU64,
    total_passed: AtomicU64,
    per_assertion_passed: Vec<AtomicU64>,
    per_assertion_total: Vec<AtomicU64>,
    assertion_names: Vec<String>,
    failure_samples: parking_lot::Mutex<Vec<Vec<String>>>,
}

impl AssertionStatsCollector {
    pub fn new(assertion_names: Vec<String>) -> Self {
        let count = assertion_names.len();
        let mut per_passed = Vec::with_capacity(count);
        let mut per_total = Vec::with_capacity(count);
        let mut samples = Vec::with_capacity(count);
        for _ in 0..count {
            per_passed.push(AtomicU64::new(0));
            per_total.push(AtomicU64::new(0));
            samples.push(Vec::new());
        }
        Self {
            total_evaluated: AtomicU64::new(0),
            total_passed: AtomicU64::new(0),
            per_assertion_passed: per_passed,
            per_assertion_total: per_total,
            assertion_names,
            failure_samples: parking_lot::Mutex::new(samples),
        }
    }

    /// Record the result of evaluating all assertions for one iteration.
    /// Hot path -- lock-free for counters. Only locks for failure samples below cap.
    pub fn record(&self, result: &AssertionSetResult) {
        self.total_evaluated.fetch_add(1, Ordering::Relaxed);
        if result.passed {
            self.total_passed.fetch_add(1, Ordering::Relaxed);
        }

        let mut needs_sample = false;
        for r in &result.results {
            if r.index < self.per_assertion_total.len() {
                self.per_assertion_total[r.index].fetch_add(1, Ordering::Relaxed);
                if r.passed {
                    self.per_assertion_passed[r.index].fetch_add(1, Ordering::Relaxed);
                } else if r.message.is_some() {
                    needs_sample = true;
                }
            }
        }

        // Only lock for failure samples, and only when we might still be under the cap
        if needs_sample {
            let mut samples = self.failure_samples.lock();
            for r in &result.results {
                if !r.passed {
                    if let Some(ref msg) = r.message {
                        if r.index < samples.len() && samples[r.index].len() < MAX_FAILURE_SAMPLES {
                            samples[r.index].push(msg.clone());
                        }
                    }
                }
            }
        }
    }

    /// Current failure ratio (0.0 - 1.0). Used for abort threshold checking.
    pub fn failure_ratio(&self) -> f64 {
        let total = self.total_evaluated.load(Ordering::Relaxed);
        if total == 0 {
            return 0.0;
        }
        let passed = self.total_passed.load(Ordering::Relaxed);
        (total - passed) as f64 / total as f64
    }

    /// Generate final report. Called once after test completes.
    pub fn report(&self) -> AssertionReport {
        let total_evaluated = self.total_evaluated.load(Ordering::Relaxed);
        let total_passed = self.total_passed.load(Ordering::Relaxed);
        let samples = self.failure_samples.lock();

        let per_assertion = self
            .assertion_names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let total = self.per_assertion_total[i].load(Ordering::Relaxed);
                let passed = self.per_assertion_passed[i].load(Ordering::Relaxed);
                let failed = total.saturating_sub(passed);
                let sample = samples.get(i).and_then(|s| s.first()).cloned();
                AssertionStat {
                    index: i,
                    name: name.clone(),
                    total,
                    passed,
                    failed,
                    failure_sample: sample,
                }
            })
            .collect();

        AssertionReport {
            total_evaluated,
            total_passed,
            total_failed: total_evaluated.saturating_sub(total_passed),
            per_assertion,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AssertionReport {
    pub total_evaluated: u64,
    pub total_passed: u64,
    pub total_failed: u64,
    pub per_assertion: Vec<AssertionStat>,
}

#[derive(Debug, Clone)]
pub struct AssertionStat {
    pub index: usize,
    pub name: String,
    pub total: u64,
    pub passed: u64,
    pub failed: u64,
    pub failure_sample: Option<String>,
}

impl std::fmt::Display for AssertionReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let rate = if self.total_evaluated > 0 {
            (self.total_failed as f64 / self.total_evaluated as f64) * 100.0
        } else {
            0.0
        };

        writeln!(f, "\n--- Assertion Results ---")?;
        writeln!(
            f,
            "Overall: {}/{} iterations passed ({:.1}% failure rate)",
            self.total_passed, self.total_evaluated, rate,
        )?;

        for stat in &self.per_assertion {
            if stat.failed > 0 {
                let pct = if stat.total > 0 {
                    (stat.failed as f64 / stat.total as f64) * 100.0
                } else {
                    0.0
                };
                writeln!(
                    f,
                    "  [{}] {}: {}/{} failed ({:.1}%)",
                    stat.index, stat.name, stat.failed, stat.total, pct,
                )?;
                if let Some(ref sample) = stat.failure_sample {
                    writeln!(f, "      Example: {}", sample)?;
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assertion::{AssertionResult, AssertionSetResult};

    #[test]
    fn test_basic_stats() {
        let collector = AssertionStatsCollector::new(vec!["status_200".into(), "body_ok".into()]);

        // Record a passing iteration
        collector.record(&AssertionSetResult {
            passed: true,
            results: vec![
                AssertionResult {
                    index: 0,
                    name: "status_200".into(),
                    passed: true,
                    message: None,
                },
                AssertionResult {
                    index: 1,
                    name: "body_ok".into(),
                    passed: true,
                    message: None,
                },
            ],
        });

        // Record a failing iteration
        collector.record(&AssertionSetResult {
            passed: false,
            results: vec![
                AssertionResult {
                    index: 0,
                    name: "status_200".into(),
                    passed: true,
                    message: None,
                },
                AssertionResult {
                    index: 1,
                    name: "body_ok".into(),
                    passed: false,
                    message: Some("Body does not contain \"ok\"".into()),
                },
            ],
        });

        let report = collector.report();
        assert_eq!(report.total_evaluated, 2);
        assert_eq!(report.total_passed, 1);
        assert_eq!(report.total_failed, 1);
        assert_eq!(report.per_assertion[0].failed, 0);
        assert_eq!(report.per_assertion[1].failed, 1);
        assert!(report.per_assertion[1].failure_sample.is_some());
    }

    #[test]
    fn test_failure_ratio() {
        let collector = AssertionStatsCollector::new(vec!["test".into()]);

        assert_eq!(collector.failure_ratio(), 0.0);

        for _ in 0..8 {
            collector.record(&AssertionSetResult {
                passed: true,
                results: vec![AssertionResult {
                    index: 0,
                    name: "test".into(),
                    passed: true,
                    message: None,
                }],
            });
        }
        for _ in 0..2 {
            collector.record(&AssertionSetResult {
                passed: false,
                results: vec![AssertionResult {
                    index: 0,
                    name: "test".into(),
                    passed: false,
                    message: Some("fail".into()),
                }],
            });
        }

        let ratio = collector.failure_ratio();
        assert!((ratio - 0.2).abs() < 0.01);
    }

    #[test]
    fn test_sample_cap() {
        let collector = AssertionStatsCollector::new(vec!["test".into()]);

        for i in 0..50 {
            collector.record(&AssertionSetResult {
                passed: false,
                results: vec![AssertionResult {
                    index: 0,
                    name: "test".into(),
                    passed: false,
                    message: Some(format!("failure {}", i)),
                }],
            });
        }

        let samples = collector.failure_samples.lock();
        assert_eq!(samples[0].len(), 20); // capped at MAX_FAILURE_SAMPLES
    }

    #[test]
    fn test_report_display() {
        let report = AssertionReport {
            total_evaluated: 100,
            total_passed: 95,
            total_failed: 5,
            per_assertion: vec![AssertionStat {
                index: 0,
                name: "status_code_equals(200)".into(),
                total: 100,
                passed: 95,
                failed: 5,
                failure_sample: Some("Expected status 200, got 503".into()),
            }],
        };
        let display = format!("{}", report);
        assert!(display.contains("95/100"));
        assert!(display.contains("5.0%"));
        assert!(display.contains("503"));
    }
}
