---
status: proposed
date: 2026-12-31
decision-makers: ["Na'aman Hirschfeld"]
consulted: []
informed: []
---

# Run PHP callbacks on their request thread through a pumped dispatcher

## Context and Problem Statement

A PHP value and the engine belong to the thread of the request that created it. A core keeps a
plugin or visitor bridge in a `Send + Sync` trait object and calls it from any thread, so PHP callback
bridges were disabled rather than sending PHP values between threads. How can a core call PHP safely?

## Decision Drivers

* No PHP value may be touched, or dropped, off its request thread.
* A core may call back from its own threads, synchronously or from a future.
* A callback that cannot run must fail with an error, never block.
* A consumer's `php:callbacks` setting must keep its meaning.

## Considered Options

* Keep the objects on the request thread and have it pump callback requests while the call runs elsewhere.
* Hold the PHP value in the bridge with `unsafe impl Send` and reject calls from other threads.
* Keep callbacks disabled.

## Decision Outcome

Chosen option: "Keep the objects on the request thread and pump", because rejecting every other
thread leaves no callback for a core with its own threads or runtime.

* The generated `callbacks` module keeps each object in a thread-local registry. A bridge holds a
  token that is unique in the process and the id of the owning thread.
* While the request holds such objects, a library call runs on a scoped worker thread and the request
  thread serves its callbacks until it completes. A call on the request thread invokes PHP directly.
* A call whose closure or result is not `Send` runs on the request thread and serves no other
  thread. Inside an outer call that does serve, a callback from another thread waits for that call,
  and is refused after five seconds if the request thread is still inside the nested one, which may
  be waiting for it.
* A callback that re-enters a lock held by the call it runs under gets an exception, not a deadlock.
* A callback run directly on a thread that is driving a future runs inside `block_in_place`, so that it
  can call an async binding.
* A callback that no call is serving, including one from a background thread, returns an error.
* Everything is released at request shutdown. Registrations made by the request are removed through
  `unregister_fn`; no PHP code runs then.
* `php:callbacks` stays lifecycle-only. A bridge runs callbacks when PHP is not excluded for it.
  Visitors are supported through `bind_via = "options_field"`.

The callback's error keeps the thrown object in the error source chain, as
[ADR 0031](0031-preserve-host-callback-exceptions-in-rust-error-sources.md) asks.

### Consequences

* Good, because PHP runs on one thread only, checked at run time by the owner thread of each token.
* Good, because plugin and visitor bridges work from core threads and futures.
* Bad, because every library call costs a thread while the request holds a callback object.
* Bad, because a callback cannot switch fibers or change a plugin registry, and streaming iteration
  and methods on returned objects do not serve callbacks from other threads.
* Bad, because a plugin without `unregister_fn` stays registered after its request and fails there.

### Confirmation

`tests/php_callback_bridges_native.rs` builds an extension and drives it from PHP; the CI PHP job runs it.

## Pros and Cons of the Options

### Hold the PHP value and reject other threads

* Good, because it needs no worker thread.
* Bad, because the value is still dropped wherever the core drops the bridge.

### Keep callbacks disabled

* Good, because nothing can go wrong at run time.
* Bad, because PHP users cannot implement plugins or visitors.

## More Information

* [ADR 0034: Poll Ruby and PHP futures on a grown stack of the calling thread](0034-poll-ruby-and-php-futures-on-a-grown-stack-of-the-calling-thread.md):
  while the request holds callback objects, PHP futures are polled on the host stack.
