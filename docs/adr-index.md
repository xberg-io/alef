# Architecture decision records

alef's decision log is [`adrs/`](../adrs/), in MADR 4 as adrlint generates it; ADR 0000 records the convention.
Organization-wide decisions live in the
[org decision log](https://github.com/xberg-io/agent-conventions/blob/main/docs/adr-index.md) and are cited as
`org ADR-NNNN` instead of restated. This index lives outside `adrs/` because adrlint lints every Markdown file in the
log; add a row in the same change as a new record.

| ADR                                                                                                 | Title                                                                                 | Status     | Date       |
| --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ---------- | ---------- |
| [0000](../adrs/0000-record-architecture-decisions.md)                                               | Record architecture decisions                                                         | accepted   | 2026-10-30 |
| [0001](../adrs/0001-extract-the-rust-api-into-an-ir-with-syn.md)                                    | Extract the Rust API into an IR with syn                                              | accepted   | 2026-04-01 |
| [0002](../adrs/0002-structured-values-cross-the-c-ffi-as-serde-json.md)                             | Structured values cross the C FFI as serde JSON                                       | accepted   | 2026-04-01 |
| [0003](../adrs/0003-file-ownership-by-an-embedded-alef-marker.md)                                   | File ownership by an embedded alef marker                                             | accepted   | 2026-09-26 |
| [0004](../adrs/0004-generated-code-goes-through-minijinja-templates.md)                             | Generated code goes through minijinja templates                                       | accepted   | 2026-05-08 |
| [0005](../adrs/0005-one-root-crate-for-the-generator.md)                                            | One root crate for the generator                                                      | accepted   | 2026-05-23 |
| [0006](../adrs/0006-a-project-agnostic-generator.md)                                                | A project-agnostic generator                                                          | accepted   | 2026-05-27 |
| [0007](../adrs/0007-generational-handles-across-the-c-abi.md)                                       | Generational handles across the C ABI                                                 | accepted   | 2026-08-13 |
| [0008](../adrs/0008-share-immutable-metadata-within-snippet-render-sessions.md)                     | Share immutable metadata within snippet render sessions                               | accepted   | 2026-10-31 |
| [0009](../adrs/0009-publish-source-bound-draft-releases-before-public-promotion.md)                 | Publish source-bound draft releases before public promotion                           | proposed   | 2026-10-31 |
| [0010](../adrs/0010-represent-rust-u64-losslessly-in-the-next-major-dart-api.md)                    | Represent Rust u64 losslessly in the next major Dart API                              | proposed   | 2026-10-31 |
| [0011](../adrs/0011-share-error-variants-without-breaking-existing-client-contracts.md)             | Share error variants without breaking existing client contracts                       | proposed   | 2026-11-01 |
| [0012](../adrs/0012-raise-the-generated-python-minimum.md)                                          | Raise the generated Python minimum                                                    | accepted   | 2026-11-02 |
| [0013](../adrs/0013-inspect-swift-archives-with-the-selected-rust-toolchain-s-llvm.md)              | Inspect Swift archives with the selected Rust toolchain's LLVM                        | accepted   | 2026-11-03 |
| [0014](../adrs/0014-raise-the-generated-minimums-for-the-other-host-languages.md)                   | Raise the generated minimums for the other host languages                             | accepted   | 2026-11-03 |
| [0015](../adrs/0015-abi-and-runtime-stability-policy-for-component-crates.md)                       | ABI and runtime stability policy for component crates                                 | accepted   | 2026-11-03 |
| [0016](../adrs/0016-apply-fixture-client-options-through-configured-json-factories.md)              | Apply fixture client options through configured JSON factories                        | accepted   | 2026-11-03 |
| [0017](../adrs/0017-framed-stdio-transport-for-component-sidecars.md)                               | Framed stdio transport for component sidecars                                         | accepted   | 2026-11-03 |
| [0018](../adrs/0018-go-c-shared-component-producers.md)                                             | Go c-shared component producers                                                       | accepted   | 2026-11-03 |
| [0019](../adrs/0019-scope-borrowed-python-visitor-context-accessors.md)                             | Scope borrowed Python visitor context accessors                                       | proposed   | 2026-11-04 |
| [0020](../adrs/0020-copy-private-field-accessor-values-where-no-lazy-reader-exists.md)              | Copy private-field accessor values where no lazy reader exists                        | proposed   | 2026-11-04 |
| [0021](../adrs/0021-generate-the-oldest-macos-apple-still-supports.md)                              | Generate the oldest macOS Apple still supports                                        | accepted   | 2026-11-06 |
| [0022](../adrs/0022-preserve-swift-opaque-vector-input-ownership.md)                                | Preserve Swift opaque vector input ownership                                          | accepted   | 2026-11-05 |
| [0023](../adrs/0023-executable-component-producers.md)                                              | Executable component producers                                                        | proposed   | 2026-11-06 |
| [0024](../adrs/0024-respawn-stdio-sidecars-after-a-fatal-connection-failure.md)                     | Respawn stdio sidecars after a fatal connection failure                               | accepted   | 2026-11-08 |
| [0025](../adrs/0025-pipeline-binary-frames-over-stdio-sidecar-connections.md)                       | Pipeline binary frames over stdio sidecar connections                                 | proposed   | 2026-11-15 |
| [0026](../adrs/0026-sign-component-archives-in-a-separate-step-without-a-build.md)                  | Sign component archives in a separate step without a build                            | proposed   | 2026-11-15 |
| [0027](../adrs/0027-bind-loaded-component-code-to-the-verified-file.md)                             | Bind loaded component code to the verified file                                       | proposed   | 2026-11-15 |
| [0028](../adrs/0028-start-stdio-sidecars-with-an-allowlisted-environment.md)                        | Start stdio sidecars with an allowlisted environment                                  | proposed   | 2026-11-15 |
| [0029](../adrs/0029-report-infallible-component-method-failures-instead-of-panicking.md)            | Report infallible component method failures instead of panicking                      | proposed   | 2026-11-15 |
| [0031](../adrs/0031-preserve-host-callback-exceptions-in-rust-error-sources.md)                     | Preserve host callback exceptions in Rust error sources                               | proposed   | 2026-11-16 |
| [0032](../adrs/0032-verify-formatter-dependent-outputs-by-structural-surface.md)                    | Verify formatter-dependent outputs by structural surface                              | accepted   | 2026-12-02 |
| [0033](../adrs/0033-drop-intel-macos-from-the-generated-default-targets.md)                         | Drop Intel macOS from the generated default targets                                   | superseded | 2026-12-04 |
| [0034](../adrs/0034-poll-ruby-and-php-futures-on-a-grown-stack-of-the-calling-thread.md)            | Poll Ruby and PHP futures on a grown stack of the calling thread                      | accepted   | 2026-12-21 |
| [0035](../adrs/0035-poll-c-family-and-jni-futures-on-runtime-worker-stacks.md)                      | Poll C-family and JNI futures on runtime worker stacks                                | accepted   | 2026-12-21 |
| [0036](../adrs/0036-poll-c-family-and-jni-futures-on-dedicated-export-threads.md)                   | Poll C-family and JNI futures on dedicated export threads                             | accepted   | 2026-12-21 |
| [0037](../adrs/0037-throw-from-synchronous-methods-while-an-async-call-holds-the-handle.md)         | Throw from synchronous methods while an async call holds the handle                   | accepted   | 2026-12-21 |
| [0038](../adrs/0038-document-that-async-calls-on-a-handle-are-not-reentrant-from-their-own-host.md) | Document that async calls on a handle are not reentrant from their own host callbacks | accepted   | 2026-12-22 |
| [0039](../adrs/0039-signal-the-core-cancellation-token-by-replacing-generated-core-calls.md)        | Signal the core cancellation token by replacing generated core calls                  | proposed   | 2026-12-30 |
| [0040](../adrs/0040-represent-rust-usize-as-bigint-in-the-dart-bridge.md)                           | Represent Rust usize as BigInt in the Dart bridge                                     | proposed   | 2026-12-30 |
| [0042](../adrs/0042-remove-orphaned-outputs-listed-in-a-committed-record.md)                        | Remove orphaned outputs listed in a committed record                                  | proposed   | 2026-12-31 |
| [0043](../adrs/0043-run-php-callbacks-on-their-request-thread-through-a-pumped-dispatcher.md)       | Run PHP callbacks on their request thread through a pumped dispatcher                 | proposed   |
| [0044](../adrs/0044-reject-intel-macos-targets.md)                                                  | Reject Intel macOS targets                                                            | accepted   |
