---
status: proposed
date: 2026-12-30
decision-makers: []
consulted: []
informed: []
---

# Signal the core cancellation token by replacing generated core calls

## Context and Problem Statement

A host cancellation drops the Rust future of the call. Blocking work the core has already started does not
stop for that; a core that can stop it takes its own token through a second, per-call entry point that the
bindings do not expose. How should generated bindings reach it?

## Decision Drivers

* Python, Node and every C FFI host must signal the token, from one mechanism.
* The generator names no consumer type or function (ADR 0006).
* A configured function that would not signal the token must fail generation.

## Considered Options

* Replace the configured calls in the generated Rust with a macro that owns the token.
* Pass the token from each emitter that spells a call.
* Give each host's cancellation primitive its own path to the core token.

## Decision Outcome

Chosen option: "Replace the configured calls", because a token that cancels when its call is dropped covers
every host cancellation at once, and one replacement per binding file covers every emitter.

### Consequences

* Good, because asyncio, `AbortSignal` and the FFI cancel token need no change of their own.
* Good, because a call that returns leaves its token alone.
* Bad, because the replacement reads generated source: a call spelled other than as the function's core path
  is missed. Generation fails when a function has no call at all, not when only some are missed.
* Bad, because only exported async free functions are covered, not methods or streams.

### Confirmation

`tests/core_cancellation_native.rs` (ignored; needs the host toolchains) requires native work on its own
thread to see the token in Python, Node, Java and C#. `src/codegen/core_cancellation/tests.rs` covers the
replacement and the refused configurations.

## Pros and Cons of the Options

### Replace the configured calls in the generated Rust

* Good, because one function serves every backend and emitter.
* Bad, because it depends on how calls are spelled.

### Pass the token from each emitter

* Good, because nothing is matched in text.
* Bad, because the free-function emitters of three backends and their trait bridge variants each need it.

### A path per host primitive

* Good, because nothing is dropped-future specific.
* Bad, because it repeats the mechanism per host and Python has no primitive to pass.
