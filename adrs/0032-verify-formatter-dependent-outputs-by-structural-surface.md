---
status: accepted
date: 2026-12-02
decision-makers: ["Na'aman Hirschfeld"]
---

# Verify formatter-dependent outputs by structural surface

## Context and Problem Statement

`alef verify` can only byte-compare a generated file when it can reproduce the bytes a formatter leaves on disk. It cannot for Swift's materialized bridge (`packages/swift/Sources/RustBridge/*.swift`) or for Zig sources `alef` runs `zig fmt` over, so both are reported "NOT CHECKED" and a deleted public member still produces a green run (alef#989). A check that cannot be byte-compared must still catch the defect class verify exists for: a generated public declaration disappearing or changing shape.

## Considered Options

* Compare a normalized summary of the public surface between the fresh render and the file on disk.
* Store a per-backend surface manifest at generation time and diff it during verification.
* Only report the unchecked paths and fail them behind a flag.

## Decision Outcome

Chosen option: "Compare a normalized summary of the public surface between the fresh render and the file on disk", because it needs no new generated artifact, works for every formatter-dependent backend the same way, and ignores formatting differences by construction.

For Swift bridge files the fresh render comes from the same swift-bridge build output `MaterializeSwiftBridge` copies from; when that output is absent the path stays explicitly unchecked and names the tool it requires. A structural pass is reported separately from a byte comparison, and an unchecked path is named in the report and in the closing sign-off instead of being hidden behind "All bindings and versions are up to date."

### Consequences

* Good, because deleting a public function from the Swift bridge or a Zig source now fails `alef verify` and names the missing declaration.
* Good, because formatting-only changes still pass, so the check does not become a second formatter.
* Bad, because the extractor understands only Swift and Zig declaration shapes; other formatter-dependent extensions stay unchecked and must say so.
* Bad, because a path whose fresh render is unavailable cannot be checked and remains a counted gap.

### Confirmation

`src/bin_cli/helpers/structural_surface.rs` implements the extractor and comparison; `tests/cli_verify_structural_surface.rs` deletes a Swift bridge member and asserts `alef verify` fails naming it, while a formatting-only edit passes and prints the structural verification.

## More Information

* alef#989
