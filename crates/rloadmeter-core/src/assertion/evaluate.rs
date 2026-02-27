use crate::config::schema::AssertionMode;

use super::compile::{CompiledAssertion, CompiledAssertionSet};
use super::{
    AssertionResult, AssertionSetResult, HttpResponseData, LdapResponseData, ResponseData,
};

/// Evaluate all assertions in a set against a response.
pub fn evaluate_set(set: &CompiledAssertionSet, response: &ResponseData) -> AssertionSetResult {
    let mut results = Vec::with_capacity(set.assertions.len());
    let mut any_passed = false;
    let mut all_passed = true;

    // Lazy JSON parse context -- parse body once, reuse for multiple json_path assertions
    let mut json_cache: Option<Option<serde_json::Value>> = None;

    for (idx, assertion) in &set.assertions {
        let result = match response {
            ResponseData::Http(http) => evaluate_single(*idx, assertion, http, &mut json_cache),
            ResponseData::Ldap(ldap) => evaluate_ldap(*idx, assertion, ldap),
        };

        if result.passed {
            any_passed = true;
        } else {
            all_passed = false;
        }
        results.push(result);
    }

    let passed = match set.mode {
        AssertionMode::All => all_passed,
        AssertionMode::Any => any_passed || set.assertions.is_empty(),
    };

    AssertionSetResult { results, passed }
}

fn evaluate_single(
    index: usize,
    assertion: &CompiledAssertion,
    http: &HttpResponseData,
    json_cache: &mut Option<Option<serde_json::Value>>,
) -> AssertionResult {
    match assertion {
        CompiledAssertion::StatusCodeEquals(expected) => {
            let passed = http.status_code == *expected;
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!(
                        "Expected status {}, got {}",
                        expected, http.status_code
                    ))
                },
            }
        }

        CompiledAssertion::StatusCodeNotEquals(unexpected) => {
            let passed = http.status_code != *unexpected;
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!(
                        "Expected status != {}, got {}",
                        unexpected, http.status_code
                    ))
                },
            }
        }

        CompiledAssertion::StatusCodeInRange { min, max } => {
            let passed = http.status_code >= *min && http.status_code <= *max;
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!(
                        "Expected status in {}-{}, got {}",
                        min, max, http.status_code
                    ))
                },
            }
        }

        CompiledAssertion::BodyContains { value } => {
            let body_str = String::from_utf8_lossy(&http.body);
            let passed = body_str.contains(value.as_str());
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!("Body does not contain \"{}\"", value))
                },
            }
        }

        CompiledAssertion::BodyNotContains { value } => {
            let body_str = String::from_utf8_lossy(&http.body);
            let passed = !body_str.contains(value.as_str());
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!("Body unexpectedly contains \"{}\"", value))
                },
            }
        }

        CompiledAssertion::BodyIsValidJson => {
            let json = get_or_parse_json(&http.body, json_cache);
            let passed = json.is_some();
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some("Body is not valid JSON".to_string())
                },
            }
        }

        CompiledAssertion::JsonPathExists { path, path_str } => {
            let json = get_or_parse_json(&http.body, json_cache);
            let passed = match json {
                Some(val) => {
                    let nodes = path.query(val);
                    !nodes.is_empty()
                }
                None => false,
            };
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!("JSONPath '{}' matched no nodes", path_str))
                },
            }
        }

        CompiledAssertion::JsonPathEquals {
            path,
            path_str,
            expected,
        } => {
            let json = get_or_parse_json(&http.body, json_cache);
            let (passed, msg) = match json {
                Some(val) => {
                    let nodes = path.query(val);
                    match nodes.first() {
                        None => (
                            false,
                            Some(format!("JSONPath '{}' matched no nodes", path_str)),
                        ),
                        Some(first) => {
                            if json_values_equal(first, expected) {
                                (true, None)
                            } else {
                                (
                                    false,
                                    Some(format!(
                                        "JSONPath '{}' = {}, expected {}",
                                        path_str, first, expected
                                    )),
                                )
                            }
                        }
                    }
                }
                None => (false, Some("Body is not valid JSON".to_string())),
            };
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: msg,
            }
        }

        CompiledAssertion::JsonPathMatches {
            path,
            path_str,
            pattern,
            pattern_str,
        } => {
            let json = get_or_parse_json(&http.body, json_cache);
            let (passed, msg) = match json {
                Some(val) => {
                    let nodes = path.query(val);
                    match nodes.first() {
                        None => (
                            false,
                            Some(format!("JSONPath '{}' matched no nodes", path_str)),
                        ),
                        Some(first) => {
                            let text = json_value_to_string(first);
                            if pattern.is_match(&text) {
                                (true, None)
                            } else {
                                (
                                    false,
                                    Some(format!(
                                        "JSONPath '{}' = \"{}\", does not match /{}/",
                                        path_str, text, pattern_str
                                    )),
                                )
                            }
                        }
                    }
                }
                None => (false, Some("Body is not valid JSON".to_string())),
            };
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: msg,
            }
        }

        CompiledAssertion::HeaderContains { header, value } => {
            let found = http.headers.iter().find(|(k, _)| k == header);
            let passed = match (found, value) {
                (Some((_, hv)), Some(expected)) => hv.contains(expected.as_str()),
                (Some(_), None) => true,
                (None, _) => false,
            };
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    match value {
                        Some(v) => Some(format!(
                            "Header '{}' missing or doesn't contain '{}'",
                            header, v
                        )),
                        None => Some(format!("Header '{}' not found", header)),
                    }
                },
            }
        }

        CompiledAssertion::ResponseTimeLt(threshold) => {
            let passed = http.duration < *threshold;
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!(
                        "Response time {}ms exceeds threshold {}ms",
                        http.duration.as_millis(),
                        threshold.as_millis()
                    ))
                },
            }
        }

        // LDAP assertions against HTTP data -> always fail
        CompiledAssertion::LdapMinEntries(_)
        | CompiledAssertion::LdapExactEntries(_)
        | CompiledAssertion::LdapAttributeContains { .. }
        | CompiledAssertion::LdapBindSucceeds
        | CompiledAssertion::LdapContainsDn { .. } => AssertionResult {
            index,
            name: assertion.display_name(),
            passed: false,
            message: Some("LDAP assertion used with HTTP response".to_string()),
        },
    }
}

fn evaluate_ldap(
    index: usize,
    assertion: &CompiledAssertion,
    ldap: &LdapResponseData,
) -> AssertionResult {
    match assertion {
        CompiledAssertion::LdapMinEntries(min) => {
            let count = ldap.entries.len() as u64;
            let passed = count >= *min;
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!("Expected >= {} entries, got {}", min, count))
                },
            }
        }

        CompiledAssertion::LdapExactEntries(expected) => {
            let count = ldap.entries.len() as u64;
            let passed = count == *expected;
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!(
                        "Expected exactly {} entries, got {}",
                        expected, count
                    ))
                },
            }
        }

        CompiledAssertion::LdapAttributeContains { attribute, value } => {
            let passed = ldap.entries.iter().any(|entry| {
                entry.attributes.iter().any(|(attr, vals)| {
                    attr == attribute && vals.iter().any(|v| v.contains(value.as_str()))
                })
            });
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!(
                        "No entry has attribute '{}' containing '{}'",
                        attribute, value
                    ))
                },
            }
        }

        CompiledAssertion::LdapBindSucceeds => {
            let passed = ldap.result_code == 0;
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!(
                        "LDAP bind failed with result code {}",
                        ldap.result_code
                    ))
                },
            }
        }

        CompiledAssertion::LdapContainsDn { value } => {
            let passed = ldap.entries.iter().any(|entry| entry.dn == *value);
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!("Result set does not contain DN '{}'", value))
                },
            }
        }

        CompiledAssertion::ResponseTimeLt(threshold) => {
            let passed = ldap.duration < *threshold;
            AssertionResult {
                index,
                name: assertion.display_name(),
                passed,
                message: if passed {
                    None
                } else {
                    Some(format!(
                        "Response time {}ms exceeds threshold {}ms",
                        ldap.duration.as_millis(),
                        threshold.as_millis()
                    ))
                },
            }
        }

        // HTTP assertions against LDAP data -> always fail
        _ => AssertionResult {
            index,
            name: assertion.display_name(),
            passed: false,
            message: Some("HTTP assertion used with LDAP response".to_string()),
        },
    }
}

/// Get or lazily parse JSON body. Caches the result so multiple json_path
/// assertions only parse the body once.
fn get_or_parse_json<'a>(
    body: &[u8],
    cache: &'a mut Option<Option<serde_json::Value>>,
) -> Option<&'a serde_json::Value> {
    if cache.is_none() {
        *cache = Some(serde_json::from_slice(body).ok());
    }
    cache.as_ref().unwrap().as_ref()
}

/// Compare two JSON values, treating integer/float comparisons loosely.
fn json_values_equal(actual: &serde_json::Value, expected: &serde_json::Value) -> bool {
    match (actual, expected) {
        (serde_json::Value::Number(a), serde_json::Value::Number(e)) => {
            // Compare as f64 to handle int-vs-float
            match (a.as_f64(), e.as_f64()) {
                (Some(av), Some(ev)) => (av - ev).abs() < f64::EPSILON,
                _ => a == e,
            }
        }
        _ => actual == expected,
    }
}

/// Convert a JSON value to a string for regex matching.
fn json_value_to_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assertion::compile::CompiledAssertionSet;
    use crate::config::schema::{AssertionConfig, AssertionMode, AssertionOptions};
    use std::time::Duration;

    fn make_http_response(status: u16, headers: Vec<(&str, &str)>, body: &str) -> ResponseData {
        ResponseData::Http(HttpResponseData {
            status_code: status,
            headers: headers
                .into_iter()
                .map(|(k, v)| (k.to_lowercase(), v.to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
            duration: Duration::from_millis(50),
        })
    }

    fn make_ldap_response(
        entries: Vec<(&str, Vec<(&str, Vec<&str>)>)>,
        result_code: u32,
    ) -> ResponseData {
        ResponseData::Ldap(LdapResponseData {
            entries: entries
                .into_iter()
                .map(|(dn, attrs)| super::super::LdapEntry {
                    dn: dn.to_string(),
                    attributes: attrs
                        .into_iter()
                        .map(|(k, vs)| {
                            (
                                k.to_string(),
                                vs.into_iter().map(|v| v.to_string()).collect(),
                            )
                        })
                        .collect(),
                })
                .collect(),
            result_code,
            duration: Duration::from_millis(10),
        })
    }

    #[test]
    fn test_status_code_equals_pass() {
        let configs = vec![AssertionConfig::StatusCodeEquals { value: 200 }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();
        let resp = make_http_response(200, vec![], "");
        let result = set.evaluate(&resp);
        assert!(result.passed);
    }

    #[test]
    fn test_status_code_equals_fail() {
        let configs = vec![AssertionConfig::StatusCodeEquals { value: 200 }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();
        let resp = make_http_response(503, vec![], "");
        let result = set.evaluate(&resp);
        assert!(!result.passed);
        assert!(result.results[0].message.as_ref().unwrap().contains("503"));
    }

    #[test]
    fn test_status_code_not_equals() {
        let configs = vec![AssertionConfig::StatusCodeNotEquals { value: 401 }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        let pass = set.evaluate(&make_http_response(200, vec![], ""));
        assert!(pass.passed);

        let fail = set.evaluate(&make_http_response(401, vec![], ""));
        assert!(!fail.passed);
    }

    #[test]
    fn test_status_code_in_range() {
        let configs = vec![AssertionConfig::StatusCodeInRange { min: 200, max: 299 }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(set.evaluate(&make_http_response(200, vec![], "")).passed);
        assert!(set.evaluate(&make_http_response(299, vec![], "")).passed);
        assert!(!set.evaluate(&make_http_response(300, vec![], "")).passed);
    }

    #[test]
    fn test_body_contains() {
        let configs = vec![AssertionConfig::BodyContains {
            value: "alive".into(),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(
            set.evaluate(&make_http_response(200, vec![], "IIQ JAX-RS is alive!"))
                .passed
        );
        assert!(
            !set.evaluate(&make_http_response(200, vec![], "gone"))
                .passed
        );
    }

    #[test]
    fn test_body_not_contains() {
        let configs = vec![AssertionConfig::BodyNotContains {
            value: "error".into(),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(set.evaluate(&make_http_response(200, vec![], "ok")).passed);
        assert!(
            !set.evaluate(&make_http_response(200, vec![], "server error"))
                .passed
        );
    }

    #[test]
    fn test_body_is_valid_json() {
        let configs = vec![AssertionConfig::BodyIsValidJson];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(
            set.evaluate(&make_http_response(200, vec![], r#"{"status":"ok"}"#))
                .passed
        );
        assert!(
            !set.evaluate(&make_http_response(200, vec![], "not json"))
                .passed
        );
    }

    #[test]
    fn test_json_path_exists() {
        let configs = vec![AssertionConfig::JsonPathExists {
            path: "$.status".into(),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(
            set.evaluate(&make_http_response(200, vec![], r#"{"status":"ok"}"#))
                .passed
        );
        assert!(
            !set.evaluate(&make_http_response(200, vec![], r#"{"other":"val"}"#))
                .passed
        );
    }

    #[test]
    fn test_json_path_equals() {
        let configs = vec![AssertionConfig::JsonPathEquals {
            path: "$.status".into(),
            value: toml::Value::String("ok".into()),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(
            set.evaluate(&make_http_response(200, vec![], r#"{"status":"ok"}"#))
                .passed
        );
        assert!(
            !set.evaluate(&make_http_response(200, vec![], r#"{"status":"fail"}"#))
                .passed
        );
    }

    #[test]
    fn test_json_path_equals_numeric() {
        let configs = vec![AssertionConfig::JsonPathEquals {
            path: "$.count".into(),
            value: toml::Value::Integer(42),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(
            set.evaluate(&make_http_response(200, vec![], r#"{"count":42}"#))
                .passed
        );
        assert!(
            !set.evaluate(&make_http_response(200, vec![], r#"{"count":99}"#))
                .passed
        );
    }

    #[test]
    fn test_json_path_matches() {
        let configs = vec![AssertionConfig::JsonPathMatches {
            path: "$.id".into(),
            pattern: r"^\d{3,}$".into(),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(
            set.evaluate(&make_http_response(200, vec![], r#"{"id":"12345"}"#))
                .passed
        );
        assert!(
            !set.evaluate(&make_http_response(200, vec![], r#"{"id":"ab"}"#))
                .passed
        );
    }

    #[test]
    fn test_header_contains() {
        let configs = vec![AssertionConfig::HeaderContains {
            header: "Content-Type".into(),
            value: Some("json".into()),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        let resp = make_http_response(200, vec![("content-type", "application/json")], "");
        assert!(set.evaluate(&resp).passed);

        let resp2 = make_http_response(200, vec![("content-type", "text/html")], "");
        assert!(!set.evaluate(&resp2).passed);
    }

    #[test]
    fn test_header_exists_only() {
        let configs = vec![AssertionConfig::HeaderContains {
            header: "X-Request-Id".into(),
            value: None,
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(
            set.evaluate(&make_http_response(200, vec![("x-request-id", "abc")], ""))
                .passed
        );
        assert!(!set.evaluate(&make_http_response(200, vec![], "")).passed);
    }

    #[test]
    fn test_response_time_lt() {
        let configs = vec![AssertionConfig::ResponseTimeLt {
            value: "100ms".into(),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        // Default test response has duration=50ms, so 100ms threshold should pass
        assert!(set.evaluate(&make_http_response(200, vec![], "")).passed);
    }

    #[test]
    fn test_mode_all() {
        let configs = vec![
            AssertionConfig::StatusCodeEquals { value: 200 },
            AssertionConfig::BodyContains { value: "ok".into() },
        ];
        let options = AssertionOptions {
            mode: AssertionMode::All,
            ..Default::default()
        };
        let set = CompiledAssertionSet::compile(&configs, &options).unwrap();

        // Both pass
        assert!(set.evaluate(&make_http_response(200, vec![], "ok")).passed);
        // One fails
        assert!(
            !set.evaluate(&make_http_response(200, vec![], "nope"))
                .passed
        );
        // Both fail
        assert!(
            !set.evaluate(&make_http_response(500, vec![], "nope"))
                .passed
        );
    }

    #[test]
    fn test_mode_any() {
        let configs = vec![
            AssertionConfig::StatusCodeEquals { value: 200 },
            AssertionConfig::StatusCodeEquals { value: 201 },
        ];
        let options = AssertionOptions {
            mode: AssertionMode::Any,
            ..Default::default()
        };
        let set = CompiledAssertionSet::compile(&configs, &options).unwrap();

        assert!(set.evaluate(&make_http_response(200, vec![], "")).passed);
        assert!(set.evaluate(&make_http_response(201, vec![], "")).passed);
        assert!(!set.evaluate(&make_http_response(500, vec![], "")).passed);
    }

    #[test]
    fn test_ldap_min_entries() {
        let configs = vec![AssertionConfig::LdapMinEntries { value: 2 }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        let resp = make_ldap_response(
            vec![
                ("cn=a,dc=test", vec![("cn", vec!["a"])]),
                ("cn=b,dc=test", vec![("cn", vec!["b"])]),
            ],
            0,
        );
        assert!(set.evaluate(&resp).passed);

        let resp_one = make_ldap_response(vec![("cn=a,dc=test", vec![])], 0);
        assert!(!set.evaluate(&resp_one).passed);
    }

    #[test]
    fn test_ldap_exact_entries() {
        let configs = vec![AssertionConfig::LdapExactEntries { value: 2 }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        let resp_exact = make_ldap_response(
            vec![
                ("cn=a,dc=test", vec![("cn", vec!["a"])]),
                ("cn=b,dc=test", vec![("cn", vec!["b"])]),
            ],
            0,
        );
        assert!(set.evaluate(&resp_exact).passed);

        let resp_fewer = make_ldap_response(vec![("cn=a,dc=test", vec![])], 0);
        assert!(!set.evaluate(&resp_fewer).passed);
        assert!(set.evaluate(&resp_fewer).results[0]
            .message
            .as_ref()
            .unwrap()
            .contains("Expected exactly 2 entries, got 1"));

        let resp_more = make_ldap_response(
            vec![
                ("cn=a,dc=test", vec![]),
                ("cn=b,dc=test", vec![]),
                ("cn=c,dc=test", vec![]),
            ],
            0,
        );
        assert!(!set.evaluate(&resp_more).passed);
    }

    #[test]
    fn test_ldap_attribute_contains() {
        let configs = vec![AssertionConfig::LdapAttributeContains {
            attribute: "mail".into(),
            value: "@example.com".into(),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        let resp = make_ldap_response(
            vec![("cn=test", vec![("mail", vec!["user@example.com"])])],
            0,
        );
        assert!(set.evaluate(&resp).passed);
    }

    #[test]
    fn test_ldap_bind_succeeds() {
        let configs = vec![AssertionConfig::LdapBindSucceeds];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        assert!(set.evaluate(&make_ldap_response(vec![], 0)).passed);
        assert!(!set.evaluate(&make_ldap_response(vec![], 49)).passed); // 49 = invalid credentials
    }

    #[test]
    fn test_ldap_contains_dn() {
        let configs = vec![AssertionConfig::LdapContainsDn {
            value: "cn=admin,dc=test".into(),
        }];
        let set = CompiledAssertionSet::compile(&configs, &AssertionOptions::default()).unwrap();

        let resp = make_ldap_response(vec![("cn=admin,dc=test", vec![])], 0);
        assert!(set.evaluate(&resp).passed);

        let resp2 = make_ldap_response(vec![("cn=other,dc=test", vec![])], 0);
        assert!(!set.evaluate(&resp2).passed);
    }
}
