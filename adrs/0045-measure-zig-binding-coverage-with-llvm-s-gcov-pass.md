---
status: proposed
date: 2027-01-02
decision-makers: ["Project maintainers"]
consulted: []
informed: []
---

# Measure Zig binding coverage with LLVM's gcov pass

## Context and Problem Statement

`alef test --e2e --coverage` should measure every binding (#1297), but Zig has no line coverage option. How should alef
measure the Zig binding package?

## Decision Drivers

* Use only tools that mise or the Rust toolchain already pin.
* A function that no test calls must count as uncovered, not disappear from the total.

## Considered Options

* `kcov` over the test binaries.
* LLVM's gcov pass over Zig's emitted bitcode, linked by Zig with rustup's profile runtime.
* Leave Zig to a hand-written `e2e_coverage` command.

## Decision Outcome

Chosen option: "LLVM's gcov pass over Zig's emitted bitcode", because it needs only Zig and the `llvm-tools` component.

The generated `build.zig` takes `-Dcoverage`. It runs `opt` and `llc` from `llvm-tools` over the bitcode of each test
binary, links the object with `profiler_builtins`, and `llvm-cov gcov` reads the data. Zig compiles only what is
referenced, so one more test binary references every public declaration.

### Consequences

* Good, because no tool is added to a consumer's setup.
* Bad, because the Rust toolchain's LLVM must be able to read the bitcode of Zig's LLVM.
* Bad, because generic functions are not counted, and a registry suite is not measured.

### Confirmation

`zig_coverage_counts_the_binding_and_nothing_when_no_test_reached_it` and
`only_a_local_suite_takes_the_coverage_options`.

## Pros and Cons of the Options

### kcov

* Good, because it needs no change to the build.
* Bad, because it is not in the mise registry and its releases ship no binaries.
* Bad, because it does not list the functions Zig never compiled.

### The gcov pass

* Good, because it works with pinned tools.
* Bad, because it couples two LLVM versions.

### A hand-written command

* Good, because alef owns nothing.
* Bad, because the requirement stays unmet.

## More Information

* Issue #1297
