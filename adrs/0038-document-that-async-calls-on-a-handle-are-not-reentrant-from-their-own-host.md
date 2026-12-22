---
status: proposed
date: 2026-12-22
decision-makers: ["Na'aman Hirschfeld"]
consulted: []
informed: []
amends: ["0037"]
---

# Document that async calls on a handle are not reentrant from their own host callbacks

## Context and Problem Statement

In the Node and wasm bindings, async calls on a handle with `&mut self` methods take turns on a per-handle
mutex held until the call settles. An async method on handle `H` that awaits a host callback, where the
callback starts another async method on `H`, waits for a turn the outer call holds and never settles. Can the
second call fail fast with the "busy" error that ADR 0037 gives synchronous methods?

## Decision Drivers

* An async call that arrives while another is pending must keep queueing: that is the point of the turn.
* The generated code must not hang a host silently where it can say why.
* No state may be added that the host cannot carry across its own callbacks.

## Considered Options

* Document the limitation.
* Fail fast when a call arrives while the handle's turn is held.
* Track the calling chain and fail only reentrant calls.

## Decision Outcome

Chosen option: "Document the limitation", because the second call is indistinguishable from an ordinary
concurrent call that should queue.

### Consequences

* Good, because overlapping async calls on one handle stay serialized on its turn, in no guaranteed order.
* Bad, because a host callback of an async call must not call another async method on the same handle; it
  hangs until the host gives up. Await the outer call first, or give the callback its own handle.

### Confirmation

`tests/backends_async_locked_handle_test.rs` checks that the generated turn is taken once per handle and
before the call; nothing else in the generated source can tell a reentrant call from a concurrent one.

## Pros and Cons of the Options

### Document the limitation

* Good, because queueing semantics stay intact.
* Bad, because the failure is a hang.

### Fail fast when a call arrives while the handle's turn is held

* Good, because it never hangs.
* Bad, because every overlapping async call on a handle, which today queues, would fail.

### Track the calling chain and fail only reentrant calls

* Good, because it separates the two cases.
* Bad, because a JS or wasm host carries no identity from the Rust call into the callback's own calls, so the
  chain cannot be tracked without a host-side context object in every generated signature.
