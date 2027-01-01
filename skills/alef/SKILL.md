---
name: alef
description: "Alef Rust-to-polyglot bindings: alef.toml, READMEs, API/CLI/MCP docs, e2e suites, safe command order, generated-output rules. Use when configuring Alef, running mise run alef:* or e2e:*, bumping versions, or debugging stale output."
license: MIT
metadata:
  author: xberg-io
  version: "1.0"
  repository: https://github.com/xberg-io/alef
---

# Alef

Alef extracts a Rust public API surface and generates language-native bindings,
package scaffolding, type stubs, READMEs, docs, e2e tests, and release metadata
from `alef.toml`.

Use this skill in a repo that uses Alef.

## Core Rules

- Treat Rust source plus `alef.toml` as the source of truth.
- Read the local `alef.toml` before proposing config or generation changes.
- Do not hand-edit Alef-managed generated files except when adopting an existing
  file into Alef management.

## Standard Consumer Workflow

From a repo that uses Alef, read its mise tasks first and use its `alef:*`, README and docs
commands when available. For direct CLI use, this sequence refreshes the configured surfaces:

```bash
alef generate
alef stubs
alef scaffold
alef readme
alef docs
alef verify
```

Use the combined command when a full refresh is expected. `--clean` bypasses the cache;
it does not delete files or authorize overwriting unmanaged seeds. Generation applies
configured formatters automatically; `--strict` fails if a configured formatter is missing:

```bash
alef all --clean
```

Use filters to keep iteration small:

```bash
alef generate --lang python,node
alef docs --output docs/reference
alef test --lang python
alef verify
```

Use `--skip-compile` for source-only generation when the repository builds Swift bridge
artifacts and C headers separately. Use `--skip-snippet-validation` for docs generation before
language artifacts exist; run snippet validation after building them. Both flags report the
work they defer. `alef generate` does not refresh `test_apps/`; use `alef test-apps generate`
or the corresponding repository task.

When testing an unreleased local Alef, use the repo's local-build task or run the alef checkout
in the polyrepo root through Cargo (`../alef` from a root checkout, `../../../alef` from
`.worktrees/<repo>/<name>`):

```bash
cargo run -q --manifest-path <polyrepo-root>/alef/Cargo.toml -- all --clean
```

## Consumer Tasks

Consumer repos wrap these commands in their own tasks, whose names and flags differ by repo and
change over time. List them with `mise tasks ls` and read one before running it; when no task
fits, run the Alef command directly:

- `alef all --clean` regenerates all Alef-managed output. Without `--skip-compile` it also
  compiles the Swift bridge and runs the FFI header gate, so a subagent without build scope must
  pass `--skip-compile` or leave regeneration to the orchestrator.
- `alef verify` checks that generated output is fresh; regeneration does not run it.
- `alef e2e generate`, then `alef test --e2e` (which also runs each language's own suite), is the
  e2e loop.
- `alef test --e2e --coverage`, then `alef coverage [--min N]`, measures the binding packages
  through the e2e suites; CI appends the table to the step summary and uploads `target/coverage/<crate>`.
- `alef build` builds the language bindings; `cargo build` builds the Rust core only.
- `alef fmt` formats generated output.

## Regeneration Is an Audit

- `alef generate`/`all` exit 0 while warning. Capture the log and read every warning (`refusing
  to write`, `Unavailable`, `Unsupported`, `0 files`, suspiciously round counts).
- A handful of files where many were expected, or `Generated 0 files` after a config change, is a
  cache hit: rerun with `--clean` (`alef cache clear` drops `.alef/`). Changing `alef_version`
  does not change the cache key.
- A pre-existing file without an alef marker stays un-owned until `alef adopt <path> --write`;
  `RUST_LOG=alef=debug` shows `refusing to write`.
- Most diffs are `alef:hash:` churn; review `git diff --numstat | awk '$1>2 || $2>2'`.
- `alef verify` content-verifies marked files and files it can byte-compare with a fresh render.
  It lists the rest (create-once seeds, user-owned files) as "present but NOT content-verified"
  and passes them, and a drifted create-once seed (`frozen path(s) DRIFTED`) never fails the
  exit code.
- Never run two `alef snippets check` passes at once in one repo; they share `.alef/snippets`
  session dirs.
- CI's `install-alef` installs the `alef.toml` `alef_version` pin (the newest release only when
  unpinned); a step's `version:` overrides it. Compare the pin with `alef --version`.

## Upgrading To 1.0

- `alef verify` fails on drift by default; `--report-only` opts out. `--exit-code`, `--compile`,
  `--lint` and `--lang` are removed, so consumer tasks and pre-commit hooks must drop them.
- Delete `[workspace.format]`, `[workspace.format_overrides]` and per-crate `format` /
  `format_overrides` from `alef.toml` (poly owns formatting): review `alef migrate`'s preview, then run
  `alef migrate --write` to remove them. Move
  `[crates.readme] config` to inline `[crates.readme.languages.<lang>]` tables.
- `alef e2e generate --registry` is now `alef test-apps generate`.
- Regenerate `schemas/alef.schema.json` with `alef schema` after upgrading.
- Generated bindings changed behaviour: Java/C# write-back methods return the value, Elixir
  defaulted structs are `%Module.Type{}`, Node/WASM/Ruby synchronous methods throw busy while an
  async call holds the handle (a host callback that awaits another async method on the same handle
  still waits behind the first call: ADR 0038), and C-family/JNI callbacks may run on library threads. The CHANGELOG `1.0.0` Migration note lists
  every change.

## Versions

- `Cargo.toml` is the single source of the version. Never hand-edit a binding manifest's version.
- Use the full version task: `version:sync`, `version:bump:{major,minor,patch}` and
  `version:check` (plus `version:set` in some repos). Besides the manifests, it regenerates
  everything derived from the version (generate, stubs, scaffold, readme, test-apps, e2e) and
  syncs the coding-agent plugin pin (`plugin/.ai-rulez/config.plugins.toml` `[plugin].version`).
- `alef sync-versions` alone rewrites only the manifests and leaves the plugin pin and derived
  files behind; that is how releases have been tagged broken. A repo's `alef:sync` task may be
  that narrow command or may delegate to the full sync, so read it before relying on it.

## Config Model

Current Alef configs use:

- `[workspace]` for shared languages, tools, DTO defaults, docs defaults, and
  pipeline defaults.
- `[[crates]]` for each generated package/API surface.
- `[crates.<language>]` or `[workspace.<language>]` for target-specific output,
  package names, feature flags, excludes, and stubs.
- `source_crates` when a facade crate re-exports API from multiple Rust crates.
- `features` when cfg-gated public fields/types must be considered present.

Use `include` for small curated APIs. Use `exclude` for large APIs where most
public items should bind except known internal, generic, trait, or unsupported
items.

### Python package README

```toml
[crates.python]
readme = "README.md"
```

The scaffolded `pyproject.toml` declares `[project] readme`, so the wheel carries the file as its long description.
The path is relative to the Python package directory. Alef neither creates nor changes the file, and the build fails
if it is missing. A `pyproject.toml` you own is not rewritten.

### Python keyword-only options

```toml
[crates.python]
kw_only_options = true
```

With this key every `options.py` dataclass is `kw_only=True`, so a positional call raises `TypeError` instead of
binding values in Rust field order. It is off by default because it breaks positional callers.

### Node 64-bit integers

A Node binding declares Rust `u64` and `usize` as `number`. A result a JavaScript number cannot hold exactly
(above 2^53 and not representable) throws instead of being rounded or wrapped; a host callback is not called with
such an argument.

```toml
[crates.node]
u64_as_bigint = true
```

With this key `u64`, `Option<u64>` and containers of `u64` are `bigint` in `index.d.ts`. Results are always
`bigint`. Inputs accept a `bigint` or a safe-integer `number` and reject negative, overflowing and unsafe values.
The generated `Cargo.toml` enables napi's `napi6` feature, so regenerate the scaffold too. `usize`, `i64` and
durations stay `number`. `u64` inside an untagged enum crosses as serde JSON and keeps napi's own conversion.
The key enables `napi6`, so an integer outside the safe range inside a `serde_json::Value` arrives as `bigint`
although `index.d.ts` types the value `JsonValue`.

### Argument ownership and construction

A WASM export never consumes a class argument, and a Swift call never consumes a `Clone` opaque argument. These
opt-in keys change how generated config types are constructed:

```toml
[crates.wasm]
options_constructors = true # new WasmFooType({ ... }) instead of positional arguments; breaking

[crates.swift]
initializer_defaults = true # FooType() and FooType(oneField: x); arguments default to the Rust default

[crates.php]
constructor_defaults = true # new FooType() and new FooType(oneField: $x); needs serde

[crates.dart]
constructor_defaults = true # FooType(oneField: x); not `const` when a default has no Dart constant
```

All apply to types with a Rust `Default`. A Swift argument whose default is computed by a Rust function stays
required. Dart (FRB style) reads such a default from Rust, so `RustLib.init()` must have run; the `ffi` style keeps
it required.

## Generated Docs, llms.txt, and Skills

Alef can generate docs in this order:

1. API reference docs from extracted Rust API.
2. CLI reference docs from configured Clap sources.
3. MCP reference docs from configured rmcp-style sources.
4. Snippet index and configured snippet validation.
5. Template-rendered `llms.txt`.
6. Template-rendered grouped skills.

Important rules:

- `llms.txt` and skills are template-owned. Missing templates are hard errors.
- Alef should not invent full prose for `llms.txt` or skills.
- Existing unmanaged outputs require explicit `adopt_existing = true`.
- Generated Markdown keeps frontmatter first, then Alef's managed hash marker.
- Warn only for actionable skips: missing configured sources, configured
  extractors discovering nothing, missing configured snippet dirs, or unavailable
  snippet toolchains.

Common docs config shape:

```toml
[workspace.docs]
reference_output = "docs/reference"

[workspace.docs.cli]
sources = ["crates/my-cli/src/main.rs"]

[workspace.docs.mcp]
sources = ["crates/my-lib/src/mcp/server.rs"]

[workspace.docs.llms]
template = "templates/docs/llms.txt.jinja"
output = "docs/llms.txt"
adopt_existing = true

[workspace.docs.skills]
template_dir = "templates/docs/skills"
outputs = [".codex/skills", ".agents/skills", ".claude/skills", ".github/skills"]
adopt_existing = true

[workspace.docs.snippets]
dirs = ["docs/snippets"]
docs_dirs = ["docs"]
required_languages = ["python", "rust"]
validation_level = "syntax"
```

Skill templates default to grouped `api`, `cli`, and `mcp` skills:

```text
templates/docs/skills/
├── api/SKILL.md.jinja
├── cli/SKILL.md.jinja
└── mcp/SKILL.md.jinja
```

## E2E fixtures

`"repeat": 2` makes the generated test call the function twice with the same input and config objects, and applies
the assertions to the second result; use it to catch a binding that consumes a handle. It cannot be combined with an
`error` assertion, a streaming call or an `http` fixture.

`follow_up` lists calls made after the main one, each naming a `[e2e.calls.<name>]` entry with its own `input`,
`config` and `assertions`; for example register a `test_backend` stub, call through it, unregister it and call again.
A `test_backend` stub is still unregistered when the test ends, so unregistering a name that is already gone must
succeed. A call that the target skips, or an HTTP fixture, leaves the fixture out.

`setup` lists `{ "call", "input" }` entries made before the main call. An entry's `cleanup: { "call", "input" }` is
made after everything else, the last entry's first, also when a call or an assertion fails; for example register a
backend, assert on a read-only list call, and unregister the backend. Rust, C# and Go run both, and Ruby runs `setup`
without `cleanup`; other targets leave the fixture out. Rust runs `cleanup` from `Drop`, so its call must not be
async.

Every target that runs fixtures renders `repeat` and `follow_up` (`homebrew` and `php_ext` run none). C, Brew, Gleam and Kotlin (JVM)
have no in-process test backend stub and leave out a sequence that registers one.

## Snippets

Use snippets as maintained examples, not generated filler. Configure validation
instead of silently trusting examples:

- `dirs`: snippet roots.
- `docs_dirs`: docs/template roots to scan for includes.
- `required_languages`: language variants every grouped snippet should have.
- `validation_level`: `syntax`, `typecheck`, `compile`, or `run`.
- `include_base_paths`: paths matching MkDocs snippet include roots.

Unreferenced snippets should normally warn, not fail. Missing references,
missing required language variants, unknown languages, and skip annotations
without reasons should fail.

## Binding crates

Set `[crates.scaffold] publish = false` to write `publish = false` into every binding crate's `Cargo.toml`, so
`cargo publish` cannot upload one by mistake.

## C ABI

`[crates.ffi] stable_exports = ["demo_convert", ...]` names the supported functions by symbol; every other export
is declared `DEMO_INTERNAL` in the header. A program can define that macro (to `__attribute__((deprecated))`, say)
before including the header. Exports of `custom_modules` are hand-written and never marked.

With `abi_version`, the Linux library's SONAME is `lib<name>.so.<abi_version>`: ship that name beside
`lib<name>.so` in any package of your own that a program links against.

Set `[crates.ffi] abi_version` to stamp the header and library with a version that Go, Java and C# check on load.
Zig has no load hook: each call into the library checks it and panics; `checkAbiVersion()` returns it as an error. Raise it on every incompatible ABI change. Branch on `{prefix}_last_error_code()`,
never on the message: 1 conversion, 2 unknown, 3 panic, 4 invalid handle, 5 cancelled, 6 invalid argument,
7 invalid JSON, 100 and up your own `#[alef(error_code = N)]`.

A hand-written plugin host sets the vtable's `struct_size` to `sizeof` the struct. Registration takes ownership of
`user_data` only when it returns 0; otherwise free it yourself.

## Cancellation

Cancelling an async call aborts the Rust future:

- Python: cancel the `asyncio` task or future; no token or option is needed.
- Node: pass an `AbortSignal` as the last argument of an async function or method, after `undefined` for any omitted
  optional parameter; the promise rejects with `signal.reason`.
- Go: pass a cancelled `context.Context`.
- C#: the overload of an async method taking a `CancellationToken` throws `OperationCanceledException`.
- Java: pass a `NativeCancellationToken` and call `cancel()` from another thread; the call throws
  `OperationCancelledException`. `CompletableFuture.cancel()` alone does not stop the Rust work.

Dropping a future does not stop blocking work the core already started. A core with its own token and a
per-call entry point names them, and every host cancellation above then also cancels that token (Python,
Node and the C FFI with the hosts built on it):

```toml
[crates.core_cancellation]
token = "my_crate::CancellationToken" # Default, Clone, cancel()
options = "my_crate::CallOptions" # Default
attach = "with_cancel" # the default: CallOptions::with_cancel(token) -> CallOptions

[crates.core_cancellation.functions]
process = "my_crate::process_with_options" # same parameters as `process`, then &CallOptions
```

Only exported async free functions. The per-call entry point is skipped from extraction
(`#[cfg_attr(alef, alef(skip))]`) and exists under every `cfg` the function does.

## Debugging

Missing type or function:

```bash
alef extract -o /tmp/api.json
jq 'keys' /tmp/api.json
```

Then check:

- Is the source file listed in `sources` or `source_crates`?
- Is the item public and reachable from the configured source?
- Is it excluded in config or with an Alef attribute?
- Does it depend on an unsupported generic, trait object, or external type?
- Does the target language need an FFI layer (`ffi`) or explicit type mapping?

Stale output:

```bash
alef verify
alef diff
alef generate --clean
```

Cache issues:

```bash
alef cache status
alef generate --clean
```

Docs generation issues:

- Confirm template paths are relative to the workspace root.
- Confirm configured CLI/MCP source paths exist.
- Confirm generated outputs have Alef headers or `adopt_existing = true`.
- Use `-v`/`RUST_LOG` when a warning is expected but not visible.
