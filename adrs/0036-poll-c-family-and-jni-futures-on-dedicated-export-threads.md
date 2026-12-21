---
status: proposed
date: 2026-12-21
decision-makers: ["Na'aman Hirschfeld"]
consulted: []
informed: []
amends: ["0035"]
---

# Poll C-family and JNI futures on dedicated export threads

## Context and Problem Statement

ADR 0035 polls each export's future on a thread of the shared runtime's blocking pool. The future takes
further threads from that pool (trait-bridge callbacks, DNS, files), so enough concurrent or re-entrant
calls fill it and deadlock for good. Which threads should poll export futures?

## Decision Drivers

* Waiting exports must not take the threads their futures need.
* A callback that calls back into the library must not deadlock.
* No OS thread per call.

## Considered Options

* An uncapped pool of 16 MiB threads used only by exports: the blocking pool of a second tokio runtime.
* Raise the cap of the shared blocking pool.
* A second pool with a cap.

## Decision Outcome

Chosen option: "An uncapped pool used only by exports", because any cap shared between a waiting call and
the work it waits for can be filled. Tokio's pool reuses idle threads and retires them, so alef emits no
pool of its own. The rest of ADR 0035 stands.

### Consequences

* Good, because exports no longer compete with callbacks, DNS or file work.
* Bad, because each call in flight, nested ones included, holds a thread, so the OS thread limit bounds
  concurrency. A refused first thread aborts the process.
* Bad, because the shared runtime's blocking pool (4096) still bounds callbacks that block while calling
  back into the library and wait for a further thread of that pool.
* Bad, because a call from inside a tokio `LocalSet` on a multi-thread runtime panics, as
  `block_in_place` is forbidden there.

### Confirmation

`tests/backends_ffi_runtime_dispatch_test.rs` compiles the emitted runtime and covers pool exhaustion,
re-entry, a `LocalSet` caller and a large future on a small thread.

## More Information

* [ADR 0035: Poll C-family and JNI futures on runtime worker stacks](0035-poll-c-family-and-jni-futures-on-runtime-worker-stacks.md)
