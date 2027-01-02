//! Centralized third-party dependency version strings for code generation.
//!
//! This module consolidates all hardcoded version strings used in scaffold and e2e
//! code generation. Each const that should be auto-bumped by Renovate carries a
//! marker comment on the line directly above it:
//! `// renovate: datasource=... depName=...`
//!
//! The regex customManager in `renovate.json` matches those markers against the
//! adjacent `pub const NAME: &str = "..."` and keeps the version fresh so
//! regenerated bindings ship current dependencies.
//!
//! When adding a new version: choose the appropriate submodule based on package ecosystem,
//! add the renovate marker (if the value is a single auto-bumpable version/range for a real
//! registry package), and use the const in templates. Consts without a marker (toolchain
//! targets, language/engine constraints, compound strings, `>= x and < y` ranges, and
//! artifacts hosted on non-default registries) are tracked manually.

pub mod npm {
    // ~keep No `renovate:` marker: this is an engines FLOOR, not a dependency pin. Bumping it
    // automatically would drop support for a Node line consumers may still target, which is a
    // policy decision rather than a freshness one.
    pub const NODE_ENGINE: &str = ">= 22";

    // renovate: datasource=npm depName=@napi-rs/cli
    pub const NAPI_RS_CLI_DEVDEPS: &str = "^3.13.0";

    // renovate: datasource=npm depName=@napi-rs/cli
    pub const NAPI_RS_CLI_CRATE: &str = "^3.13.0";

    // renovate: datasource=npm depName=typescript
    pub const TYPESCRIPT: &str = "^7.1.2";

    // renovate: datasource=npm depName=vitest
    pub const VITEST: &str = "^5.1.2";

    // ~keep `@vitest/coverage-v8` ships one release per vitest core release and declares an
    // exact-match peerDependency on that same version (npm rejects installing a mismatched
    // pair), so this const is tracked with its own Renovate marker but must always carry the
    // identical value to VITEST above -- if a Renovate run ever bumps one without the other,
    // realign them by hand before merging rather than letting the pair drift apart.
    // renovate: datasource=npm depName=@vitest/coverage-v8
    pub const VITEST_COVERAGE_V8: &str = "^5.1.2";

    // renovate: datasource=npm depName=@types/node
    pub const TYPES_NODE: &str = "^26.6.12";

    /// Filename `napi build` writes its own auto-derived type declarations to.
    ///
    /// Must never be `index.d.ts`: alef's node backend hand-derives its own
    /// `index.d.ts` (unions, doc comments, the `alef:hash:` provenance line) into the
    /// crate directory, and `napi build`'s `--dts` output defaults to the crate's
    /// `package.json` `"types"` field, which is also `index.d.ts`. Left unpinned, every
    /// `napi build` invocation — the default node build step, `alef publish`, and the
    /// scaffolded `npm run build` — silently overwrites alef's canonical type
    /// declarations with napi-rs's own, discarding the provenance header alef relies on
    /// to detect staleness.
    pub const NAPI_AUTO_DTS_FILENAME: &str = "index.native.d.ts";

    // renovate: datasource=npm depName=rollup
    pub const ROLLUP: &str = "^5.2.1";

    // renovate: datasource=npm depName=vite-plugin-top-level-await
    pub const VITE_PLUGIN_TOP_LEVEL_AWAIT: &str = "^1.6.0";

    // renovate: datasource=npm depName=vite-plugin-wasm
    pub const VITE_PLUGIN_WASM: &str = "^3.6.0";
}

pub mod golang {
    // renovate: datasource=github-tags depName=stretchr/testify
    pub const TESTIFY: &str = "v1.12.1";
}

pub mod cargo {
    // renovate: datasource=crate depName=tracing
    pub const TRACING: &str = "0.1";

    // renovate: datasource=crate depName=napi
    pub const NAPI: &str = "3";

    // renovate: datasource=crate depName=napi-derive
    pub const NAPI_DERIVE: &str = "3";

    // renovate: datasource=crate depName=napi-build
    pub const NAPI_BUILD: &str = "2";

    // ~keep PyO3 and pyo3-async-runtimes must use matching minors because they share
    // ~keep the pyo3-python native link.
    // renovate: datasource=crate depName=pyo3
    pub const PYO3: &str = "0.30";

    // renovate: datasource=crate depName=pyo3-async-runtimes
    pub const PYO3_ASYNC_RUNTIMES: &str = "0.30";

    // renovate: datasource=crate depName=magnus
    pub const MAGNUS: &str = "0.10";

    // ~keep The FLOOR is the guard, not a ceiling. 0.9.128 shipped a mingw sysroot bug, and the
    // constraint used to cap BELOW it (`>=0.9, <0.9.128`), which also locked every consumer out
    // of every later fix. 0.9.130 is the current release and is above the broken window, so
    // flooring there excludes 0.9.128/0.9.129 while leaving the 0.9.x line open. Keep this in
    // lockstep with `gem::RB_SYS` -- the crate and the gem are two names for the same dependency
    // and a consumer that resolves different versions for them will not build.
    // renovate: datasource=crate depName=rb-sys
    pub const RB_SYS: &str = ">=0.9.130, <0.10";

    // renovate: datasource=crate depName=ext-php-rs
    pub const EXT_PHP_RS: &str = "0.17.4";

    // renovate: datasource=crate depName=js-sys
    pub const JS_SYS: &str = "0.3";

    // renovate: datasource=crate depName=wasm-bindgen
    pub const WASM_BINDGEN: &str = "0.2";

    // renovate: datasource=crate depName=wasm-bindgen-futures
    pub const WASM_BINDGEN_FUTURES: &str = "0.4";

    // renovate: datasource=crate depName=futures
    pub const FUTURES: &str = "0.3";

    // renovate: datasource=crate depName=futures-util
    pub const FUTURES_UTIL: &str = "0.3";

    // renovate: datasource=crate depName=serde-wasm-bindgen
    pub const SERDE_WASM_BINDGEN: &str = "0.6";

    // renovate: datasource=crate depName=cbindgen
    pub const CBINDGEN: &str = "0.29";

    // renovate: datasource=crate depName=tempfile
    pub const TEMPFILE: &str = "3";

    // renovate: datasource=crate depName=rustler
    pub const RUSTLER: &str = "0.39";

    // renovate: datasource=crate depName=async-trait
    pub const ASYNC_TRAIT: &str = "0.1";

    // Hoisted out of `scaffold::languages::jni`, where it sat as an inline `"0.22"`. Only
    // this file is in `renovate.json`'s `managerFilePatterns`, so a version literal written
    // anywhere else is bumped by nothing and drifts behind the ecosystem for as long as it
    // stays there -- which is how consumers on 0.23 came to be handed 0.22 on every regen.
    // Every other Cargo literal still inlined in a scaffolder has the same defect latent in
    // it; the floor in `scaffold::version_floor` is what keeps a stale one from being
    // destructive, not this hoist. The prose has to sit *above* the marker: the
    // `customManager` regex requires the marker line to be followed directly by the
    // `pub const`, so a comment wedged between the two silently un-tracks the entry. ~keep
    // renovate: datasource=crate depName=base64
    pub const BASE64: &str = "0.23";

    // renovate: datasource=crate depName=jni
    pub const JNI: &str = "0.22";

    // renovate: datasource=crate depName=extendr-api
    pub const EXTENDR_API: &str = "0.9";

    // renovate: datasource=crate depName=axum
    pub const AXUM: &str = "0.8";

    // ~keep Hoisted out of `e2e/codegen/rust/cargo_toml.rs`, which inlined `"20"`. The e2e
    // crate links the consumer's own crates, so an axum-test major behind theirs put two
    // `tungstenite` majors in one lockfile and made `CloseFrame` two distinct types -- a
    // hard `E0308` in the consumer's *source*, from a literal in a scaffolder.
    // renovate: datasource=crate depName=axum-test
    pub const AXUM_TEST: &str = "21";

    // renovate: datasource=crate depName=bytes
    pub const BYTES: &str = "1";

    // renovate: datasource=crate depName=ahash
    pub const AHASH: &str = "0.8";

    // renovate: datasource=crate depName=stacker
    pub const STACKER: &str = "0.1";

    // renovate: datasource=crate depName=libc
    pub const LIBC: &str = "0.2";

    // renovate: datasource=crate depName=anyhow
    pub const ANYHOW: &str = "1";

    // ~keep The three entries below are emitted with an `=` requirement, and that operator is
    // load-bearing: a `[patch.crates-io]` with no path/git is a no-op cargo rejects outright, so
    // direct `=` dependencies are the only way to hold a consumer's NIF tree on one chosen
    // allocator version. Fourteen Elixir NIF matrix cells and the Hex publish failed before it.
    //
    // They track the brotli 9.x line (brotli 9.1 wants alloc-no-stdlib >=3.0.0,<4,
    // alloc-stdlib >=0.3.0,<0.4, brotli-decompressor >=6.2,<7), because that is the brotli a
    // consumer's own crates depend on directly. A brotli 8.0.x copy is ALSO present in such a
    // tree -- every published `compression-codecs` still requires `brotli ^8`, so anything
    // reaching brotli through tower-http/async-compression drags it in -- but the two majors
    // coexist happily, each resolving its own allocator major. The `=` pin selects a version
    // within the line it names; it does not, and cannot, collapse the two.
    //
    // Do not "fix" these to the 8.x line to match the transitive copy: that pins the older major
    // while the direct dependency stays on 9.x, which is the wrong way round. Moving the line is
    // a deliberate brotli-major decision, and
    // `tests/scaffold_elixir_nif_cargo_patch_test.rs` spells the versions out so the move is
    // never silent.
    // renovate: datasource=crate depName=alloc-no-stdlib
    pub const ALLOC_NO_STDLIB: &str = "3.0.0";

    // renovate: datasource=crate depName=alloc-stdlib
    pub const ALLOC_STDLIB: &str = "0.3.0";

    // renovate: datasource=crate depName=brotli-decompressor
    pub const BROTLI_DECOMPRESSOR: &str = "6.4.2";

    // renovate: datasource=crate depName=tokio-stream
    pub const TOKIO_STREAM: &str = "0.1";

    // renovate: datasource=crate depName=walkdir
    pub const WALKDIR: &str = "3";

    /// gzip encoder for the generated mock server, so a fixture declaring
    /// `content-encoding: gzip` is served a genuinely encoded body. ~keep
    // renovate: datasource=crate depName=flate2
    pub const FLATE2: &str = "1";

    /// brotli encoder for the generated mock server, so a fixture declaring
    /// `content-encoding: br` is served a genuinely encoded body rather than
    /// aborting the server. Tracks the 9.x line for the reason spelled out above
    /// the allocator trio: 9.x is what a consumer's own crates depend on directly,
    /// and the transitive 8.0.x copy pulled in through compression-codecs coexists
    /// with it rather than replacing it. ~keep
    // renovate: datasource=crate depName=brotli
    pub const BROTLI: &str = "9";

    /// Certificate generation and TLS for the generated mock server, emitted only for projects whose
    /// fixtures use `{{mock_tls_origin}}`. ~keep
    // renovate: datasource=crate depName=rcgen
    pub const RCGEN: &str = "0.14";

    // renovate: datasource=crate depName=tokio-rustls
    pub const TOKIO_RUSTLS: &str = "0.26";

    // renovate: datasource=crate depName=tower-http
    pub const TOWER_HTTP: &str = "0.7";

    // renovate: datasource=crate depName=serde
    pub const SERDE: &str = "1";

    // renovate: datasource=crate depName=serde_json
    pub const SERDE_JSON: &str = "1";

    // renovate: datasource=crate depName=tokio
    pub const TOKIO: &str = "1";
    /// Runtime features the generated FFI and PHP crates use. Tokio's `full` set is avoided: it enables
    /// `parking_lot`, whose global wait queue survives `fork()` and hangs forked children on glibc.
    pub const TOKIO_FEATURES: &str = r#""rt", "rt-multi-thread", "sync", "time", "macros""#;

    // renovate: datasource=crate depName=flutter_rust_bridge
    pub const FLUTTER_RUST_BRIDGE: &str = "2.13.0";

    // renovate: datasource=crate depName=swift-bridge
    pub const SWIFT_BRIDGE: &str = "0.1.59";

    // renovate: datasource=crate depName=swift-bridge-build
    pub const SWIFT_BRIDGE_BUILD: &str = "0.1.59";
}

pub mod pypi {
    // ~keep No `renovate:` marker: this is a compound range, and Renovate's regex custom manager
    // derives no range strategy for one, so the entry would be tracked and never updated -- the
    // same limitation documented on `gem`'s constraints. The floor admits every 1.x at build time.
    pub const MATURIN_BUILD_REQUIRES: &str = "maturin>=1.17,<2.0";

    // Floor raised from >=1.2.0 in response to alef issue #457: pyrefly 1.2.0 and 1.2.1 report
    // zero errors for an open (non-PEP-728) kwargs `TypedDict` unpacked with `**helper(...)` even
    // under `preset = "strict"` -- confirmed empirically by running both versions against the
    // sabotaged fixture in `backends::pyo3::kwarg_unpack_tests` -- while `[open-unpacking]` fires
    // correctly from 1.3.0 onward. A floor below 1.3.0 lets a generated package's own
    // `pyrefly>=X` dev dependency resolve a version that silently cannot see this defect class.
    //
    // ~keep This prose sits ABOVE the marker, never between it and the const: renovate.json's
    // customManager regex requires `// renovate: ...` to be followed immediately by the
    // `pub const` line (`\s*\n\s*pub const`), so an interposed comment silently unhooks the
    // dependency from Renovate. `tests/template_versions_renovate_coverage.rs` caught exactly
    // that when this comment was first written in the wrong place.
    // renovate: datasource=pypi depName=pyrefly
    pub const PYREFLY: &str = ">=1.5.3";

    // renovate: datasource=pypi depName=pytest
    pub const PYTEST: &str = ">=9.2";

    // renovate: datasource=pypi depName=pytest-asyncio
    pub const PYTEST_ASYNCIO: &str = ">=1.5";

    // renovate: datasource=pypi depName=pytest-cov
    pub const PYTEST_COV: &str = ">=7.1";

    // renovate: datasource=pypi depName=pytest-timeout
    pub const PYTEST_TIMEOUT: &str = ">=2.4";

    // renovate: datasource=pypi depName=setuptools
    pub const SETUPTOOLS: &str = ">=84.2";
}

pub mod gem {
    // Ruby gems are pinned as pessimistic (`~>`) constraints. Renovate's regex
    // custom manager cannot bump these: it derives no range strategy for a
    // custom-manager range, and the `ruby` versioning then emits an
    // "Unsupported range strategy" warning and computes no update. They are
    // tracked manually here — the `~>` floors already admit newer releases at
    // `bundle install`. (Other ecosystems whose versioning tolerates a missing
    // strategy, e.g. hex, keep their markers.)
    // ~keep Emitted as two requirement arguments (`spec.add_dependency "rb_sys", ">= ...", "< ..."`),
    // which the gemspec DSL accepts; a single comma-joined string is rejected as an "Illformed
    // requirement". See `cargo::RB_SYS` for why the floor -- not a ceiling -- carries the
    // 0.9.128 mingw guard, and keep the two in lockstep.
    pub const RB_SYS: &str = "\">= 0.9.130\", \"< 0.10\"";

    pub const SORBET_RUNTIME: &str = "~> 0.6";

    pub const RAKE_COMPILER: &str = "~> 1.3";

    pub const RSPEC_SCAFFOLD: &str = "~> 3.13";

    pub const RSPEC_E2E: &str = "~> 3.13";

    pub const STEEP: &str = "~> 2.2";

    pub const FARADAY: &str = "~> 2.17";
}

pub mod packagist {

    // Span every PHPUnit major that supports the generated `"php": ">=8.3"` floor: 11.x needs
    // >=8.2, 12.x needs >=8.3, 13.x needs >=8.4.1. A 13-only constraint is unsatisfiable on 8.3,
    // so `composer install` hard-fails there, and Dependabot — which resolves Composer against the
    // declared platform floor rather than the runtime PHP — reported "requirements could not be
    // resolved" on every run. Composer picks the highest major the actual PHP supports.
    //
    // The marker below must sit directly above `pub const` with no comment line between them --
    // the customManager regex in `renovate.json` requires that adjacency, same as BASE64 in
    // `pub mod cargo` above. This const previously had a marker with this prose wedged between it
    // and the const, which silently broke the match. It also needs a `rangeStrategy=widen`
    // packageRule scoped to it: the plain `rangeStrategy=replace` used elsewhere in this file
    // collapses a `||`-joined constraint down to just its last clause on a major bump (verified
    // against `versioning/composer/index.ts`'s `getNewValue`), which would silently drop the
    // 11.x/12.x majors this const deliberately keeps. `widen` appends a new `|| ^N.0` clause
    // instead of replacing the whole constraint. ~keep
    // renovate: datasource=packagist depName=phpunit/phpunit
    pub const PHPUNIT: &str = "^11.5 || ^12.0 || ^13.1";

    // Accept patched releases from both supported majors: a Composer resolver picking guzzle 8.x
    // (e.g. because a committed composer.lock already resolved to 8.x) must not be rejected by a
    // stale ^7-only constraint, which makes `composer install` hard-fail on a require/lock mismatch.
    // If a generated e2e test depends on guzzle 7's client-side Content-Length validation behavior,
    // gate or rework that test rather than narrowing this constraint back to ^7 only. Needs the same
    // `rangeStrategy=widen` packageRule as PHPUNIT above, for the same reason. ~keep
    // renovate: datasource=packagist depName=guzzlehttp/guzzle
    pub const GUZZLE: &str = "^7.15.2 || ^8.0.1";
}

/// Artifacts fetched straight from a GitHub release by a generated installer script, rather
/// than resolved by a package manager. Each one is a version/checksum PAIR and both halves
/// must move together.
pub mod github_release {
    // ~keep Deliberately NO `renovate:` marker, on either const. Renovate's regex customManager
    // bumps the single adjacent version string it matches; it has no way to recompute the
    // digest below, so an automated bump would leave a version that no longer matches its
    // checksum and every consumer's `install.sh` would hard-fail on the mismatch. Bump this
    // pair by hand: read the `pie.phar` asset's `digest` from
    // `https://api.github.com/repos/php/pie/releases/tags/<tag>`, confirm it against a real
    // download (`shasum -a 256 pie.phar`), then update both lines in one commit.
    //
    // Pinning at all is the point: the generated `install.sh` used to fetch
    // `releases/latest/download/pie.phar`, so whatever was published upstream at run time was
    // executed with no integrity check and no way to reproduce a past run.
    pub const PIE_VERSION: &str = "1.6.4";

    /// SHA-256 of the `pie.phar` asset of [`PIE_VERSION`]. Verified against a real download of
    /// `https://github.com/php/pie/releases/download/1.6.4/pie.phar` (9778965 bytes).
    pub const PIE_PHAR_SHA256: &str = "16e87b4e3870dc3045690afaf0b6833dab4af23b418cebd121aedb96ffe1946d";
}

pub mod maven {
    // renovate: datasource=maven depName=org.jacoco:org.jacoco.agent
    pub const JACOCO: &str = "0.8.16";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-dependency-plugin
    pub const MAVEN_DEPENDENCY_PLUGIN: &str = "3.11.0";

    // renovate: datasource=maven depName=org.junit:junit-bom
    pub const JUNIT: &str = "6.1.3";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-compiler-plugin
    pub const MAVEN_COMPILER_PLUGIN: &str = "3.16.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-surefire-plugin
    pub const MAVEN_SUREFIRE_PLUGIN: &str = "3.7.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-surefire-plugin
    pub const MAVEN_SUREFIRE_PLUGIN_E2E: &str = "3.7.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-checkstyle-plugin
    pub const MAVEN_CHECKSTYLE_PLUGIN: &str = "3.6.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-source-plugin
    pub const MAVEN_SOURCE_PLUGIN: &str = "3.5.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-javadoc-plugin
    pub const MAVEN_JAVADOC_PLUGIN: &str = "3.12.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-gpg-plugin
    pub const MAVEN_GPG_PLUGIN: &str = "3.2.8";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-clean-plugin
    pub const MAVEN_CLEAN_PLUGIN: &str = "3.5.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-resources-plugin
    pub const MAVEN_RESOURCES_PLUGIN: &str = "3.5.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-jar-plugin
    pub const MAVEN_JAR_PLUGIN: &str = "3.5.1";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-install-plugin
    pub const MAVEN_INSTALL_PLUGIN: &str = "3.2.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-deploy-plugin
    pub const MAVEN_DEPLOY_PLUGIN: &str = "3.2.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-site-plugin
    pub const MAVEN_SITE_PLUGIN: &str = "4.0.0-M16";

    // renovate: datasource=maven depName=org.sonatype.central:central-publishing-maven-plugin
    pub const CENTRAL_PUBLISHING_PLUGIN: &str = "0.12.0";

    // renovate: datasource=maven depName=org.codehaus.mojo:versions-maven-plugin
    pub const VERSIONS_MAVEN_PLUGIN: &str = "2.26.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-enforcer-plugin
    pub const MAVEN_ENFORCER_PLUGIN: &str = "3.8.0";

    // renovate: datasource=maven depName=org.jacoco:jacoco-maven-plugin
    pub const JACOCO_MAVEN_PLUGIN: &str = "0.8.16";

    // renovate: datasource=maven depName=com.puppycrawl.tools:checkstyle
    pub const CHECKSTYLE: &str = "14.6.0";

    // renovate: datasource=maven depName=org.jspecify:jspecify
    pub const JSPECIFY: &str = "1.0.1";

    // renovate: datasource=maven depName=com.fasterxml.jackson.core:jackson-databind
    pub const JACKSON: &str = "2.23.1";

    // renovate: datasource=maven depName=com.fasterxml.jackson.core:jackson-annotations
    pub const JACKSON_ANNOTATIONS: &str = "2.23";

    // renovate: datasource=maven depName=com.fasterxml.jackson.core:jackson-databind
    pub const JACKSON_E2E: &str = "2.23.1";

    // renovate: datasource=maven depName=org.assertj:assertj-core
    pub const ASSERTJ: &str = "3.27.7";

    // renovate: datasource=maven depName=org.codehaus.mojo:build-helper-maven-plugin
    pub const BUILD_HELPER_MAVEN_PLUGIN: &str = "3.9.0";

    // renovate: datasource=maven depName=org.jetbrains.kotlin:kotlin-gradle-plugin
    pub const KOTLIN_JVM_PLUGIN: &str = "2.5.0";

    // Android Gradle plugin — hosted on Google's Maven repo, not Maven Central.
    // renovate: datasource=maven depName=com.android.tools.build:gradle
    pub const ANDROID_GRADLE_PLUGIN: &str = "9.5.3";

    // renovate: datasource=maven depName=org.jlleitschuh.gradle:ktlint-gradle
    pub const KTLINT_GRADLE_PLUGIN: &str = "15.0.1";

    // The `com.github.ben-manes:gradle-versions-plugin` coordinate stopped receiving releases
    // after 0.54.0: v0.55.0 renamed it to `io.github.ben-manes:gradle-versions-plugin` and raised
    // the plugin's floor to Gradle 8.4, fixing the "fails under Gradle 9 without --no-parallel"
    // behavior v0.53.0 had documented. Renovate was tracking the old, now-frozen coordinate (see
    // `renovate.json`), which is why this sat on 0.54.0 -- the last pre-Gradle-9-fix release --
    // while the ecosystem moved on. The applied plugin id, `com.github.ben-manes.versions` in
    // `gen_build_gradle.rs`, is unaffected: the Gradle Plugin Portal still publishes it as a
    // redirect to the current `io.github.ben-manes` artifact. Verified against the Portal's own
    // maven-metadata.xml for both coordinates, not assumed. ~keep
    // renovate: datasource=maven depName=io.github.ben-manes:gradle-versions-plugin
    pub const GRADLE_VERSIONS_PLUGIN: &str = "0.67.0";

    // renovate: datasource=maven depName=com.pinterest.ktlint:ktlint-cli
    pub const KTLINT: &str = "1.8.0";

    // renovate: datasource=maven depName=org.jetbrains.kotlinx:kotlinx-coroutines-core
    pub const KOTLINX_COROUTINES_CORE: &str = "1.11.0";

    // renovate: datasource=maven depName=net.java.dev.jna:jna
    pub const JNA: &str = "5.19.1";

    // renovate: datasource=maven depName=junit:junit
    pub const JUNIT_LEGACY: &str = "4.13.2";

    // androidx — hosted on Google's Maven repo, not Maven Central.
    // renovate: datasource=maven depName=androidx.test.ext:junit
    pub const ANDROIDX_TEST_EXT_JUNIT: &str = "1.3.0";

    // androidx — hosted on Google's Maven repo, not Maven Central.
    // renovate: datasource=maven depName=androidx.test.espresso:espresso-core
    pub const ANDROIDX_TEST_ESPRESSO_CORE: &str = "3.7.0";

    // renovate: datasource=maven depName=com.vanniktech:gradle-maven-publish-plugin
    pub const VANNIKTECH_MAVEN_PUBLISH: &str = "0.37.0";

    // Minimum Maven runtime enforced by the generated pom's requireMavenVersion rule.
    // This is a compatibility FLOOR, not a tracked dependency: keep it at or below the
    // Maven version GitHub-hosted runners ship so `enforce-maven` never fails in CI.
    // Do NOT add a `renovate:` annotation here — auto-bumping the floor to the newest
    // maven-core release is what broke publishing in 0.48.2 (runners had 3.9.11 while
    // the floor had been bumped to 3.9.16).
    pub const MAVEN_CORE: &str = "3.6.3";

    // renovate: datasource=maven depName=org.jetbrains:annotations
    pub const JETBRAINS_ANNOTATIONS: &str = "26.1.0";

    // renovate: datasource=maven depName=org.apache.maven.plugins:maven-antrun-plugin
    pub const MAVEN_ANTRUN_PLUGIN: &str = "3.2.0";
}

pub mod nuget {
    // renovate: datasource=nuget depName=Microsoft.NET.Test.Sdk
    pub const MICROSOFT_NET_TEST_SDK: &str = "18.13.0";

    // renovate: datasource=nuget depName=xunit.v3.mtp-off
    pub const XUNIT: &str = "4.0.4";

    // renovate: datasource=nuget depName=coverlet.collector
    pub const COVERLET_COLLECTOR: &str = "10.1.1";

    // ~keep Keep VSTest support on .NET 10; the default v3 package requires MTP runner configuration.
    // renovate: datasource=nuget depName=xunit.runner.visualstudio
    pub const XUNIT_RUNNER_VISUALSTUDIO: &str = "4.0.2";
}

pub mod hex {
    // renovate: datasource=hex depName=rustler
    pub const RUSTLER: &str = "~> 0.38";

    // renovate: datasource=hex depName=rustler_precompiled
    pub const RUSTLER_PRECOMPILED: &str = "~> 0.10";

    // renovate: datasource=hex depName=credo
    pub const CREDO: &str = "~> 1.7";

    // renovate: datasource=hex depName=ex_doc
    pub const EX_DOC: &str = "~> 0.40";

    // renovate: datasource=hex depName=finch
    pub const FINCH: &str = "~> 0.25";

    // renovate: datasource=hex depName=req
    pub const REQ: &str = "~> 0.7";

    // renovate: datasource=hex depName=jason
    pub const JASON: &str = "~> 1.4";

    // Gleam range constraints (`>= x and < y`) ARE trackable: Renovate's `hex` versioning
    // (`versioning/hex/index.ts`, `hex2npm`) strips the literal "and"/"or" keywords and
    // delegates to its npm-range engine, so this syntax parses. It needs a `rangeStrategy=widen`
    // packageRule scoped to these deps, though: the plain `rangeStrategy=replace` used elsewhere
    // in this file recomputes only the trailing `< y` clause via npm's range `getNewValue` and
    // returns that alone, silently dropping the `>= x` floor the day a tracked package's major
    // actually advances past `y` (verified against `versioning/npm/range.ts`). `widen` preserves
    // the floor and appends the new ceiling instead, and stays a no-op while the current release
    // already satisfies the range, matching how these consts have always behaved. ~keep
    // renovate: datasource=hex depName=gleam_stdlib
    pub const GLEAM_STDLIB_VERSION_RANGE: &str = ">= 0.34.0 and < 2.0.0";

    // renovate: datasource=hex depName=gleam_json
    pub const GLEAM_JSON_VERSION_RANGE: &str = ">= 3.1.0 and < 4.0.0";

    // See GLEAM_STDLIB_VERSION_RANGE above for why this needs `rangeStrategy=widen`. ~keep
    // renovate: datasource=hex depName=gleeunit
    pub const GLEEUNIT_VERSION_RANGE: &str = ">= 1.0.0 and < 2.0.0";

    // NOT renovate-tracked, unlike the siblings above: `scaffold::languages::gleam` and
    // `e2e::codegen::gleam::project` both render this single range for two different Hex
    // packages -- `gleam_httpc` (currently 5.x) AND `gleam_http` (currently 4.x). Marking it
    // against one depName would let Renovate compute a new ceiling from that one package's
    // release cadence and silently misapply it to the other once their majors diverge; today's
    // shared `< 6.0.0` ceiling covering both is coincidence, not a guarantee. Split this into two
    // consts (one per package, each with its own dependency line in the two call sites above)
    // before adding a marker here; see GLEAM_STDLIB_VERSION_RANGE above for the
    // `rangeStrategy=widen` either would also need. ~keep
    pub const GLEAM_HTTPC_VERSION_RANGE: &str = ">= 4.0.0 and < 6.0.0";

    // See GLEAM_STDLIB_VERSION_RANGE above for why this needs `rangeStrategy=widen`. ~keep
    // renovate: datasource=hex depName=envoy
    pub const ENVOY_VERSION_RANGE: &str = ">= 1.0.0 and < 2.0.0";
}

/// pub.dev (Dart) ecosystem.
pub mod pub_dev {
    // renovate: datasource=dart depName=test
    pub const TEST_PACKAGE: &str = "^1.34.0";

    // renovate: datasource=dart depName=lints
    pub const LINTS: &str = "^6.1.0";

    // renovate: datasource=dart depName=ffi
    pub const FFI_PACKAGE: &str = "^2.2.0";

    // renovate: datasource=dart depName=http
    pub const HTTP_PACKAGE: &str = "^1.7.0";

    // renovate: datasource=dart depName=crypto
    pub const CRYPTO: &str = "^3.0.8";

    // renovate: datasource=dart depName=freezed_annotation
    pub const FREEZED_ANNOTATION: &str = "^3.1.0";

    // renovate: datasource=dart depName=json_annotation
    pub const JSON_ANNOTATION: &str = "^4.12.0";

    // renovate: datasource=dart depName=freezed
    pub const FREEZED: &str = "^4.0.3";

    // renovate: datasource=dart depName=build_runner
    pub const BUILD_RUNNER: &str = "^2.17.2";

    // renovate: datasource=dart depName=json_serializable
    pub const JSON_SERIALIZABLE: &str = "^6.15.2";

    // renovate: datasource=dart depName=hooks
    pub const HOOKS: &str = "^2.2.0";

    // renovate: datasource=dart depName=code_assets
    pub const CODE_ASSETS: &str = "^2.2.0";
}

/// Platform / toolchain pins. None of these auto-bump; track manually.
pub mod toolchain {
    // renovate: datasource=github-tags depName=ziglang/zig
    pub const MIN_ZIG_VERSION: &str = "0.17.0";

    pub const DART_SDK_CONSTRAINT: &str = ">=3.13.0 <4.0.0";

    /// JVM bytecode target for the Java backend (Panama FFM, JDK 22+ required).
    pub const JAVA_JVM_TARGET: &str = "25";

    /// JVM bytecode target for the Kotlin/JVM backend.
    pub const KOTLIN_JVM_TARGET: &str = "21";

    /// Minimum macOS deployment target for every emitted `Package.swift`: the oldest macOS Apple
    /// still supports, raised when Apple drops a release (ADR 0021). SwiftPM platform enums take
    /// the major only, so `"15.0"` renders as `.macOS(.v15)`.
    pub const SWIFT_MIN_MACOS: &str = "15.0";

    pub const SWIFT_MIN_IOS: &str = "16.0";

    /// `// swift-tools-version:` of every emitted `Package.swift`. Consumers ship `staticLibrary`
    /// artifact bundles, which SwiftPM reads from 6.2 on; it must also name the
    /// [`SWIFT_MIN_MACOS`] platform enum.
    pub const SWIFT_TOOLS_VERSION: &str = "6.2";

    /// `go` directive of every emitted `go.mod`.
    pub const GO_VERSION: &str = "1.27";

    /// Minimum Ruby for emitted gemspecs (`required_ruby_version`) and RuboCop
    /// `TargetRubyVersion`.
    pub const RUBY_MIN_VERSION: &str = "3.3";

    /// Minimum PHP for emitted `composer.json` `require.php` and mago `php_version`.
    pub const PHP_MIN_VERSION: &str = "8.3";

    /// `elixir:` requirement of every emitted `mix.exs`.
    pub const ELIXIR_REQUIREMENT: &str = "~> 1.17";

    /// Minimum R in emitted `DESCRIPTION` `Depends: R (>= ...)`.
    pub const R_MIN_VERSION: &str = "4.4";

    /// Minimum rustc emitted into generated package manifests (R `SystemRequirements`).
    pub const RUST_MIN_VERSION: &str = "1.99";

    // renovate: datasource=gradle-version depName=gradle
    pub const GRADLE_VERSION: &str = "9.9.4";

    pub const ANDROID_COMPILE_SDK: &str = "36";
    pub const ANDROID_MIN_SDK: &str = "24";
    pub const ANDROID_JVM_TARGET: &str = "17";
}

pub mod cran {
    // Manually tracked: Renovate has no CRAN datasource.
    pub const REXTENDR: &str = "0.5.0";
}

pub mod precommit {
    pub const ALEF_REV: &str = "v1.7.0";

    /// Codegen format version — bumped only when output-affecting codegen
    /// changes require all generated files to be re-stamped. Unlike
    /// `ALEF_REV`, this is NOT incremented on every crate release, so
    /// routine alef upgrades do not mass-invalidate client bindings.
    ///
    /// Increment when:
    /// - the domain separator in `compute_inputs_hash` changes
    /// - the per-file `alef:hash:` stamp recipe (`compute_file_hash`) changes
    /// - a structural codegen change means existing generated files are
    ///   incompatible with the new generator
    ///
    /// Do NOT increment for dependency version bumps, style fixes, or any
    /// change that does not affect `compute_inputs_hash`/`compute_file_hash` output.
    ///
    /// Bumped 2 -> 3 when the per-file stamp stopped folding `inputs_hash` into
    /// `compute_file_hash` (see `core::hash`'s module doc, "Migration from v0.21.0 —
    /// v0.71.x"): every previously-stamped file's `alef:hash:` value is unreproducible
    /// under the new recipe, so this bump is what makes `alef verify` report that
    /// one-time transition instead of silently comparing against a golden vector that
    /// no longer matches what the code computes.
    pub const CODEGEN_FORMAT_VERSION: &str = "4";
}

/// Wire-representation generations for the FFI ABI surfaces that binding
/// backends hand-declare rather than derive from the cbindgen header.
pub mod abi {
    /// Generation of the opaque-handle wire representation that the FFI glue
    /// and every hand-declaring binding backend currently agree on.
    ///
    /// Stamped into generated files under
    /// [`crate::core::hash::HANDLE_ABI_STAMP_KEY`] so
    /// `crate::bin_cli::helpers::find_stamp_disagreement` can fail `alef
    /// verify` when one tree contains artifacts from two different handle
    /// generations. The value itself carries no meaning beyond "artifacts
    /// bearing the same value speak the same handle ABI".
    ///
    /// # Bump policy
    ///
    /// Increment **only** when the handle's wire representation changes —
    /// its C-level kind (opaque `struct X *` vs. scalar `uint64_t`), its
    /// width, or its encoding (e.g. adding a generation counter to the
    /// packed bits). Nothing else bumps it: not codegen refactors, not
    /// template edits, not new handle-taking functions, not alef releases.
    ///
    /// # Why not `CODEGEN_FORMAT_VERSION`
    ///
    /// That constant is deliberately NOT reused here, and is verifiably
    /// unusable for this job: it is `"2"` and only two commits in alef's
    /// entire history touch it (its introduction in 0.34.0 and a lint sweep
    /// in 0.34.7). Artifacts generated on *both* sides of the pointer→`u64`
    /// handle migration therefore carry the identical value, so comparing it
    /// across a straddled tree can never detect the straddle. It also has the
    /// opposite blast radius: it feeds `compute_inputs_hash`, so bumping it
    /// re-stamps every generated file in every consumer repo — a cost that
    /// must not be coupled to an ABI change that affects only the handle-
    /// carrying subset, and a mass-invalidation that must not be triggered by
    /// one. The two versions answer different questions and move on different
    /// schedules; keep them independent. ~keep
    pub const HANDLE_ABI_VERSION: &str = "1";
}
