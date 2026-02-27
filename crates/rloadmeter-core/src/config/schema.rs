use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;

/// Root configuration loaded from a TOML file.
#[derive(Debug, Clone, Deserialize)]
pub struct RootConfig {
    pub global: Option<GlobalConfig>,
    #[serde(rename = "test")]
    pub tests: Vec<TestConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GlobalConfig {
    pub vault_file: Option<PathBuf>,
    #[serde(default = "default_log_level")]
    pub log_level: String,
}

fn default_log_level() -> String {
    "info".to_string()
}

/// A single load test definition.
#[derive(Debug, Clone, Deserialize)]
pub struct TestConfig {
    pub name: String,
    pub protocol: ProtocolType,
    #[serde(default = "default_concurrency")]
    pub concurrency: u32,
    /// Duration string, e.g. "30s", "5m". Mutually exclusive with `iterations`.
    pub duration: Option<String>,
    /// Total iterations to run. Mutually exclusive with `duration`.
    pub iterations: Option<u64>,
    #[serde(default)]
    pub warmup: u64,
    /// Max requests per second. Omit for unlimited.
    pub rate: Option<u32>,
    #[serde(default)]
    pub error_handling: ErrorHandling,
    pub auth: Option<AuthConfig>,
    pub http: Option<HttpConfig>,
    pub ldap: Option<LdapConfig>,
    pub hooks: Option<HooksConfig>,
    pub reporting: Option<ReportingConfig>,
    #[serde(default)]
    pub assertions: Vec<AssertionConfig>,
    #[serde(default)]
    pub assertion_options: AssertionOptions,
}

// --- Assertion Config ---

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssertionConfig {
    // HTTP: Status
    StatusCodeEquals {
        value: u16,
    },
    StatusCodeNotEquals {
        value: u16,
    },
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
    // HTTP: JSON (RFC 9535 JSONPath via serde_json_path)
    JsonPathExists {
        path: String,
    },
    JsonPathEquals {
        path: String,
        value: toml::Value,
    },
    JsonPathMatches {
        path: String,
        pattern: String,
    },
    // HTTP: Headers
    HeaderContains {
        header: String,
        value: Option<String>,
    },
    // LDAP
    LdapMinEntries {
        value: u64,
    },
    LdapExactEntries {
        value: u64,
    },
    LdapAttributeContains {
        attribute: String,
        value: String,
    },
    LdapBindSucceeds,
    LdapContainsDn {
        value: String,
    },
    // General
    ResponseTimeLt {
        value: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AssertionMode {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AssertionFailureAction {
    #[default]
    Record,
    Error,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AssertionOptions {
    #[serde(default)]
    pub mode: AssertionMode,
    pub abort_threshold: Option<f64>,
    #[serde(default)]
    pub on_failure: AssertionFailureAction,
    #[serde(default)]
    pub log_failures: bool,
}

fn default_concurrency() -> u32 {
    1
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ProtocolType {
    Http,
    Ldap,
    Custom,
}

#[derive(Debug, Default, Deserialize, Clone)]
#[serde(rename_all = "snake_case")]
pub enum ErrorHandling {
    #[default]
    Continue,
    Abort,
    AbortAfter(u64),
}

// --- Auth Config ---

#[derive(Debug, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AuthConfig {
    Basic {
        username: String,
        password: String,
    },
    Bearer {
        token: String,
    },
    Oidc {
        token_url: String,
        client_id: String,
        client_secret: String,
        #[serde(default)]
        scopes: Vec<String>,
        #[serde(default = "default_oidc_flow")]
        flow: OidcFlow,
        username: Option<String>,
        password: Option<String>,
        #[serde(default = "default_refresh_buffer")]
        token_refresh_buffer: String,
    },
    Saml {
        idp_url: String,
        username: String,
        password: String,
        sp_entity_id: String,
        #[serde(default)]
        relay_state: Option<String>,
    },
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OidcFlow {
    ClientCredentials,
    ResourceOwner,
}

fn default_oidc_flow() -> OidcFlow {
    OidcFlow::ClientCredentials
}

fn default_refresh_buffer() -> String {
    "30s".to_string()
}

// --- HTTP Config ---

#[derive(Debug, Deserialize, Clone)]
pub struct HttpConfig {
    #[serde(default = "default_method")]
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    pub body: Option<String>,
    pub body_file: Option<PathBuf>,
    #[serde(default = "default_timeout")]
    pub timeout: String,
    #[serde(default = "default_true")]
    pub follow_redirects: bool,
    #[serde(default = "default_max_redirects")]
    pub max_redirects: u32,
    pub tls: Option<TlsConfig>,
}

fn default_method() -> String {
    "GET".to_string()
}

fn default_timeout() -> String {
    "30s".to_string()
}

fn default_true() -> bool {
    true
}

fn default_max_redirects() -> u32 {
    10
}

// --- LDAP Config ---

#[derive(Debug, Deserialize, Clone)]
pub struct LdapConfig {
    pub url: String,
    pub operation: LdapOperation,
    pub base_dn: Option<String>,
    pub filter: Option<String>,
    #[serde(default)]
    pub scope: LdapScope,
    #[serde(default)]
    pub attributes: Vec<String>,
    pub size_limit: Option<i32>,
    pub time_limit: Option<String>,
    pub tls: Option<TlsConfig>,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LdapOperation {
    Search,
    Bind,
    Compare,
}

#[derive(Debug, Default, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LdapScope {
    Base,
    One,
    #[default]
    Subtree,
}

// --- Shared TLS Config ---

#[derive(Debug, Deserialize, Clone)]
pub struct TlsConfig {
    #[serde(default = "default_true")]
    pub verify_certificates: bool,
    pub ca_cert: Option<PathBuf>,
    pub client_cert: Option<PathBuf>,
    pub client_key: Option<PathBuf>,
}

// --- Hooks Config ---

#[derive(Debug, Deserialize, Clone)]
pub struct HooksConfig {
    pub pre_test: Option<ShellHook>,
    pub post_test: Option<ShellHook>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ShellHook {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub timeout: Option<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

// --- Reporting Config ---

#[derive(Debug, Deserialize, Clone)]
pub struct ReportingConfig {
    pub output_dir: Option<PathBuf>,
    #[serde(default)]
    pub formats: Vec<ReportFormat>,
    pub trend_file: Option<PathBuf>,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ReportFormat {
    Text,
    Json,
    Csv,
    Html,
}

// --- Utility ---

/// Parse a human-readable duration string like "30s", "5m", "1h" into a Duration.
pub fn parse_duration_string(s: &str) -> Result<std::time::Duration, String> {
    humantime::parse_duration(s).map_err(|e| format!("Invalid duration '{}': {}", s, e))
}
