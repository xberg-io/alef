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
Nor does a valid hash show that the content is alef's: a whole-tree stamp (`alef sync-versions`, `alef init`) and a run
that finds no hash line both give a hand edit a valid one.

## Decision Drivers

* A file a person wrote, edited or copied is never deleted.
* A fresh clone behaves like a warm checkout.

## Considered Options

* Delete a path only if a committed record lists it with the content it still has
* Delete a path only if a committed record lists it and its `alef:hash:` matches
* Delete every unmodified marked file that no stage produces
* Keep reporting only, through `alef verify`

## Decision Outcome

Chosen option: "Delete a path only if a committed record lists it with the content it still has", because only a record
of what alef wrote where separates an orphan from a copy or an edit.

`alef all` lists the marked files it wrote under the configured languages' output roots in `.alef-outputs.toml`, each
with the hash of its bytes. It deletes a listed file only if, before the run, it was committed without pending changes
and matched that hash, and no generation stage produces it now. A file a run keeps without writing gets a new hash only
if it still matched, or holds what the run renders for it, which for a cache-skipped language takes a second in-memory
generation pass. It deletes nothing under `--crate`, after a failed stage, or
when the record names an extension the binary has not registered. A run no longer re-stamps a file it did not emit
whose hash did not match before the run. A path declared under `[workspace.ownership] user_owned` is never deleted.

### Consequences

* Good, because an orphan is removed on any checkout.
* Good, because a copy, an edited file and a hand-written file are kept.
* Bad, because a backend that wrongly stops emitting a recorded file gets it deleted; git restores it.
* Bad, because a listed file that another tool or command rewrote (a formatter, `alef sync-versions`) is kept until a
  later `alef all` changes its content or it is removed by hand.
* Bad, because files orphaned before the record exists are only reported by `alef verify`.
* Bad, because the consumer has one more file to commit, and pays a second in-memory generation pass when a listed
  file was not emitted.

### Confirmation

`tests/cli_all_fresh_checkout_orphans.rs` runs `alef all` on a clone, commits, runs it again, and asserts the exact
set of deleted files. `src/bin_cli/all_commands/fresh_orphans.rs` holds the conditions.
