use std::time::Duration;

use regex::Regex;
use serde_json_path::JsonPath;

use crate::config::schema::{AssertionConfig, AssertionMode, AssertionOptions};

use super::evaluate;
use super::{AssertionSetResult, ResponseData};

/// Pre-compiled assertion. JSONPath and regex are parsed once at startup.
#[derive(Debug)]
pub enum CompiledAssertion {
    // HTTP: Status
    StatusCodeEquals(u16),
    StatusCodeNotEquals(u16),
    StatusCodeInRange {
        min: u16,
        max: u16,
    },
    // HTTP: Body
    BodyContains {
        value: String,
    },
    BodyNotContains {
        value: String,
    },
    BodyIsValidJson,
    // HTTP: JSON
    JsonPathExists {
        path: JsonPath,
        path_str: String,
    },
    JsonPathEquals {
        path: JsonPath,
        path_str: String,
        expected: serde_json::Value,
    },
    JsonPathMatches {
        path: JsonPath,
        path_str: String,
        pattern: Regex,
        pattern_str: String,
    },
    // HTTP: Headers
    HeaderContains {
        header: String,
        value: Option<String>,
    },
    // LDAP
    LdapMinEntries(u64),
    LdapExactEntries(u64),
    LdapAttributeContains {
        attribute: String,
        value: String,
    },
    LdapBindSucceeds,
    LdapContainsDn {
        value: String,
    },
    // General
    ResponseTimeLt(Duration),
}

impl CompiledAssertion {
    /// Human-readable name for display in reports.
    pub fn display_name(&self) -> String {
        match self {
            Self::StatusCodeEquals(v) => format!("status_code_equals({})", v),
            Self::StatusCodeNotEquals(v) => format!("status_code_not_equals({})", v),
            Self::StatusCodeInRange { min, max } => {
                format!("status_code_in_range({}-{})", min, max)
            }
            Self::BodyContains { value } => {
                let truncated = if value.len() > 30 {
                    &value[..30]
                } else {
                    value
                };
                format!("body_contains(\"{}\")", truncated)
            }
            Self::BodyNotContains { value } => {
                let truncated = if value.len() > 30 {
                    &value[..30]
                } else {
                    value
                };
                format!("body_not_contains(\"{}\")", truncated)
            }
            Self::BodyIsValidJson => "body_is_valid_json".to_string(),
            Self::JsonPathExists { path_str, .. } => format!("json_path_exists({})", path_str),
            Self::JsonPathEquals {
                path_str, expected, ..
            } => format!("json_path_equals({}, {})", path_str, expected),
            Self::JsonPathMatches {
                path_str,
                pattern_str,
                ..
            } => format!("json_path_matches({}, /{}/) ", path_str, pattern_str),
            Self::HeaderContains { header, value } => match value {
                Some(v) => format!("header_contains({}: {})", header, v),
                None => format!("header_contains({})", header),
            },
            Self::LdapMinEntries(n) => format!("ldap_min_entries({})", n),
            Self::LdapExactEntries(n) => format!("ldap_exact_entries({})", n),
            Self::LdapAttributeContains { attribute, value } => {
                format!("ldap_attribute_contains({}, {})", attribute, value)
            }
            Self::LdapBindSucceeds => "ldap_bind_succeeds".to_string(),
            Self::LdapContainsDn { value } => format!("ldap_contains_dn({})", value),
            Self::ResponseTimeLt(d) => format!("response_time_lt({}ms)", d.as_millis()),
        }
    }
}

/// A set of pre-compiled assertions with their evaluation mode.
#[derive(Debug)]
pub struct CompiledAssertionSet {
    pub assertions: Vec<(usize, CompiledAssertion)>,
    pub mode: AssertionMode,
}

impl CompiledAssertionSet {
    /// Compile all assertions from config. Called once at startup.
    /// Fails fast on invalid JSONPath, regex, or duration syntax.
    pub fn compile(
        configs: &[AssertionConfig],
        options: &AssertionOptions,
    ) -> anyhow::Result<Self> {
        let mut assertions = Vec::with_capacity(configs.len());

        for (i, config) in configs.iter().enumerate() {
            let compiled =
                compile_single(config).map_err(|e| anyhow::anyhow!("Assertion [{}]: {}", i, e))?;
            assertions.push((i, compiled));
        }

        Ok(Self {
            assertions,
            mode: options.mode,
        })
    }

    /// Evaluate all assertions against a response. Called per-iteration (hot path).
    pub fn evaluate(&self, response: &ResponseData) -> AssertionSetResult {
        evaluate::evaluate_set(self, response)
    }

    pub fn len(&self) -> usize {
        self.assertions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.assertions.is_empty()
    }

    /// Get display names for all assertions (used by stats collector).
    pub fn display_names(&self) -> Vec<String> {
        self.assertions
            .iter()
            .map(|(_, a)| a.display_name())
            .collect()
    }
}

fn compile_single(config: &AssertionConfig) -> anyhow::Result<CompiledAssertion> {
    match config {
        AssertionConfig::StatusCodeEquals { value } => {
            Ok(CompiledAssertion::StatusCodeEquals(*value))
        }
        AssertionConfig::StatusCodeNotEquals { value } => {
            Ok(CompiledAssertion::StatusCodeNotEquals(*value))
        }
        AssertionConfig::StatusCodeInRange { min, max } => {
            if min > max {
                anyhow::bail!(
                    "status_code_in_range: min ({}) must be <= max ({})",
                    min,
                    max
                );
            }
            Ok(CompiledAssertion::StatusCodeInRange {
                min: *min,
                max: *max,
            })
        }
        AssertionConfig::BodyContains { value } => Ok(CompiledAssertion::BodyContains {
            value: value.clone(),
        }),
        AssertionConfig::BodyNotContains { value } => Ok(CompiledAssertion::BodyNotContains {
            value: value.clone(),
        }),
        AssertionConfig::BodyIsValidJson => Ok(CompiledAssertion::BodyIsValidJson),
        AssertionConfig::JsonPathExists { path } => {
            let parsed = JsonPath::parse(path)
                .map_err(|e| anyhow::anyhow!("Invalid JSONPath '{}': {}", path, e))?;
            Ok(CompiledAssertion::JsonPathExists {
                path: parsed,
                path_str: path.clone(),
            })
        }
        AssertionConfig::JsonPathEquals { path, value } => {
            let parsed = JsonPath::parse(path)
                .map_err(|e| anyhow::anyhow!("Invalid JSONPath '{}': {}", path, e))?;
            let json_value = toml_value_to_json(value)?;
            Ok(CompiledAssertion::JsonPathEquals {
                path: parsed,
                path_str: path.clone(),
                expected: json_value,
            })
        }
        AssertionConfig::JsonPathMatches { path, pattern } => {
            let parsed_path = JsonPath::parse(path)
                .map_err(|e| anyhow::anyhow!("Invalid JSONPath '{}': {}", path, e))?;
            let parsed_regex = Regex::new(pattern)
                .map_err(|e| anyhow::anyhow!("Invalid regex '{}': {}", pattern, e))?;
            Ok(CompiledAssertion::JsonPathMatches {
                path: parsed_path,
                path_str: path.clone(),
                pattern: parsed_regex,
                pattern_str: pattern.clone(),
            })
        }
        AssertionConfig::HeaderContains { header, value } => {
            Ok(CompiledAssertion::HeaderContains {
                header: header.to_lowercase(),
                value: value.clone(),
            })
        }
        AssertionConfig::LdapMinEntries { value } => Ok(CompiledAssertion::LdapMinEntries(*value)),
        AssertionConfig::LdapExactEntries { value } => {
            Ok(CompiledAssertion::LdapExactEntries(*value))
        }
        AssertionConfig::LdapAttributeContains { attribute, value } => {
            Ok(CompiledAssertion::LdapAttributeContains {
                attribute: attribute.clone(),
                value: value.clone(),
            })
        }
        AssertionConfig::LdapBindSucceeds => Ok(CompiledAssertion::LdapBindSucceeds),
        AssertionConfig::LdapContainsDn { value } => Ok(CompiledAssertion::LdapContainsDn {
            value: value.clone(),
        }),
        AssertionConfig::ResponseTimeLt { value } => {
            let duration = crate::config::schema::parse_duration_string(value)
                .map_err(|e| anyhow::anyhow!("{}", e))?;
            Ok(CompiledAssertion::ResponseTimeLt(duration))
        }
    }
}

/// Convert a TOML value to a serde_json::Value for JSONPath comparison.
fn toml_value_to_json(v: &toml::Value) -> anyhow::Result<serde_json::Value> {
    match v {
        toml::Value::String(s) => Ok(serde_json::Value::String(s.clone())),
        toml::Value::Integer(i) => Ok(serde_json::json!(*i)),
        toml::Value::Float(f) => Ok(serde_json::json!(*f)),
        toml::Value::Boolean(b) => Ok(serde_json::Value::Bool(*b)),
        toml::Value::Array(arr) => {
            let items: Result<Vec<_>, _> = arr.iter().map(toml_value_to_json).collect();
            Ok(serde_json::Value::Array(items?))
        }
        toml::Value::Table(t) => {
            let mut map = serde_json::Map::new();
            for (k, val) in t {
                map.insert(k.clone(), toml_value_to_json(val)?);
            }
            Ok(serde_json::Value::Object(map))
        }
        toml::Value::Datetime(dt) => Ok(serde_json::Value::String(dt.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::{AssertionMode, AssertionOptions};

    fn default_options() -> AssertionOptions {
        AssertionOptions::default()
    }

    #[test]
    fn test_compile_status_code_equals() {
        let configs = vec![AssertionConfig::StatusCodeEquals { value: 200 }];
        let set = CompiledAssertionSet::compile(&configs, &default_options()).unwrap();
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn test_compile_status_code_in_range_invalid() {
        let configs = vec![AssertionConfig::StatusCodeInRange { min: 500, max: 200 }];
        let result = CompiledAssertionSet::compile(&configs, &default_options());
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("min"));
    }

    #[test]
    fn test_compile_invalid_jsonpath() {
        let configs = vec![AssertionConfig::JsonPathExists {
            path: "[[[invalid".to_string(),
        }];
        let result = CompiledAssertionSet::compile(&configs, &default_options());
        assert!(result.is_err());
    }

    #[test]
    fn test_compile_invalid_regex() {
        let configs = vec![AssertionConfig::JsonPathMatches {
            path: "$.field".to_string(),
            pattern: "[invalid".to_string(),
        }];
        let result = CompiledAssertionSet::compile(&configs, &default_options());
        assert!(result.is_err());
    }

    #[test]
    fn test_compile_invalid_duration() {
        let configs = vec![AssertionConfig::ResponseTimeLt {
            value: "not_a_duration".to_string(),
        }];
        let result = CompiledAssertionSet::compile(&configs, &default_options());
        assert!(result.is_err());
    }

    #[test]
    fn test_compile_valid_duration() {
        let configs = vec![AssertionConfig::ResponseTimeLt {
            value: "500ms".to_string(),
        }];
        let set = CompiledAssertionSet::compile(&configs, &default_options()).unwrap();
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn test_toml_value_to_json() {
        assert_eq!(
            toml_value_to_json(&toml::Value::String("ok".into())).unwrap(),
            serde_json::json!("ok")
        );
        assert_eq!(
            toml_value_to_json(&toml::Value::Integer(42)).unwrap(),
            serde_json::json!(42)
        );
        assert_eq!(
            toml_value_to_json(&toml::Value::Boolean(true)).unwrap(),
            serde_json::json!(true)
        );
        assert_eq!(
            toml_value_to_json(&toml::Value::Float(3.14)).unwrap(),
            serde_json::json!(3.14)
        );
    }

    #[test]
    fn test_compile_all_types() {
        let configs = vec![
            AssertionConfig::StatusCodeEquals { value: 200 },
            AssertionConfig::StatusCodeNotEquals { value: 500 },
            AssertionConfig::StatusCodeInRange { min: 200, max: 299 },
            AssertionConfig::BodyContains {
                value: "hello".into(),
            },
            AssertionConfig::BodyNotContains {
                value: "error".into(),
            },
            AssertionConfig::BodyIsValidJson,
            AssertionConfig::JsonPathExists {
                path: "$.status".into(),
            },
            AssertionConfig::JsonPathEquals {
                path: "$.status".into(),
                value: toml::Value::String("ok".into()),
            },
            AssertionConfig::JsonPathMatches {
                path: "$.id".into(),
                pattern: r"^\d+$".into(),
            },
            AssertionConfig::HeaderContains {
                header: "Content-Type".into(),
                value: Some("json".into()),
            },
            AssertionConfig::ResponseTimeLt { value: "1s".into() },
            AssertionConfig::LdapMinEntries { value: 1 },
            AssertionConfig::LdapExactEntries { value: 5 },
            AssertionConfig::LdapAttributeContains {
                attribute: "mail".into(),
                value: "@example.com".into(),
            },
            AssertionConfig::LdapBindSucceeds,
            AssertionConfig::LdapContainsDn {
                value: "cn=test".into(),
            },
        ];
        let set = CompiledAssertionSet::compile(&configs, &default_options()).unwrap();
        assert_eq!(set.len(), 16);
    }

    #[test]
    fn test_mode_propagated() {
        let configs = vec![AssertionConfig::StatusCodeEquals { value: 200 }];
        let options = AssertionOptions {
            mode: AssertionMode::Any,
            ..Default::default()
        };
        let set = CompiledAssertionSet::compile(&configs, &options).unwrap();
        assert_eq!(set.mode, AssertionMode::Any);
    }
}
