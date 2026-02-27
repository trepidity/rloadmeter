pub mod schema;
pub mod vault_ref;

use schema::{AssertionConfig, ProtocolType, RootConfig};
use std::path::Path;

/// Load and validate a TOML configuration file.
pub fn load_config(path: &Path) -> anyhow::Result<RootConfig> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("Failed to read config file '{}': {}", path.display(), e))?;

    let config: RootConfig = toml::from_str(&content)
        .map_err(|e| anyhow::anyhow!("Failed to parse config file '{}': {}", path.display(), e))?;

    validate_config(&config)?;
    Ok(config)
}

fn validate_config(config: &RootConfig) -> anyhow::Result<()> {
    if config.tests.is_empty() {
        anyhow::bail!("Config must contain at least one [[test]] block");
    }

    for test in &config.tests {
        if test.name.is_empty() {
            anyhow::bail!("Every test must have a non-empty 'name'");
        }

        // Must have either duration or iterations, not both
        match (&test.duration, &test.iterations) {
            (None, None) => {
                anyhow::bail!(
                    "Test '{}': must specify either 'duration' or 'iterations'",
                    test.name
                );
            }
            (Some(_), Some(_)) => {
                anyhow::bail!(
                    "Test '{}': cannot specify both 'duration' and 'iterations'",
                    test.name
                );
            }
            _ => {}
        }

        // Validate duration parses if present
        if let Some(ref d) = test.duration {
            schema::parse_duration_string(d)
                .map_err(|e| anyhow::anyhow!("Test '{}': {}", test.name, e))?;
        }

        // Protocol must match config block
        match test.protocol {
            ProtocolType::Http => {
                if test.http.is_none() {
                    anyhow::bail!(
                        "Test '{}': HTTP protocol requires a [test.http] config block",
                        test.name
                    );
                }
            }
            ProtocolType::Ldap => {
                if test.ldap.is_none() {
                    anyhow::bail!(
                        "Test '{}': LDAP protocol requires a [test.ldap] config block",
                        test.name
                    );
                }
            }
            ProtocolType::Custom => {
                anyhow::bail!(
                    "Test '{}': Custom protocol adapters must be compiled in. \
                     See examples/custom_adapter/ for how to implement one.",
                    test.name
                );
            }
        }

        if test.concurrency == 0 {
            anyhow::bail!("Test '{}': concurrency must be >= 1", test.name);
        }

        // Validate assertion options
        if let Some(threshold) = test.assertion_options.abort_threshold {
            if !(0.0..=1.0).contains(&threshold) {
                anyhow::bail!(
                    "Test '{}': abort_threshold must be between 0.0 and 1.0, got {}",
                    test.name,
                    threshold
                );
            }
        }

        // Validate assertion protocol compatibility
        for (i, assertion) in test.assertions.iter().enumerate() {
            validate_assertion_protocol(&test.name, i, assertion, test.protocol)?;
        }
    }

    Ok(())
}

fn validate_assertion_protocol(
    test_name: &str,
    index: usize,
    assertion: &AssertionConfig,
    protocol: ProtocolType,
) -> anyhow::Result<()> {
    let is_http_assertion = matches!(
        assertion,
        AssertionConfig::StatusCodeEquals { .. }
            | AssertionConfig::StatusCodeNotEquals { .. }
            | AssertionConfig::StatusCodeInRange { .. }
            | AssertionConfig::BodyContains { .. }
            | AssertionConfig::BodyNotContains { .. }
            | AssertionConfig::BodyIsValidJson
            | AssertionConfig::JsonPathExists { .. }
            | AssertionConfig::JsonPathEquals { .. }
            | AssertionConfig::JsonPathMatches { .. }
            | AssertionConfig::HeaderContains { .. }
    );

    let is_ldap_assertion = matches!(
        assertion,
        AssertionConfig::LdapMinEntries { .. }
            | AssertionConfig::LdapExactEntries { .. }
            | AssertionConfig::LdapAttributeContains { .. }
            | AssertionConfig::LdapBindSucceeds
            | AssertionConfig::LdapContainsDn { .. }
    );

    if is_http_assertion && protocol == ProtocolType::Ldap {
        anyhow::bail!(
            "Test '{}': assertion [{}] is an HTTP assertion but protocol is LDAP",
            test_name,
            index
        );
    }
    if is_ldap_assertion && protocol == ProtocolType::Http {
        anyhow::bail!(
            "Test '{}': assertion [{}] is an LDAP assertion but protocol is HTTP",
            test_name,
            index
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_minimal_http_config() {
        let toml_str = r#"
[[test]]
name = "basic-http"
protocol = "http"
duration = "10s"
concurrency = 5

[test.http]
url = "https://example.com"
"#;
        let config: RootConfig = toml::from_str(toml_str).unwrap();
        validate_config(&config).unwrap();
        assert_eq!(config.tests.len(), 1);
        assert_eq!(config.tests[0].name, "basic-http");
        assert_eq!(config.tests[0].concurrency, 5);
    }

    #[test]
    fn test_missing_duration_and_iterations() {
        let toml_str = r#"
[[test]]
name = "bad"
protocol = "http"

[test.http]
url = "https://example.com"
"#;
        let config: RootConfig = toml::from_str(toml_str).unwrap();
        let result = validate_config(&config);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("duration"));
    }

    #[test]
    fn test_http_without_config_block() {
        let toml_str = r#"
[[test]]
name = "bad"
protocol = "http"
duration = "10s"
"#;
        let config: RootConfig = toml::from_str(toml_str).unwrap();
        let result = validate_config(&config);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("[test.http]"));
    }
}
