---
status: accepted
date: 2026-12-21
decision-makers: ["Na'aman Hirschfeld"]
consulted: []
informed: []
---

# Poll C-family and JNI futures on runtime worker stacks

## Context and Problem Statement

The C FFI and JNI bindings drove a future with `block_on` on the host's calling thread. A deep future
overflowed that thread, and a callback that called back into the library panicked. Where should the
future be polled?

## Decision Drivers

* Deep futures must not crash C, Go, Java, C#, Zig or Kotlin hosts.
* A host callback must be able to call back into the library.
* A core future that is not `Send`, or borrows its arguments, must keep compiling.

## Considered Options

* Drive the future on a 16 MiB thread of the runtime's blocking pool while the caller waits.
* Grow a stack on the calling thread with `stacker`, as the Ruby and PHP bindings do.

## Decision Outcome

Chosen option: "Drive the future on a runtime thread", because it fixes both failures. A grown stack on
the calling thread brings the re-entry panic back, and the JVM, Go and .NET check stack bounds on
callbacks, so calling them from such a stack is untested and could crash.

### Consequences

* Good, because deep futures and re-entrant callbacks work.
* Bad, because host callbacks can run on library threads, where the caller's thread-locals are not
  visible. This is a breaking change in 1.0.
* Bad, because each call hands off to another thread.

### Confirmation

`tests/backends_ffi_runtime_dispatch_test.rs` compiles the emitted runtime and covers it, including a
forked child.

## More Information

* [ADR 0034: Poll Ruby and PHP futures on a grown stack of the calling thread](0034-poll-ruby-and-php-futures-on-a-grown-stack-of-the-calling-thread.md)
