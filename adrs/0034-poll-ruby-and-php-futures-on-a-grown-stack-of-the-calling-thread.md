---
status: accepted
date: 2026-12-21
decision-makers: ["Na'aman Hirschfeld"]
consulted: []
informed: []
---

# Poll Ruby and PHP futures on a grown stack of the calling thread

## Context and Problem Statement

The Ruby and PHP bindings drive a future with `block_on`, which polls it on the calling thread. A deep
future overflows a Ruby thread or fiber and a PHP thread or fiber, whatever the runtime's worker stack
size is. Where should the future be polled?

## Decision Drivers

* A core future that is not `Send`, or a call that borrows locals, must keep compiling.
* Ruby and PHP may only be called from their own threads and stacks.
* No OS thread per call.

## Considered Options

* Grow a stack on the calling thread with `stacker` and poll there.
* Spawn the future on the runtime's 16 MiB workers, as the Rustler bindings do.

## Decision Outcome

Chosen option: "Grow a stack on the calling thread", because spawning requires a `Send + 'static`
future, which would stop consumers that compile today from compiling.

### Consequences

* Good, because non-`Send` futures and borrowed arguments work unchanged.
* Bad, because generated Ruby and PHP crates depend on `stacker`.
* Bad, because nothing on the grown stack may call into the VM. PHP rejects such a call with a stack
  size error. Ruby callbacks go to the trait bridge dispatcher, and service entrypoints, whose
  callbacks run on the calling thread, stay on the host stack.

### Confirmation

`tests/scripting_async_runtime_test.rs` compiles the emitted runtimes and drives a deep, non-`Send`
future from a 256 KiB thread and from a forked child.

## More Information

* [ADR 0031: Preserve host callback exceptions in Rust error sources](0031-preserve-host-callback-exceptions-in-rust-error-sources.md)
