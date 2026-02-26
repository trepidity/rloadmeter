use std::collections::HashMap;

use rlt::IterInfo;

/// Apply per-iteration template substitution to a string.
/// Supported placeholders: {{worker_id}}, {{worker_seq}}, {{runner_seq}}, {{timestamp}}, {{uuid}}
pub fn substitute(template: &str, worker_id: u32, info: &IterInfo) -> String {
    if !template.contains("{{") {
        return template.to_string();
    }

    let mut result = template.to_string();
    result = result.replace("{{worker_id}}", &worker_id.to_string());
    result = result.replace("{{worker_seq}}", &info.worker_seq.to_string());
    result = result.replace("{{runner_seq}}", &info.runner_seq.to_string());
    result = result.replace(
        "{{timestamp}}",
        &chrono::Utc::now().timestamp_millis().to_string(),
    );
    result = result.replace("{{uuid}}", &uuid::Uuid::new_v4().to_string());
    result
}

/// Apply template substitution to URL, headers, and body of an HTTP config.
pub fn substitute_http(
    url: &str,
    headers: &HashMap<String, String>,
    body: Option<&str>,
    worker_id: u32,
    info: &IterInfo,
) -> (String, HashMap<String, String>, Option<String>) {
    let url = substitute(url, worker_id, info);

    let headers = headers
        .iter()
        .map(|(k, v)| (k.clone(), substitute(v, worker_id, info)))
        .collect();

    let body = body.map(|b| substitute(b, worker_id, info));

    (url, headers, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_info(worker_seq: u64, runner_seq: u64) -> IterInfo {
        IterInfo {
            worker_id: 0,
            worker_seq,
            runner_seq,
        }
    }

    #[test]
    fn test_no_templates() {
        let result = substitute("plain text", 0, &make_info(0, 0));
        assert_eq!(result, "plain text");
    }

    #[test]
    fn test_worker_id() {
        let result = substitute("worker-{{worker_id}}", 5, &make_info(0, 0));
        assert_eq!(result, "worker-5");
    }

    #[test]
    fn test_sequences() {
        let result = substitute("w={{worker_seq}},r={{runner_seq}}", 0, &make_info(42, 100));
        assert_eq!(result, "w=42,r=100");
    }

    #[test]
    fn test_uuid_unique() {
        let info = make_info(0, 0);
        let r1 = substitute("{{uuid}}", 0, &info);
        let r2 = substitute("{{uuid}}", 0, &info);
        assert_ne!(r1, r2); // UUIDs should be unique
        assert_eq!(r1.len(), 36); // UUID format
    }

    #[test]
    fn test_timestamp() {
        let result = substitute("{{timestamp}}", 0, &make_info(0, 0));
        let ts: i64 = result.parse().unwrap();
        assert!(ts > 1700000000000); // Sanity: after 2023
    }
}
