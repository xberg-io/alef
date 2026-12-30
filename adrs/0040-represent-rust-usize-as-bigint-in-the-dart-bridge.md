---
status: proposed
date: 2026-12-30
decision-makers: ["Project maintainers"]
consulted: []
informed: []
amends: ["0010"]
---

# Represent Rust usize as BigInt in the Dart bridge

## Context and Problem Statement

ADR 0010 moved `u64` to `BigInt` and left `usize` on the signed `i64` bridge. On a 64-bit target a `usize` above
`i64::MAX`, such as a `usize::MAX` "no limit" value, crossed into Dart as a negative number (#1386).

## Decision Drivers

* Preserve every `usize` value in both directions, and reject what a narrower target cannot hold.
* Keep one rule for signatures, struct mirrors, defaults and fixture values.
* Do not leave a silently wrapping mapping as the default.

## Considered Options

* Map `usize` as `u64` is mapped, for every flutter_rust_bridge consumer.
* Add an opt-in `[crates.dart]` setting and keep `int` by default.
* Keep `int` and fail on values above `i64::MAX`.

## Decision Outcome

Chosen option: "Map `usize` as `u64` is mapped", because it is lossless by default and needs no second mapping in the
backend and the e2e generator. `usize`, `Option<usize>` and containers of `usize` become `BigInt`, `BigInt?` and
BigInt containers. `isize` keeps `int`: it always fits `i64`.

The `dart:ffi` style keeps `usize` as `int`; this decision does not cover it.

### Consequences

* Good, because no `usize` value wraps across the bridge.
* Bad, because every generated Dart signature and class with a `usize` changes, including small counts and limits.
  The migration is the one ADR 0010 gives for `u64`.

### Confirmation

`tests/backends_dart_usize_bigint.rs` checks the generated types and range checks. The ignored test
`actual_emitted_u64_callers_roundtrip_through_frb` round-trips `usize` through a real flutter_rust_bridge build.

## Pros and Cons of the Options

### Map usize as u64 is mapped

* Good, because one predicate decides both types.
* Bad, because it breaks Dart callers.

### Opt-in setting

* Good, because existing callers keep compiling.
* Bad, because the default still loses values, and every Dart type decision has to read the setting.

### Keep int and fail on large values

* Good, because no public type changes.
* Bad, because a valid `usize` such as `usize::MAX` could not cross at all.
