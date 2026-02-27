pub mod compile;
pub mod evaluate;
pub mod stats;

use std::time::Duration;

/// Result of evaluating a single assertion against a response.
#[derive(Debug, Clone)]
pub struct AssertionResult {
    pub index: usize,
    pub name: String,
    pub passed: bool,
    pub message: Option<String>,
}

/// Result of evaluating all assertions in a set.
#[derive(Debug, Clone)]
pub struct AssertionSetResult {
    pub results: Vec<AssertionResult>,
    pub passed: bool,
}

/// HTTP response data captured for assertion evaluation.
#[derive(Debug, Clone)]
pub struct HttpResponseData {
    pub status_code: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub duration: Duration,
}

/// LDAP response data captured for assertion evaluation.
#[derive(Debug, Clone)]
pub struct LdapResponseData {
    pub entries: Vec<LdapEntry>,
    pub result_code: u32,
    pub duration: Duration,
}

#[derive(Debug, Clone)]
pub struct LdapEntry {
    pub dn: String,
    pub attributes: Vec<(String, Vec<String>)>,
}

/// Protocol-specific response data for assertion evaluation.
#[derive(Debug, Clone)]
pub enum ResponseData {
    Http(HttpResponseData),
    Ldap(LdapResponseData),
}

impl ResponseData {
    /// One-line summary for failure logging. Body truncated to 200 bytes.
    pub fn summary(&self) -> String {
        match self {
            ResponseData::Http(http) => {
                let body_preview = String::from_utf8_lossy(&http.body[..http.body.len().min(200)]);
                format!(
                    "status={}, duration={}ms, body[..200]=\"{}\"",
                    http.status_code,
                    http.duration.as_millis(),
                    body_preview.escape_default(),
                )
            }
            ResponseData::Ldap(ldap) => {
                format!(
                    "result_code={}, entries={}, duration={}ms",
                    ldap.result_code,
                    ldap.entries.len(),
                    ldap.duration.as_millis(),
                )
            }
        }
    }
}
