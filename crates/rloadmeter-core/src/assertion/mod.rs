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
