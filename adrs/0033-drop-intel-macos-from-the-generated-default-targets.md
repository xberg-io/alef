---
status: superseded
superseded-by: "0044"
date: 2026-12-04
decision-makers: ["Na'aman Hirschfeld"]
consulted: []
informed: []
---

# Drop Intel macOS from the generated default targets

## Context and Problem Statement

xberg-io dropped Intel macOS (`x86_64-apple-darwin`) org-wide on 2026-12-04: Microsoft's last x86_64 macOS ONNX Runtime
is 1.23.2 and the org moves to ONNX Runtime 1.24 or newer. Apple Silicon (`aarch64-apple-darwin`) stays, and so do Linux
and Windows x86_64. alef's default target tables still listed Intel macOS, so every generated npm package, Ruby gem,
NuGet package, Dart loader, component matrix, Go cgo preamble and e2e project asked for an asset that is no longer built.
Should the generator keep Intel macOS as a default and make each consumer opt out, or stop generating it?

## Decision Drivers

* One source of truth: the org decision should not be repeated as `mac_intel = false` in every consumer.
* A consumer that still ships Intel macOS must be able to say so.
* [ADR 0021](0021-generate-the-oldest-macos-apple-still-supports.md) already changes generated macOS defaults, and
  agent-conventions ADR 0009 (macOS runners macos-26 only) fixes the macOS runner label.
* A host that is no longer built must fail with a clear error, not a 404 or a silent fallback.

## Considered Options

* Keep the defaults and have each consumer set `mac_intel = false`.
* Remove Intel macOS from the default tables and keep the `mac_intel` toggle and the generic triple mapping.
* Remove Intel macOS everywhere, including the `mac_intel` key and the triple parsing.

## Decision Outcome

Chosen option: "Remove Intel macOS from the default tables and keep the `mac_intel` toggle and the generic triple
mapping", because it gives one source of truth without breaking a consumer that names Intel in an explicit per-language list.

The napi targets, platforms and loader dispatch rows, the npm publish default platforms, the C# published runtime
identifiers, the Ruby cross-compile platforms, the Dart native library patterns, `SUPPORTED_COMPONENT_TARGETS` and
alef's own release matrix (`.github/cli-targets.json`) no longer list Intel macOS. The generated Go cgo preamble,
Dart loader, e2e C# project, e2e C download script and Zig e2e project no longer emit an Intel branch, and the generated
component host detection returns an unsupported-host error on Intel macOS. The Dart loader returns no RID for an Intel
host, which takes its existing unsupported-platform path. The `mac_intel` key, `canonical_target_key`, `csharp_rid`,
`go_java_platform` and the triple parsers stay, so an explicit per-language platform list that names Intel still resolves.
The `[targets]` toggles only filter the defaults: `mac_intel = true` cannot restore an entry the defaults omit, so an
explicit per-language list is the way to name Intel macOS. The Go `cmd/setup` tool and the Dart loader report an
explicit Intel macOS error instead of requesting a missing asset.
`alef-component-runtime`'s `host_target()` is a runtime API and is unchanged. The iOS simulator text is out of scope.

### Consequences

* Good, because every consumer drops Intel macOS on its next regeneration with no config change.
* Good, because the opt-out path stays tested through other target keys.
* Bad, because a consumer that still ships Intel macOS must list it explicitly.
* Bad, because consumers regenerate once and the generated output changes.

### Confirmation

`src/scaffold/tests/python_node.rs`, `src/scaffold/tests/ffi_go_java_ruby.rs`, `src/e2e/codegen/zig/hash.rs` and the
Dart snapshot and `frb_rewrite` tests assert the defaults contain no Intel macOS entry.
`tests/publish_workflow_cli_asset_guard.rs` asserts `cli-targets.json` has none.

## Pros and Cons of the Options

### Keep the defaults and have each consumer set `mac_intel = false`

* Good, because no generator change.
* Bad, because each consumer repeats the org decision, and any one that forgets asks for a missing asset.

### Remove Intel macOS everywhere

* Good, because there is no Intel code left.
* Bad, because an explicit target list naming Intel would stop parsing, and the generic arch mapping also serves other platforms.

## More Information

* [ADR 0021: Generate the oldest macOS Apple still supports](0021-generate-the-oldest-macos-apple-still-supports.md)
