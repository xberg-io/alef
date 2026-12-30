---
status: proposed
date: 2026-12-30
decision-makers: ["Project maintainers"]
consulted: []
informed: []
---

# Serve TLS from the generated mock server with rcgen and tokio-rustls

## Context and Problem Statement

The generated mock server spoke plain HTTP only, so a fixture about certificate errors had to redirect to a public
host such as `self-signed.badssl.com`, and timed out with it (#1377). Serving TLS locally adds dependencies to the
consumer's generated e2e crate.

## Decision Drivers

* A project that does not ask for TLS gets byte-identical generated output and no new dependency.
* No private key is committed or written to disk, and no client has verification disabled.
* The e2e crate builds on every runner without extra native tools.

## Considered Options

* `rcgen` and `tokio-rustls` with the `ring` provider, opted into by a fixture token.
* A committed test certificate and key.
* The `openssl` command or crate to create the certificate and terminate TLS.
* An `[crates.e2e]` setting instead of a fixture token.

## Decision Outcome

Chosen option: "`rcgen` and `tokio-rustls` with the `ring` provider", because they create the certificate at run time
and need no tool outside Cargo. A fixture that uses `{{mock_tls_origin}}` makes the generated servers depend on both and
listen on TLS. The standalone binary writes the public certificate to `ALEF_MOCK_TLS_CERT_OUT` when that is set, so a
suite can trust it. Each server process needs its own path.

The token is the opt-in because it is needed anyway to name the TLS listener, so no second setting can disagree with
the fixtures. `ring` is chosen over the default `aws-lc-rs` for the server because it needs no CMake or NASM.

### Consequences

* Good, because certificate fixtures need no network.
* Bad, because a project that opts in compiles two more crates and `ring`.
* Bad, because the certificate changes on every start, so a suite that trusts it must read it at run time.

### Confirmation

`src/e2e/codegen/rust/mock_server/tls_tests.rs` checks that output without the token mentions neither crate, and
builds the generated crate and completes verified handshakes against the binary and the in-process server.

## Pros and Cons of the Options

### rcgen and tokio-rustls

* Good, because both are maintained by the rustls project and are pure Rust apart from `ring`.
* Bad, because the server code implements `axum::serve::Listener` itself.

### Committed certificate and key

* Good, because clients could trust a fixed file.
* Bad, because a private key lives in every consumer repository and expires unnoticed.

### openssl

* Good, because it is widely installed.
* Bad, because the command and the headers differ by platform, notably on Windows.

### Configuration setting

* Good, because it is visible in `alef.toml`.
* Bad, because a fixture can use the token while the setting is off.
