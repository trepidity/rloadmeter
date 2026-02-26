use std::io::Write;
use std::path::Path;

use crate::assertion::stats::AssertionReport;

/// Export assertion report as CSV.
pub fn export_csv(report: &AssertionReport, path: &Path) -> anyhow::Result<()> {
    let mut file = std::fs::File::create(path)?;

    writeln!(file, "index,name,total,passed,failed,failure_rate")?;
    for stat in &report.per_assertion {
        let rate = if stat.total > 0 {
            stat.failed as f64 / stat.total as f64
        } else {
            0.0
        };
        writeln!(
            file,
            "{},{},{},{},{},{:.4}",
            stat.index, stat.name, stat.total, stat.passed, stat.failed, rate,
        )?;
    }

    writeln!(file)?;
    writeln!(
        file,
        "total_evaluated,total_passed,total_failed,overall_failure_rate"
    )?;
    let overall_rate = if report.total_evaluated > 0 {
        report.total_failed as f64 / report.total_evaluated as f64
    } else {
        0.0
    };
    writeln!(
        file,
        "{},{},{},{:.4}",
        report.total_evaluated, report.total_passed, report.total_failed, overall_rate,
    )?;

    Ok(())
}

/// Export assertion report as a self-contained HTML page.
pub fn export_html(report: &AssertionReport, test_name: &str, path: &Path) -> anyhow::Result<()> {
    let mut file = std::fs::File::create(path)?;

    let overall_rate = if report.total_evaluated > 0 {
        (report.total_failed as f64 / report.total_evaluated as f64) * 100.0
    } else {
        0.0
    };

    let mut labels = String::new();
    let mut failed_data = String::new();
    let mut passed_data = String::new();

    for (i, stat) in report.per_assertion.iter().enumerate() {
        if i > 0 {
            labels.push(',');
            failed_data.push(',');
            passed_data.push(',');
        }
        labels.push_str(&format!("\"{}\"", stat.name.replace('"', "\\\"")));
        failed_data.push_str(&stat.failed.to_string());
        passed_data.push_str(&stat.passed.to_string());
    }

    write!(
        file,
        r#"<!DOCTYPE html>
<html>
<head>
<title>rLoadMeter Report - {test_name}</title>
<script src="https://cdn.jsdelivr.net/npm/chart.js"></script>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, sans-serif; max-width: 900px; margin: 0 auto; padding: 20px; }}
  h1 {{ color: #333; }}
  .summary {{ background: #f5f5f5; padding: 15px; border-radius: 8px; margin: 20px 0; }}
  .chart-container {{ max-width: 800px; margin: 20px 0; }}
  table {{ border-collapse: collapse; width: 100%; margin: 20px 0; }}
  th, td {{ border: 1px solid #ddd; padding: 8px; text-align: left; }}
  th {{ background: #4CAF50; color: white; }}
  tr:nth-child(even) {{ background: #f2f2f2; }}
</style>
</head>
<body>
<h1>rLoadMeter Report: {test_name}</h1>
<div class="summary">
  <p><strong>Overall:</strong> {passed}/{total} iterations passed ({rate:.1}% failure rate)</p>
</div>
<div class="chart-container">
  <canvas id="chart"></canvas>
</div>
<table>
  <tr><th>#</th><th>Assertion</th><th>Total</th><th>Passed</th><th>Failed</th><th>Failure Rate</th></tr>
"#,
        test_name = test_name,
        passed = report.total_passed,
        total = report.total_evaluated,
        rate = overall_rate,
    )?;

    for stat in &report.per_assertion {
        let rate = if stat.total > 0 {
            (stat.failed as f64 / stat.total as f64) * 100.0
        } else {
            0.0
        };
        writeln!(
            file,
            "  <tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.1}%</td></tr>",
            stat.index, stat.name, stat.total, stat.passed, stat.failed, rate,
        )?;
    }

    write!(
        file,
        r#"</table>
<script>
new Chart(document.getElementById('chart'), {{
  type: 'bar',
  data: {{
    labels: [{labels}],
    datasets: [
      {{ label: 'Passed', data: [{passed_data}], backgroundColor: '#4CAF50' }},
      {{ label: 'Failed', data: [{failed_data}], backgroundColor: '#f44336' }}
    ]
  }},
  options: {{
    responsive: true,
    scales: {{ x: {{ stacked: true }}, y: {{ stacked: true }} }}
  }}
}});
</script>
</body>
</html>"#,
        labels = labels,
        passed_data = passed_data,
        failed_data = failed_data,
    )?;

    Ok(())
}
