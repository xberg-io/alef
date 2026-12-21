---
status: accepted
date: 2026-12-21
decision-makers: ["Na'aman Hirschfeld"]
consulted: []
informed: []
---

# Throw from synchronous methods while an async call holds the handle

## Context and Problem Statement

A handle with `&mut self` methods is a `std::sync::Mutex` in the Node, wasm and Ruby bindings, and an
async call keeps it locked until it settles. What should a synchronous method on that handle do
meanwhile?

## Decision Drivers

* A Node or wasm synchronous method runs on the thread the pending call may need to settle.
* A Ruby host callback of the pending call may call the method.
* A core type that is not `Sync` must keep compiling.

## Considered Options

* Throw a "busy" error.
* Wait for the lock.
* Require handles to be `Sync` and read them without the lock.

## Decision Outcome

Chosen option: "Throw a busy error", because waiting blocks the event loop or never ends, and reading
without the lock is not possible for a method of a handle that also has `&mut self` methods.

### Consequences

* Good, because no synchronous method blocks, traps or deadlocks on a pending call.
* Bad, because a caller that used to wait, such as a second Ruby thread, now gets an error.
* Bad, because the generated Rust method returns a `Result` even when the core method cannot fail.

### Confirmation

`tests/locked_handle_native.rs` compiles the generated bindings and drives them from Node, wasm and
Ruby; `tests/backends_async_locked_handle_test.rs` checks the emitted source.
