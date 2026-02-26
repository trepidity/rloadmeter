# rLoadMeter

Config-driven load testing for HTTP and LDAP, powered by [rlt](https://github.com/wfxr/rlt).

## Features

- **TOML configuration** — define tests declaratively, no code required
- **HTTP(S) load testing** — methods, headers, body, TLS, redirects
- **LDAP/LDAPS load testing** — search, bind, compare operations
- **Authentication** — Basic, Bearer, OIDC/OAuth2, SAML (IdP-initiated + cookie replay)
- **Response assertions** — 15 assertion types (status codes, JSON body, JSONPath, headers, LDAP entries, response time)
- **Credential vault** — AES-256-GCM encrypted secrets with `@vault:key` references
- **Live TUI dashboard** — real-time metrics via rlt's terminal UI
- **Template variables** — `{{worker_id}}`, `{{uuid}}`, `{{timestamp}}`, and more for dynamic requests
- **Shell hooks** — run commands before/after each test
- **Trend analysis** — track performance across runs, detect regressions
- **Multi-test execution** — run multiple `[[test]]` blocks concurrently
- **Custom adapters** — implement the `ProtocolAdapter` trait for any protocol

## Quick Start

### Build from source

```sh
cargo build --release
```

The binary is at `target/release/rloadmeter`.

### Run a load test

```sh
rloadmeter run config.toml
```

### Validate config without running

```sh
rloadmeter validate config.toml
```

## Minimal Example

Create `test.toml`:

```toml
[[test]]
name = "simple-http-get"
protocol = "http"
concurrency = 10
duration = "10s"

[test.http]
method = "GET"
url = "https://httpbin.org/get"
headers = { "Accept" = "application/json" }
timeout = "10s"
```

Run it:

```sh
rloadmeter run test.toml
```

## CLI Commands

| Command              | Description                                    |
|----------------------|------------------------------------------------|
| `run <config>`       | Execute load test(s) defined in a TOML file    |
| `validate <config>`  | Validate a config file without running          |
| `vault <subcommand>` | Manage the encrypted credential vault           |
| `report <trend_file>`| Analyze trend data and detect regressions       |

## Documentation

See [MANUAL.md](MANUAL.md) for the complete reference manual covering every configuration option, CLI flag, assertion type, and feature.

## License

MIT OR Apache-2.0
