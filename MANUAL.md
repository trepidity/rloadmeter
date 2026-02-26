# rLoadMeter Reference Manual

## Table of Contents

1. [Overview](#1-overview)
2. [Installation](#2-installation)
3. [CLI Reference](#3-cli-reference)
4. [Configuration Reference](#4-configuration-reference)
5. [Authentication](#5-authentication)
6. [Credential Vault](#6-credential-vault)
7. [Response Assertions](#7-response-assertions)
8. [Template Variables](#8-template-variables)
9. [Multi-Test Execution](#9-multi-test-execution)
10. [Custom Protocol Adapters](#10-custom-protocol-adapters)
11. [Reporting and Trends](#11-reporting-and-trends)
12. [Shell Hooks](#12-shell-hooks)
13. [Examples](#13-examples)

---

## 1. Overview

rLoadMeter is a config-driven load testing tool built in Rust. It wraps the [rlt](https://github.com/wfxr/rlt) benchmarking framework, adding:

- TOML-based test definitions (no code required for built-in protocols)
- HTTP(S) and LDAP/LDAPS protocol adapters
- Authentication providers (Basic, Bearer, OIDC, SAML)
- Response assertions with compile-then-evaluate optimization
- An encrypted credential vault
- Shell hooks, template variables, trend analysis, and multi-test execution

### Architecture

```
TOML Config File
      |
  Config Parser (serde + toml)
      |
  Validated TestConfig
      |
  AdapterFactory + AuthProviderFactory
      |
  DynamicBenchSuite (impl rlt::BenchSuite)
      |
  rlt::cli::run()  -->  TUI + metrics + reporting
```

### Project Structure

rLoadMeter is a Cargo workspace with two crates:

- **`rloadmeter-core`** — library crate containing config parsing, protocol adapters, auth providers, assertions, vault, hooks, and the rlt bridge
- **`rloadmeter-cli`** — binary crate providing the `rloadmeter` CLI

---

## 2. Installation

### Build from source

Requires Rust 1.70+ (2021 edition).

```sh
git clone <repo-url>
cd rLoadMeter
cargo build --release
```

The binary is at `target/release/rloadmeter`.

### Verify installation

```sh
rloadmeter --help
```

---

## 3. CLI Reference

### `rloadmeter run`

Execute load test(s) defined in a TOML config file.

```
rloadmeter run [OPTIONS] <config>
```

**Arguments:**

| Argument   | Description                        |
|------------|------------------------------------|
| `<config>` | Path to the TOML configuration file |

**Options:**

| Flag                          | Description                                                              |
|-------------------------------|--------------------------------------------------------------------------|
| `--vault-password <PASSWORD>` | Vault password (overrides `RLOADMETER_VAULT_PASSWORD` env var)           |
| `--quit-manually`             | Keep the TUI open after the test finishes; press `q` to quit             |

**Example:**

```sh
rloadmeter run tests/api.toml --vault-password mysecret
rloadmeter run tests/api.toml --quit-manually
```

### `rloadmeter validate`

Validate a config file without running any tests. Checks TOML syntax, field types, protocol compatibility, assertion compilation (JSONPath, regex, duration parsing), and config consistency.

```
rloadmeter validate <config>
```

**Arguments:**

| Argument   | Description                        |
|------------|------------------------------------|
| `<config>` | Path to the TOML configuration file |

**Example:**

```sh
rloadmeter validate tests/api.toml
```

### `rloadmeter vault`

Manage the encrypted credential vault.

```
rloadmeter vault <subcommand>
```

All vault subcommands prompt for a password interactively, or use the `RLOADMETER_VAULT_PASSWORD` environment variable if set.

#### `vault create`

Create a new empty vault file.

```
rloadmeter vault create <file>
```

#### `vault add`

Add or update a secret in the vault.

```
rloadmeter vault add [OPTIONS] <file> <key>
```

| Option              | Description                                                  |
|---------------------|--------------------------------------------------------------|
| `--value <VALUE>`   | Secret value. If omitted, prompts interactively (hidden input) |

#### `vault get`

Retrieve and print a secret.

```
rloadmeter vault get <file> <key>
```

#### `vault list`

List all key names in the vault (values are not shown).

```
rloadmeter vault list <file>
```

#### `vault remove`

Remove a secret from the vault.

```
rloadmeter vault remove <file> <key>
```

**Example workflow:**

```sh
rloadmeter vault create secrets.vault
rloadmeter vault add secrets.vault api_password --value "s3cret"
rloadmeter vault add secrets.vault ldap_bind_pw           # prompts for value
rloadmeter vault list secrets.vault
rloadmeter vault get secrets.vault api_password
rloadmeter vault remove secrets.vault api_password
```

### `rloadmeter report`

Analyze a trend data file and detect performance regressions.

```
rloadmeter report [OPTIONS] <trend_file>
```

**Arguments:**

| Argument       | Description                       |
|----------------|-----------------------------------|
| `<trend_file>` | Path to the trend data JSON file  |

**Options:**

| Flag                 | Default | Description                                           |
|----------------------|---------|-------------------------------------------------------|
| `--window <WINDOW>`  | `10`    | Number of entries in the rolling window for regression detection |

Regressions are detected when:
- p99 latency increases by more than 20% compared to the rolling window average
- Requests per second drops by more than 20% compared to the rolling window average

---

## 4. Configuration Reference

rLoadMeter uses TOML configuration files. A config file contains an optional `[global]` section and one or more `[[test]]` blocks.

### `[global]`

Global settings that apply across all tests.

| Field        | Type     | Default  | Description                          |
|--------------|----------|----------|--------------------------------------|
| `vault_file` | `string` | —        | Path to the encrypted credential vault file |
| `log_level`  | `string` | `"info"` | Log level: `trace`, `debug`, `info`, `warn`, `error` |

```toml
[global]
vault_file = "secrets.vault"
log_level = "info"
```

### `[[test]]`

Each `[[test]]` block defines a single load test. Multiple blocks run concurrently (see [Multi-Test Execution](#9-multi-test-execution)).

| Field            | Type     | Default      | Description                                              |
|------------------|----------|--------------|----------------------------------------------------------|
| `name`           | `string` | *(required)* | Test name (used in output and reporting)                 |
| `protocol`       | `string` | *(required)* | Protocol: `"http"`, `"ldap"`, or `"custom"`              |
| `concurrency`    | `u32`    | `1`          | Number of concurrent workers                             |
| `duration`       | `string` | —            | Test duration (e.g. `"30s"`, `"5m"`). Mutually exclusive with `iterations` |
| `iterations`     | `u64`    | —            | Total iterations to run. Mutually exclusive with `duration` |
| `warmup`         | `u64`    | `0`          | Number of warmup iterations before measurement begins    |
| `rate`           | `u32`    | —            | Max requests per second (omit for unlimited)             |
| `error_handling` | `string` | `"continue"` | `"continue"`, `"abort"`, or `"abort_after:<N>"` (abort after N errors) |

```toml
[[test]]
name = "api-health"
protocol = "http"
concurrency = 50
duration = "60s"
warmup = 5
rate = 500
error_handling = "continue"
```

### `[test.http]`

HTTP(S) request configuration. Required when `protocol = "http"`.

| Field              | Type              | Default  | Description                                      |
|--------------------|-------------------|----------|--------------------------------------------------|
| `method`           | `string`          | `"GET"`  | HTTP method: `GET`, `POST`, `PUT`, `DELETE`, etc. |
| `url`              | `string`          | *(required)* | Target URL. Supports [template variables](#8-template-variables) |
| `headers`          | `map<string, string>` | `{}`  | Request headers. Values support template variables |
| `body`             | `string`          | —        | Request body. Supports template variables         |
| `body_file`        | `string`          | —        | Path to a file whose contents are used as the body |
| `timeout`          | `string`          | `"30s"`  | Request timeout (e.g. `"10s"`, `"500ms"`)         |
| `follow_redirects` | `bool`            | `true`   | Follow HTTP redirects                             |
| `max_redirects`    | `u32`             | `10`     | Maximum number of redirects to follow             |
| `tls`              | `TlsConfig`       | —        | TLS settings (see below)                          |

```toml
[test.http]
method = "POST"
url = "https://api.example.com/v2/data"
headers = { "Content-Type" = "application/json", "Accept" = "application/json" }
body = '{"query": "test", "worker": "{{worker_id}}"}'
timeout = "15s"
follow_redirects = true
max_redirects = 5
```

### `[test.ldap]`

LDAP/LDAPS configuration. Required when `protocol = "ldap"`.

| Field         | Type           | Default      | Description                                              |
|---------------|----------------|--------------|----------------------------------------------------------|
| `url`         | `string`       | *(required)* | LDAP URL (`ldap://` or `ldaps://` for TLS)               |
| `operation`   | `string`       | `"search"`   | Operation: `"search"`, `"bind"`, or `"compare"`          |
| `base_dn`     | `string`       | —            | Base DN for search operations                            |
| `filter`      | `string`       | —            | LDAP search filter (e.g. `"(uid=testuser*)"`)            |
| `scope`       | `string`       | `"subtree"`  | Search scope: `"base"`, `"one"`, or `"subtree"`          |
| `attributes`  | `[string]`     | `[]`         | Attributes to return from search                         |
| `size_limit`  | `i32`          | —            | Maximum entries to return                                |
| `time_limit`  | `string`       | —            | Server-side time limit (e.g. `"10s"`)                    |
| `tls`         | `TlsConfig`    | —            | TLS settings (see below)                                 |

```toml
[test.ldap]
url = "ldaps://ldap.example.com:636"
operation = "search"
base_dn = "ou=people,dc=example,dc=com"
filter = "(uid=testuser*)"
scope = "subtree"
attributes = ["cn", "mail", "uid"]
size_limit = 100
```

### TLS Configuration

TLS settings can be specified under `[test.http.tls]` or `[test.ldap.tls]`.

| Field                  | Type     | Default | Description                                        |
|------------------------|----------|---------|----------------------------------------------------|
| `verify_certificates`  | `bool`   | `true`  | Verify server TLS certificates                     |
| `ca_cert`              | `string` | —       | Path to custom CA certificate (PEM)                |
| `client_cert`          | `string` | —       | Path to client certificate for mTLS (PEM)          |
| `client_key`           | `string` | —       | Path to client private key for mTLS (PEM)          |

```toml
[test.http.tls]
verify_certificates = true
ca_cert = "/path/to/ca.pem"
client_cert = "/path/to/client.pem"
client_key = "/path/to/client-key.pem"
```

### `[test.auth]`

Authentication configuration. See [Authentication](#5-authentication) for details on each type.

| Field  | Type     | Description                                       |
|--------|----------|---------------------------------------------------|
| `type` | `string` | Auth type: `"basic"`, `"bearer"`, `"oidc"`, `"saml"` |

Additional fields depend on the `type`. See the [Authentication](#5-authentication) section.

### `[test.hooks]`

Shell hooks run before and/or after test execution. See [Shell Hooks](#12-shell-hooks).

| Field       | Type        | Description                    |
|-------------|-------------|--------------------------------|
| `pre_test`  | `ShellHook` | Command to run before the test |
| `post_test` | `ShellHook` | Command to run after the test  |

Each hook has:

| Field     | Type              | Default | Description                                      |
|-----------|-------------------|---------|--------------------------------------------------|
| `command` | `string`          | *(required)* | Shell command to execute                    |
| `args`    | `[string]`        | `[]`    | Command arguments                                |
| `timeout` | `string`          | `"60s"` | Maximum execution time                           |
| `env`     | `map<string, string>` | `{}` | Additional environment variables                |

```toml
[test.hooks]
pre_test = { command = "sh", args = ["-c", "echo Starting test"], timeout = "10s" }
post_test = { command = "./cleanup.sh", env = { "DB_HOST" = "localhost" } }
```

### `[test.reporting]`

Reporting output configuration.

| Field        | Type       | Default | Description                                    |
|--------------|------------|---------|------------------------------------------------|
| `output_dir` | `string`   | —       | Directory for report files                     |
| `formats`    | `[string]` | `[]`    | Output formats: `"text"`, `"json"`, `"csv"`, `"html"` |
| `trend_file` | `string`   | —       | Path to JSON trend file (appended after each run) |

```toml
[test.reporting]
output_dir = "./reports"
formats = ["json", "csv", "html"]
trend_file = "./trend.json"
```

### `[test.assertion_options]`

Controls how assertions are evaluated. See [Response Assertions](#7-response-assertions).

| Field             | Type     | Default    | Description                                                  |
|-------------------|----------|------------|--------------------------------------------------------------|
| `mode`            | `string` | `"all"`    | `"all"` = every assertion must pass; `"any"` = at least one  |
| `abort_threshold` | `f64`    | —          | Abort test if failure ratio exceeds this (0.0–1.0)           |
| `on_failure`      | `string` | `"record"` | `"record"` = count in stats; `"error"` = treat as hard error |

### `[[test.assertions]]`

Assertion definitions. See [Response Assertions](#7-response-assertions) for all 15 types.

---

## 5. Authentication

Authentication is configured in the `[test.auth]` section. The auth context is shared across all workers via `Arc<RwLock<AuthContext>>`.

### Basic Auth

Encodes `username:password` as Base64 in the `Authorization` header. For LDAP tests, also sets the bind DN and password.

| Field      | Type     | Description                                         |
|------------|----------|-----------------------------------------------------|
| `type`     | `string` | `"basic"`                                            |
| `username` | `string` | Username (or bind DN for LDAP)                       |
| `password` | `string` | Password. Supports `@vault:key` references           |

```toml
[test.auth]
type = "basic"
username = "loadtest-user"
password = "@vault:api_password"
```

### Bearer Token

Injects a static token in the `Authorization: Bearer <token>` header.

| Field   | Type     | Description                              |
|---------|----------|------------------------------------------|
| `type`  | `string` | `"bearer"`                                |
| `token` | `string` | Bearer token. Supports `@vault:key` references |

```toml
[test.auth]
type = "bearer"
token = "@vault:api_token"
```

### OIDC / OAuth2

Acquires tokens via OAuth2 flows with automatic background refresh before expiry.

| Field                  | Type       | Default                | Description                                      |
|------------------------|------------|------------------------|--------------------------------------------------|
| `type`                 | `string`   | `"oidc"`               |                                                  |
| `token_url`            | `string`   | *(required)*           | OAuth2 token endpoint URL                        |
| `client_id`            | `string`   | *(required)*           | OAuth2 client ID                                 |
| `client_secret`        | `string`   | *(required)*           | Client secret. Supports `@vault:key`             |
| `scopes`               | `[string]` | `[]`                   | OAuth2 scopes to request                         |
| `flow`                 | `string`   | `"client_credentials"` | `"client_credentials"` or `"resource_owner"`     |
| `username`             | `string`   | —                      | Required for `resource_owner` flow               |
| `password`             | `string`   | —                      | Required for `resource_owner` flow. Supports `@vault:key` |
| `token_refresh_buffer` | `string`   | `"30s"`                | Refresh token this long before expiry            |

```toml
[test.auth]
type = "oidc"
token_url = "https://auth.example.com/oauth/token"
client_id = "loadtest-client"
client_secret = "@vault:oidc_secret"
scopes = ["read", "write"]
flow = "client_credentials"
token_refresh_buffer = "30s"
```

### SAML (IdP-Initiated + Cookie Replay)

Posts credentials to the SAML IdP, follows the SAMLResponse redirect to the SP's ACS endpoint, and captures session cookies for replay on subsequent requests.

| Field          | Type     | Description                                         |
|----------------|----------|-----------------------------------------------------|
| `type`         | `string` | `"saml"`                                             |
| `idp_url`      | `string` | IdP login URL                                        |
| `username`     | `string` | IdP username                                         |
| `password`     | `string` | IdP password. Supports `@vault:key`                  |
| `sp_entity_id` | `string` | Service Provider entity ID                           |
| `relay_state`  | `string` | Optional relay state parameter                       |

```toml
[test.auth]
type = "saml"
idp_url = "https://idp.example.com/saml/login"
username = "loadtest-user"
password = "@vault:saml_password"
sp_entity_id = "https://app.example.com/saml/metadata"
```

---

## 6. Credential Vault

The credential vault provides encrypted storage for secrets (passwords, tokens, keys) that can be referenced from TOML configs using `@vault:key` syntax.

### How it works

1. **Create** a vault file
2. **Add** secrets by key name
3. **Reference** secrets in config with `@vault:key_name`
4. At runtime, rLoadMeter prompts for the vault password (once), decrypts the vault, and resolves all `@vault:` references before starting tests

### Encryption

- **Key derivation**: Argon2id (64 MiB memory, 3 iterations, 4 lanes)
- **Encryption**: AES-256-GCM authenticated encryption
- **File format**: Binary with `RLMVAULT` magic header

### Vault file format

```
Bytes    Field
0..8     Magic: "RLMVAULT"
8..9     Version: 1
9..25    Salt (16 bytes)
25..37   Nonce (12 bytes)
37..41   Ciphertext length (u32 LE)
41..N    Ciphertext + GCM authentication tag
```

### Workflow

```sh
# Create a new vault
rloadmeter vault create secrets.vault

# Add secrets
rloadmeter vault add secrets.vault api_password --value "s3cret"
rloadmeter vault add secrets.vault ldap_bind_pw  # prompts for value

# List keys
rloadmeter vault list secrets.vault

# Reference in config
# password = "@vault:api_password"

# Run with vault
rloadmeter run config.toml
# (prompts for vault password)

# Or provide password via env var (for CI/CD)
RLOADMETER_VAULT_PASSWORD=masterpass rloadmeter run config.toml

# Or via CLI flag
rloadmeter run config.toml --vault-password masterpass
```

### Config integration

Any string value in `[test.auth]` that starts with `@vault:` is resolved against the vault at startup:

```toml
[global]
vault_file = "secrets.vault"

[test.auth]
type = "basic"
username = "loadtest"
password = "@vault:api_password"   # resolved from vault
```

---

## 7. Response Assertions

Assertions validate every iteration's response against user-defined checks. They use a **compile-then-evaluate** pattern: TOML config is parsed once at startup into pre-compiled objects (JSONPath expressions, regexes, duration thresholds), avoiding re-parsing on the hot path.

### How assertions work

1. **Compile phase** (startup): assertion configs are parsed and compiled. Invalid JSONPath, regex, or duration strings cause immediate failure. Run `rloadmeter validate` to check without running tests.
2. **Capture phase** (per-iteration): when assertions are configured, adapters capture full response data (body, headers, LDAP entries). When no assertions are configured, this capture is skipped for zero overhead.
3. **Evaluate phase** (per-iteration): compiled assertions evaluate against the captured response data.
4. **Record phase** (per-iteration): results are recorded in lock-free atomic counters.

### Status mapping

| Scenario | rlt Status | Notes |
|----------|-----------|-------|
| No assertions configured, HTTP 2xx | `success(code)` | Normal success |
| No assertions configured, HTTP 4xx/5xx | `client_error(code)` / `server_error(code)` | Normal error |
| All assertions pass | `success(actual_status)` | Success |
| Assertion fails, `on_failure = "record"` | `client_error(0)` | Code 0 = assertion failure (never a real HTTP status) |
| Assertion fails, `on_failure = "error"` | Error in `error_dist` | Hard error |

### Assertion options

```toml
[test.assertion_options]
mode = "all"               # "all" (default) = every assertion must pass
                           # "any" = at least one must pass
abort_threshold = 0.10     # Abort if >10% of iterations fail (0.0-1.0; omit = never abort)
on_failure = "record"      # "record" (default) = count in stats
                           # "error" = treat as hard error
```

### All 15 assertion types

#### HTTP Status Assertions

**`status_code_equals`** — Exact status code match.

```toml
[[test.assertions]]
type = "status_code_equals"
value = 200
```

**`status_code_not_equals`** — Status code is NOT this value.

```toml
[[test.assertions]]
type = "status_code_not_equals"
value = 401
```

**`status_code_in_range`** — Status code is within range (inclusive).

```toml
[[test.assertions]]
type = "status_code_in_range"
min = 200
max = 299
```

#### HTTP Body Assertions

**`body_contains`** — Body contains the given substring.

```toml
[[test.assertions]]
type = "body_contains"
value = "success"
```

**`body_not_contains`** — Body does NOT contain the given substring.

```toml
[[test.assertions]]
type = "body_not_contains"
value = "error"
```

**`body_is_valid_json`** — Body parses as valid JSON.

```toml
[[test.assertions]]
type = "body_is_valid_json"
```

#### HTTP JSON Assertions

JSON assertions use [RFC 9535 JSONPath](https://www.rfc-editor.org/rfc/rfc9535) syntax via the `serde_json_path` crate.

**`json_path_exists`** — JSONPath query matches at least one node.

```toml
[[test.assertions]]
type = "json_path_exists"
path = "$.data.items[*]"
```

**`json_path_equals`** — JSONPath node equals the given value. The `value` field preserves native TOML types (string, integer, float, boolean), so `value = 42` matches JSON number `42`, not string `"42"`.

```toml
[[test.assertions]]
type = "json_path_equals"
path = "$.status"
value = "ok"

# Integer comparison
[[test.assertions]]
type = "json_path_equals"
path = "$.count"
value = 10

# Boolean comparison
[[test.assertions]]
type = "json_path_equals"
path = "$.active"
value = true
```

**`json_path_matches`** — JSONPath node value matches a regex pattern.

```toml
[[test.assertions]]
type = "json_path_matches"
path = "$.email"
pattern = "^[a-zA-Z0-9._%+-]+@example\\.com$"
```

#### HTTP Header Assertions

**`header_contains`** — Header exists and optionally contains a substring. Header names are matched case-insensitively.

```toml
# Check header exists
[[test.assertions]]
type = "header_contains"
header = "content-type"

# Check header contains value
[[test.assertions]]
type = "header_contains"
header = "content-type"
value = "application/json"
```

#### LDAP Assertions

**`ldap_min_entries`** — Search returns at least N entries.

```toml
[[test.assertions]]
type = "ldap_min_entries"
value = 1
```

**`ldap_attribute_contains`** — Any entry has an attribute containing the given value.

```toml
[[test.assertions]]
type = "ldap_attribute_contains"
attribute = "mail"
value = "@example.com"
```

**`ldap_bind_succeeds`** — Bind operation completed without LDAP error.

```toml
[[test.assertions]]
type = "ldap_bind_succeeds"
```

**`ldap_contains_dn`** — Result set contains an entry with this DN.

```toml
[[test.assertions]]
type = "ldap_contains_dn"
value = "uid=testuser,ou=people,dc=example,dc=com"
```

#### General Assertions

**`response_time_lt`** — Response duration is less than the threshold. Works with both HTTP and LDAP.

```toml
[[test.assertions]]
type = "response_time_lt"
value = "500ms"
```

Duration values support `ms`, `s`, `m`, `h` suffixes (parsed by the `humantime` crate).

### Post-test assertion report

After the test completes, an assertion summary is printed to stderr:

```
--- Assertion Results ---
Overall: 9847/10000 iterations passed (1.5% failure rate)
  [0] status_code_equals(200): 12/10000 failed (0.1%)
      Example: Expected status 200, got 503
  [4] response_time_lt(500ms): 141/10000 failed (1.4%)
      Example: Response time 612ms exceeds threshold 500ms
```

Up to 20 failure samples are captured per assertion (mutex-protected), while the main counters use lock-free atomics for minimal hot-path overhead.

---

## 8. Template Variables

Template variables enable dynamic per-iteration parameterization. They are substituted into the URL, headers, and body of HTTP requests before each iteration.

### Available variables

| Variable           | Type  | Description                                              |
|--------------------|-------|----------------------------------------------------------|
| `{{worker_id}}`    | `u32` | Worker identifier (0-based)                              |
| `{{worker_seq}}`   | `u64` | Per-worker sequence number (incremented each iteration)  |
| `{{runner_seq}}`   | `u64` | Global sequence number across all workers                |
| `{{timestamp}}`    | `i64` | Current Unix timestamp in milliseconds                   |
| `{{uuid}}`         | `string` | Unique UUID v4 per iteration (36 characters)          |

### Example

```toml
[test.http]
method = "POST"
url = "https://api.example.com/items/{{worker_seq}}"
headers = { "X-Request-ID" = "{{uuid}}", "X-Worker" = "{{worker_id}}" }
body = '{"id": "{{uuid}}", "timestamp": {{timestamp}}}'
```

With 4 workers, each worker gets its own `worker_id` (0–3) and independently incrementing `worker_seq`. The `runner_seq` increments globally across all workers. Each iteration gets a fresh `uuid` and `timestamp`.

---

## 9. Multi-Test Execution

A single config file can define multiple `[[test]]` blocks. When more than one test is defined, rLoadMeter runs them concurrently using a `tokio::JoinSet`.

```toml
[[test]]
name = "api-health"
protocol = "http"
concurrency = 20
duration = "60s"

[test.http]
method = "GET"
url = "https://api.example.com/health"

[[test]]
name = "ldap-lookup"
protocol = "ldap"
concurrency = 10
duration = "60s"

[test.ldap]
url = "ldaps://ldap.example.com:636"
operation = "search"
base_dn = "ou=people,dc=example,dc=com"
filter = "(uid=testuser*)"
scope = "subtree"
```

Each test gets its own independent rlt runner with separate workers, metrics, and assertions. Multi-test mode runs rlt in `--quiet` mode and produces a combined report.

---

## 10. Custom Protocol Adapters

For protocols not built in (HTTP, LDAP), you can implement the `ProtocolAdapter` trait in Rust and build your own binary.

### The ProtocolAdapter trait

```rust
use async_trait::async_trait;
use rloadmeter_core::adapter::{AdapterResult, ProtocolAdapter};
use rlt::IterInfo;

#[async_trait]
pub trait ProtocolAdapter: Clone + Send + Sync + 'static {
    type WorkerState: Send + 'static;

    /// Protocol name for reporting.
    fn protocol_name(&self) -> &str;

    /// Whether to capture full response data for assertions.
    fn capture_response_data(&self) -> bool;

    /// Called once per worker at startup.
    async fn setup_worker(&self, worker_id: u32) -> anyhow::Result<Self::WorkerState>;

    /// Called on every iteration. This is the hot path.
    async fn execute(
        &self,
        state: &mut Self::WorkerState,
        info: &IterInfo,
    ) -> anyhow::Result<AdapterResult>;

    /// Called once per worker at shutdown. Optional.
    async fn teardown_worker(&self, _state: Self::WorkerState) -> anyhow::Result<()> {
        Ok(())
    }
}
```

### AdapterResult

```rust
pub struct AdapterResult {
    pub duration: Duration,               // Measured latency
    pub bytes: u64,                       // Bytes transferred
    pub items: u64,                       // Logical items processed
    pub response_data: Option<ResponseData>,  // For assertions (None when not needed)
}
```

### Example: Echo adapter

See [`examples/custom_adapter/src/main.rs`](examples/custom_adapter/src/main.rs) for a complete example:

```rust
use std::time::Duration;
use async_trait::async_trait;
use rloadmeter_core::adapter::{AdapterResult, ProtocolAdapter};
use rlt::IterInfo;

#[derive(Clone)]
struct EchoAdapter {
    message: String,
}

struct EchoWorkerState {
    worker_id: u32,
}

#[async_trait]
impl ProtocolAdapter for EchoAdapter {
    type WorkerState = EchoWorkerState;

    fn protocol_name(&self) -> &str { "echo" }
    fn capture_response_data(&self) -> bool { false }

    async fn setup_worker(&self, worker_id: u32) -> anyhow::Result<Self::WorkerState> {
        Ok(EchoWorkerState { worker_id })
    }

    async fn execute(
        &self,
        state: &mut Self::WorkerState,
        _info: &IterInfo,
    ) -> anyhow::Result<AdapterResult> {
        let start = tokio::time::Instant::now();

        // Your custom protocol logic here
        tokio::time::sleep(Duration::from_micros(100)).await;

        Ok(AdapterResult {
            duration: start.elapsed(),
            bytes: self.message.len() as u64,
            items: 1,
            response_data: None,
        })
    }

    async fn teardown_worker(&self, state: Self::WorkerState) -> anyhow::Result<()> {
        println!("Worker {} shutting down", state.worker_id);
        Ok(())
    }
}
```

### Building a custom adapter

1. Create a new Rust project and add `rloadmeter-core` as a dependency
2. Implement the `ProtocolAdapter` trait for your protocol
3. Use `rloadmeter-core`'s adapter registry to type-erase the adapter
4. Run via `rlt::cli::run()`

---

## 11. Reporting and Trends

### Built-in reporting (via rlt)

rlt provides:
- **Live TUI** — real-time metrics dashboard during test execution
- **Text report** — summary printed after the test
- **JSON output** — machine-readable results

### Extended reporting

rLoadMeter adds:
- **Assertion report** — per-assertion pass/fail counts and failure samples (see [Response Assertions](#7-response-assertions))
- **CSV export** — tabular assertion data
- **HTML export** — self-contained HTML page with Chart.js visualization
- **Trend analysis** — cross-run performance tracking

### Trend analysis

When `trend_file` is configured, rLoadMeter appends a summary entry after each run:

```toml
[test.reporting]
trend_file = "./trend.json"
```

Each entry records:
- Timestamp (RFC 3339)
- Test name
- Total iterations and duration
- Average, p50, and p99 latency
- Success rate and requests per second

Use `rloadmeter report` to analyze the trend file:

```sh
rloadmeter report trend.json --window 10
```

Regressions are flagged when (compared to the rolling window average):
- p99 latency increases by more than 20%
- Requests per second drops by more than 20%

---

## 12. Shell Hooks

Hooks run shell commands at specific points in the test lifecycle.

### Hook phases

| Phase       | When it runs                     |
|-------------|----------------------------------|
| `pre_test`  | Before the test starts           |
| `post_test` | After the test completes         |

### Environment variables

Hooks receive these environment variables automatically:

| Variable                  | Description                      |
|---------------------------|----------------------------------|
| `RLOADMETER_TEST_NAME`   | Name of the test being run       |
| `RLOADMETER_HOOK_PHASE`  | `"pre_test"` or `"post_test"`   |

Plus any custom variables defined in the `env` map.

### Configuration

```toml
[test.hooks]
pre_test = { command = "sh", args = ["-c", "echo Starting $RLOADMETER_TEST_NAME"], timeout = "10s" }
post_test = { command = "./scripts/cleanup.sh", env = { "DB_HOST" = "localhost" }, timeout = "30s" }
```

### Behavior

- Commands are executed via `sh -c "<command> <args>"`
- Default timeout is 60 seconds
- Non-zero exit codes cause the hook to fail (and the test to abort)

---

## 13. Examples

Example configurations are in [`examples/configs/`](examples/configs/):

| File | Description |
|------|-------------|
| [`http_basic.toml`](examples/configs/http_basic.toml) | Simple HTTP GET request |
| [`http_basic_auth.toml`](examples/configs/http_basic_auth.toml) | HTTP with Basic auth and assertions |
| [`http_oidc.toml`](examples/configs/http_oidc.toml) | HTTP with OIDC auth, rate limiting, and assertions |
| [`http_with_assertions.toml`](examples/configs/http_with_assertions.toml) | Comprehensive HTTP assertion examples |
| [`jsonplaceholder_comments.toml`](examples/configs/jsonplaceholder_comments.toml) | JSON API with JSONPath assertions |
| [`jsonplaceholder_tui_demo.toml`](examples/configs/jsonplaceholder_tui_demo.toml) | Template variables with live TUI demo |
| [`ldap_search.toml`](examples/configs/ldap_search.toml) | LDAP search with assertions |
| [`ldap_freeipa.toml`](examples/configs/ldap_freeipa.toml) | Multi-test LDAP against FreeIPA |
| [`multi_protocol.toml`](examples/configs/multi_protocol.toml) | Concurrent HTTP + LDAP tests |

A custom adapter example is in [`examples/custom_adapter/`](examples/custom_adapter/).
