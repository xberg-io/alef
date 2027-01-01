---
status: accepted
date: 2027-01-01
decision-makers: ["Na'aman Hirschfeld"]
consulted: []
informed: []
supersedes: "0033"
---

# Reject Intel macOS targets

## Context and Problem Statement

[ADR 0033](0033-drop-intel-macos-from-the-generated-default-targets.md) removed Intel macOS from the default target
tables but kept the `mac_intel` key, the triple mapping and explicit per-language lists, so a consumer could still ask
alef to build and publish it. The maintainer decided on 2027-01-01 to remove the support everywhere. What should alef
do with a configuration or command that still names it?

## Decision Drivers

* No output may depend on an Intel macOS artifact that is never built.
* A configuration that only disables Intel macOS must not break.
* Manifests seeded once or only backfilled are not rewritten, so their stale entries have to be named.

## Considered Options

* Keep ADR 0033: defaults only.
* Remove the code and leave a remaining mention to the generic fallbacks.
* Remove the code and reject or warn about every mention.

## Decision Outcome

Chosen option: "Remove the code and reject or warn about every mention", because the generic fallbacks would turn
`darwin-x64` into a Linux package without an error.

Resolving a configuration fails on `mac_intel = true` and on `x86_64-apple-darwin`, or its platform label, in Elixir
NIF targets, component targets and `bundled_on`, the publish language settings and e2e `platform_hashes`. It warns on
`mac_intel = false`, the Node `exclude_platforms` entry and Intel-only `target_dep_overrides`. `--target
x86_64-apple-darwin` fails. `alef publish validate` names leftover entries in Node, Ruby and C# manifests.
`alef-component-runtime`'s `host_target()` returns `None` on an Intel Mac, and the generated Node and Java loaders
name the reason, as the Go and Dart ones already do. `x86_64-apple-ios`, the iOS simulator, is not affected.

### Consequences

* Good, because a stale setting fails before anything is published.
* Bad, because a consumer who still builds Intel macOS themselves cannot use alef for it.
* Bad, because alef commands that stage a host build no longer work on an Intel Mac.

### Confirmation

`src/core/config/intel_macos_tests.rs`, the tests in `src/publish/platform.rs` and
`src/publish/validate_intel_macos_tests.rs`.

## Pros and Cons of the Options

### Keep ADR 0033

* Good, because an explicit list keeps working.
* Bad, because the support is not removed.

### Remove the code without diagnostics

* Good, because it is the smallest change.
* Bad, because a stale setting produces a wrong package or a missing asset at publish time.

## More Information

* [ADR 0033](0033-drop-intel-macos-from-the-generated-default-targets.md)
