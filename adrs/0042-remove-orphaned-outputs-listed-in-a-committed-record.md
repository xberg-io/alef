---
status: proposed
date: 2026-12-31
decision-makers: ["Project maintainers"]
consulted: []
informed: []
amends: ["0003"]
---

# Remove orphaned outputs listed in a committed record

## Context and Problem Statement

The orphan sweep compares a run's outputs with the previous run's manifests under the git-ignored `.alef/`, so a fresh
clone keeps the files of a type that left the generation set (#1487). ADR 0003 makes the marker and the `alef:hash:`
line the proof of ownership, but both travel with a copy of the file, so neither shows that alef wrote a given path.

## Decision Drivers

* A file a person wrote, edited or copied is never deleted.
* A fresh clone behaves like a warm checkout.

## Considered Options

* Delete a path only if a committed record lists it and the file is unmodified
* Delete every unmodified marked file that no stage produces
* Keep reporting only, through `alef verify`

## Decision Outcome

Chosen option: "Delete a path only if a committed record lists it and the file is unmodified", because only a record
of what alef wrote separates an orphan from a copy.

`alef all` adds the marked files it wrote under the configured languages' output roots to `.alef-outputs.toml`. It
deletes a listed file only if, before the run, it was committed without pending changes and its `alef:hash:` matched
its content, and no generation stage produces it now. It deletes nothing under `--crate`, after a failed stage, or
when the record names an extension the binary has not registered. A run no longer re-stamps a file it did not emit
whose hash did not match before the run. A path declared under `[workspace.ownership] user_owned` is never deleted.

### Consequences

* Good, because an orphan is removed on any checkout.
* Good, because a copy, an edited file and a hand-written file are kept.
* Bad, because a backend that wrongly stops emitting a recorded file gets it deleted; git restores it.
* Bad, because files orphaned before the record exists are only reported by `alef verify`.
* Bad, because the consumer has one more file to commit, and pays a second in-memory generation pass when a listed
  file was not emitted.

### Confirmation

`tests/cli_all_fresh_checkout_orphans.rs` runs `alef all` on a clone, commits, runs it again, and asserts the exact
set of deleted files. `src/bin_cli/all_commands/fresh_orphans.rs` holds the conditions.
