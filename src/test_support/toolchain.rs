//! Availability gate and execution census for the fixtures that shell out to a real language
//! toolchain.
//!
//! A fixture that compiles alef's generated Go with the real `go` command has exactly two honest
//! outcomes when `go` is not installed: fail, or report that it did not run. What it must never
//! do is report the third thing -- a pass -- because a pass that examined nothing is
//! indistinguishable from a pass that examined everything, and CI reads only the counts.
//!
//! Both of the obvious designs are wrong on their own. A hard panic (what the Go fixtures did
//! before this module existed) turns every runner without the toolchain permanently red, so
//! nobody reads that leg and real regressions hide inside the expected failures. A silent skip
//! turns it permanently green while testing less than it claims. [`ToolchainGate::open`] does
//! the third thing: it skips, and it *counts*.
//!
//! Every call is tallied per toolchain as attempted, and then as executed, absent, or unusable, and
//! the running tally is flushed to `<target-dir>/toolchain-census/<test-binary>.tsv` after each
//! call. Nothing in this process reads those files back. That is deliberate: `libtest` gives a
//! test binary no end-of-run hook to report from, it captures the stdout *and* stderr of a
//! passing test (so an `eprintln!` skip notice is invisible in precisely the run that needs it),
//! and `cargo test` splits the suite across several binaries anyway. `scripts/toolchain-census.sh`
//! reads the files after the run, prints the per-toolchain counts, and fails when a toolchain the
//! caller declared required executed zero fixtures -- which is what keeps "12 of 12 go fixtures
//! executed" and "0 of 12 executed, go absent" distinguishable in CI output without reading any
//! code. ~keep

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{PATH_LOCK, spawn_from_stable_dir};

/// Directory, relative to the cargo target directory, holding one tally file per test binary.
/// `scripts/toolchain-census.sh` reads this same name -- change both together. ~keep
#[cfg(test)]
const CENSUS_DIR_NAME: &str = "toolchain-census";

/// One external language toolchain a fixture cannot run without.
///
/// Constructed only as the `const`s below, so the census can never grow a toolchain whose name
/// no `scripts/toolchain-census.sh` invocation knows about.
pub(crate) struct ToolchainGate {
    /// Census key, and the name a census failure reports.
    name: &'static str,
    /// Binary looked up on `PATH`.
    binary: &'static str,
    /// Argument that makes the binary prove it can actually run. See [`ToolchainGate::resolve`].
    version_arg: &'static str,
    probe: CapabilityProbe,
    /// Environment variable that upgrades "absent" from a counted skip to a hard failure. CI sets
    /// it on every platform that installs the toolchain.
    require_env: &'static str,
}

#[derive(Clone, Copy)]
enum CapabilityProbe {
    VersionOnly,
    GoBuild,
    SwiftFoundation,
    RubyJson,
}

/// The Go toolchain, needed by every fixture that compiles or runs alef's generated Go.
///
/// GitHub's Linux and Windows runner images preinstall Go; the arm64 macOS images do not, which
/// is how the `Test (macos-latest)` leg spent from 2026-08-31 onward permanently red on nine Go
/// fixtures. CI installs Go explicitly on all three platforms now, so `ALEF_REQUIRE_GO` is set
/// everywhere and this gate never skips there. ~keep
pub(crate) const GO: ToolchainGate = ToolchainGate {
    name: "go",
    binary: "go",
    version_arg: "version",
    probe: CapabilityProbe::GoBuild,
    require_env: "ALEF_REQUIRE_GO",
};

/// The Swift toolchain, needed by the SwiftPM compile gate for the trait-box generator.
///
/// Unlike Go this genuinely cannot be installed on every platform: Swift ships with Xcode on
/// macOS, and the Windows toolchain is a multi-gigabyte installer with no first-party setup
/// action. So the Windows and Linux legs skip it and say so, and the census enforces that the
/// macOS leg -- the one platform where the compile actually happens -- executed it.
pub(crate) const SWIFT: ToolchainGate = ToolchainGate {
    name: "swift",
    binary: "swift",
    version_arg: "--version",
    probe: CapabilityProbe::SwiftFoundation,
    require_env: "ALEF_REQUIRE_SWIFT",
};

/// The Ruby interpreter, needed by the fixture that executes alef's generated magnus Data
/// variant classes under `sorbet-runtime`.
///
/// CI installs Ruby and the pinned `sorbet-runtime` gem on every leg of the test matrix, so
/// `ALEF_REQUIRE_RUBY` is set everywhere there and this gate never skips in CI. A developer
/// machine without Ruby skips, and the census reports the skip. ~keep
pub(crate) const RUBY: ToolchainGate = ToolchainGate {
    name: "ruby",
    binary: "ruby",
    version_arg: "--version",
    probe: CapabilityProbe::RubyJson,
    require_env: "ALEF_REQUIRE_RUBY",
};

/// The Dart SDK, needed by the fixture that runs generated `dart:ffi` bindings against a C library.
pub(crate) const DART: ToolchainGate = ToolchainGate {
    name: "dart",
    binary: "dart",
    version_arg: "--version",
    probe: CapabilityProbe::VersionOnly,
    require_env: "ALEF_REQUIRE_DART",
};

/// The `wasm-bindgen` CLI, needed by the fixture that reads the JS glue wasm-bindgen emits for
/// alef's generated wasm crate.
///
/// The CLI is a separate artifact from the `wasm-bindgen` crate the generated `Cargo.toml`
/// depends on, and the two must agree exactly -- the CLI aborts on a schema-version mismatch
/// rather than degrading. The fixture therefore reads this binary's own version and pins the
/// crate to it, so whichever CLI a runner installed is the one the fixture builds against.
/// `rust-toolchain.toml` already carries `wasm32-unknown-unknown` on every leg; the CLI does
/// not ship with it, so CI installs it explicitly and sets `ALEF_REQUIRE_WASM_BINDGEN`. ~keep
pub(crate) const WASM_BINDGEN: ToolchainGate = ToolchainGate {
    name: "wasm-bindgen",
    binary: "wasm-bindgen",
    version_arg: "--version",
    probe: CapabilityProbe::VersionOnly,
    require_env: "ALEF_REQUIRE_WASM_BINDGEN",
};

/// Runs the generated python wrapper tests.
pub(crate) const PYTHON: ToolchainGate = ToolchainGate {
    name: "python",
    binary: "python3",
    // The generated package needs the floor of ADR 0012.
    version_arg: "-cimport sys; sys.exit(sys.version_info < (3, 11))",
    probe: CapabilityProbe::VersionOnly,
    require_env: "ALEF_REQUIRE_PYTHON",
};

/// Runs the generated node wrapper tests.
pub(crate) const NODE: ToolchainGate = ToolchainGate {
    name: "node",
    binary: "node",
    version_arg: "--version",
    probe: CapabilityProbe::VersionOnly,
    require_env: "ALEF_REQUIRE_NODE",
};

/// Runs the generated php wrapper tests.
pub(crate) const PHP: ToolchainGate = ToolchainGate {
    name: "php",
    binary: "php",
    version_arg: "--version",
    probe: CapabilityProbe::VersionOnly,
    require_env: "ALEF_REQUIRE_PHP",
};

/// Runs the generated r wrapper tests.
pub(crate) const R: ToolchainGate = ToolchainGate {
    name: "r",
    binary: "Rscript",
    version_arg: "--version",
    probe: CapabilityProbe::VersionOnly,
    require_env: "ALEF_REQUIRE_RSCRIPT",
};

/// Runs the generated elixir wrapper tests.
pub(crate) const ELIXIR_SCRIPT: ToolchainGate = ToolchainGate {
    name: "elixir-script",
    binary: "elixir",
    version_arg: "--version",
    probe: CapabilityProbe::VersionOnly,
    require_env: "ALEF_REQUIRE_ELIXIR",
};

/// Runs the generated Ruby wrapper specs, which need the `rspec` gem beside the interpreter.
pub(crate) const RSPEC: ToolchainGate = ToolchainGate {
    name: "rspec",
    binary: "ruby",
    version_arg: "-erequire 'rspec/core'; exit(RUBY_VERSION >= '3.0')",
    probe: CapabilityProbe::VersionOnly,
    require_env: "ALEF_REQUIRE_RUBY",
};

/// Per-toolchain attempt/execution counts for this test binary.
#[derive(Clone, Copy, Default)]
struct Tally {
    attempted: u32,
    executed: u32,
    absent: u32,
    unusable: u32,
}

#[derive(Clone)]
enum Resolution {
    Available(PathBuf),
    Absent,
    Unusable(String),
}

/// The census, and the resolution cache, for this process.
///
/// One mutex covers both so a tally and the flush that publishes it cannot interleave with
/// another test thread's -- the file on disk is rewritten whole on every update, never appended
/// to, so a concurrent writer could otherwise publish a tally that skips a count.
static CENSUS: Mutex<Census> = Mutex::new(Census {
    tallies: BTreeMap::new(),
    resolved: BTreeMap::new(),
});

struct Census {
    tallies: BTreeMap<&'static str, Tally>,
    resolved: BTreeMap<&'static str, Resolution>,
}

impl ToolchainGate {
    /// This gate's census name, for a fixture that wants to name the toolchain it skipped.
    pub(crate) fn name(&self) -> &'static str {
        self.name
    }

    /// The variable that makes an absent toolchain fail its fixtures.
    pub(crate) fn require_env(&self) -> &'static str {
        self.require_env
    }

    /// Resolve this gate's toolchain for one fixture invocation, recording the attempt.
    ///
    /// Returns `None` when the toolchain is absent and its `ALEF_REQUIRE_*` variable is unset:
    /// the caller must then return without asserting anything, because it has verified nothing.
    /// The skip is already counted by the time this returns, so a caller cannot forget to report
    /// it. Panics instead when the variable *is* set, which is how a runner whose toolchain setup
    /// silently regressed fails loudly rather than quietly testing less.
    pub(crate) fn open(&self) -> Option<PathBuf> {
        let resolved = self.resolve();
        self.record(&resolved);
        let explicitly_bound = self.binary == "ruby"
            && std::env::var_os("ALEF_TEST_RUBY_EXECUTABLE").is_some_and(|value| !value.is_empty());
        self.require_available(
            resolved,
            explicitly_bound || std::env::var_os(self.require_env).is_some(),
        )
    }

    /// Turn an absent toolchain into a panic when `required`, and pass it through otherwise.
    ///
    /// `required` is a plain parameter, and `resolved` an already-performed lookup, rather than
    /// this reading the environment or `PATH` itself, so
    /// `required_mode_fails_when_the_toolchain_is_unavailable` below can prove the panic fires
    /// against a fabricated "unavailable" input instead of having to hide a real binary from
    /// `PATH` -- which no test in a shared process can do without racing every other test. ~keep
    fn require_available(&self, resolved: Resolution, required: bool) -> Option<PathBuf> {
        match resolved {
            Resolution::Available(path) => Some(path),
            Resolution::Absent if !required => None,
            Resolution::Unusable(_) if !required => None,
            Resolution::Absent => panic!(
                "{} is set but `{}` is absent: this fixture compiles alef's generated output \
                 with the real {} toolchain and verifies nothing without it",
                self.require_env, self.binary, self.name
            ),
            Resolution::Unusable(diagnostic) => panic!(
                "{} is set and `{}` is present but unusable for the {} fixture:\n{}",
                self.require_env, self.binary, self.name, diagnostic
            ),
        }
    }

    /// Look the binary up on `PATH` *and* prove it runs, caching the answer for the process.
    ///
    /// Resolution alone is not enough: a version-manager shim (`asdf`, `g`, `rbenv`-style) sits
    /// on `PATH` and spawns fine with no toolchain installed behind it, then exits non-zero. A
    /// `which`-only check would count that as executed and then fail the fixture's real
    /// assertions on every such machine. ~keep
    fn resolve(&self) -> Resolution {
        if let Some(cached) = lock().resolved.get(self.name) {
            return cached.clone();
        }
        let binary = {
            // `PATH` is process-global; resolve under the mutation lock, then release it before
            // probing the absolute executable so long-running capability checks do not block tests. ~keep
            let _path = PATH_LOCK.lock().unwrap_or_else(|error| error.into_inner());
            if self.binary == "ruby"
                && let Some(path) = explicit_ruby(std::env::var_os("ALEF_TEST_RUBY_EXECUTABLE"))
            {
                Ok(path)
            } else {
                which::which(self.binary)
            }
        };
        let resolved = match binary {
            Ok(path) => match self.probe(&path) {
                Ok(()) => Resolution::Available(path),
                Err(diagnostic) => Resolution::Unusable(diagnostic),
            },
            Err(_) => Resolution::Absent,
        };
        lock().resolved.entry(self.name).or_insert(resolved).clone()
    }

    fn probe(&self, binary: &Path) -> Result<(), String> {
        let version = spawn_from_stable_dir(binary)
            .arg(self.version_arg)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|error| format!("failed to run `{}`: {error}", binary.display()))?;
        if !version.status.success() {
            return Err(command_diagnostic(binary, &version));
        }

        match self.probe {
            CapabilityProbe::VersionOnly => Ok(()),
            CapabilityProbe::RubyJson => {
                let output = spawn_from_stable_dir(binary)
                    .args(["-e", "require \"json\""])
                    .output()
                    .map_err(|error| format!("failed to run `{}`: {error}", binary.display()))?;
                output
                    .status
                    .success()
                    .then_some(())
                    .ok_or_else(|| command_diagnostic(binary, &output))
            }
            CapabilityProbe::GoBuild => probe_go_build(binary),
            CapabilityProbe::SwiftFoundation => probe_swift_foundation(binary),
        }
    }

    fn record(&self, resolution: &Resolution) {
        let mut census = lock();
        let tally = census.tallies.entry(self.name).or_default();
        tally.attempted += 1;
        match resolution {
            Resolution::Available(_) => tally.executed += 1,
            Resolution::Absent => tally.absent += 1,
            Resolution::Unusable(_) => tally.unusable += 1,
        }
        flush(&census.tallies);
    }
}

fn explicit_ruby(binding: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let path = PathBuf::from(binding.filter(|value| !value.is_empty())?);
    assert!(
        path.is_absolute() && path.is_file() && which::which(&path).is_ok(),
        "ALEF_TEST_RUBY_EXECUTABLE must name an absolute existing Ruby executable: {path:?}"
    );
    if cfg!(windows) {
        assert!(
            path.extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe")),
            "ALEF_TEST_RUBY_EXECUTABLE must name a native Windows executable: {path:?}"
        );
    }
    Some(path)
}

/// A poisoned census is still usable: a fixture that panicked while holding this lock left only
/// counters behind, and cascading that panic into every other toolchain fixture would replace one
/// legible failure with dozens.
fn lock() -> std::sync::MutexGuard<'static, Census> {
    CENSUS.lock().unwrap_or_else(|error| error.into_inner())
}

fn command_diagnostic(binary: &Path, output: &std::process::Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    format!(
        "`{}` exited with {}\nstdout:\n{}\nstderr:\n{}",
        binary.display(),
        output.status,
        stdout.trim(),
        stderr.trim()
    )
}

fn probe_go_build(binary: &Path) -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|error| format!("failed to create Go probe directory: {error}"))?;
    let source = temp.path().join("main.go");
    let output_binary = temp.path().join(if cfg!(windows) { "probe.exe" } else { "probe" });
    std::fs::write(&source, "package main\nfunc main() {}\n")
        .map_err(|error| format!("failed to write Go probe source: {error}"))?;

    let output = spawn_from_stable_dir(binary)
        .args(["build", "-o"])
        .arg(&output_binary)
        .arg(&source)
        .current_dir(temp.path())
        .env("GOWORK", "off")
        .env("GO111MODULE", "off")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("failed to run `{}`: {error}", binary.display()))?;
    output
        .status
        .success()
        .then_some(())
        .ok_or_else(|| command_diagnostic(binary, &output))
}

fn probe_swift_foundation(binary: &Path) -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|error| format!("failed to create Swift probe directory: {error}"))?;
    let source = temp.path().join("main.swift");
    let output_binary = temp.path().join(if cfg!(windows) { "probe.exe" } else { "probe" });
    std::fs::write(&source, "import Foundation\nlet data = Data()\nprint(data.count)\n")
        .map_err(|error| format!("failed to write Swift probe source: {error}"))?;
    let compiler = binary.with_file_name(if cfg!(windows) { "swiftc.exe" } else { "swiftc" });

    let output = spawn_from_stable_dir(&compiler)
        .arg(&source)
        .arg("-o")
        .arg(&output_binary)
        .current_dir(temp.path())
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("failed to run `{}`: {error}", compiler.display()))?;
    output
        .status
        .success()
        .then_some(())
        .ok_or_else(|| command_diagnostic(&compiler, &output))
}

/// Rewrite this test binary's tally file. Best-effort: a fixture must not fail because the census
/// could not be written, and `scripts/toolchain-census.sh` reports a missing tally as zero
/// executed anyway, which fails the run for the right reason.
fn flush(tallies: &BTreeMap<&'static str, Tally>) {
    let Some(path) = census_file() else { return };
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let mut rendered = String::new();
    for (name, tally) in tallies {
        let _ = writeln!(
            rendered,
            "{name}\t{}\t{}\t{}\t{}",
            tally.attempted, tally.executed, tally.absent, tally.unusable
        );
    }
    let _ = std::fs::write(&path, rendered);
}

#[path = "census_path.rs"]
mod census_path;

use census_path::census_file;

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests below read the process-wide census before and after opening a gate, so two of
    /// them running on separate `cargo test` threads would see each other's attempt in their own
    /// delta. Serialize the ones that open a gate through this lock. ~keep
    static GATE_TESTS: Mutex<()> = Mutex::new(());

    fn serialize_gate_tests() -> std::sync::MutexGuard<'static, ()> {
        GATE_TESTS.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// The census file has to land inside the cargo target directory, next to the binaries whose
    /// tallies it holds, or `scripts/toolchain-census.sh` reads an empty directory and reports a
    /// clean run as "no fixtures attempted". ~keep
    #[test]
    fn census_file_lands_under_the_cargo_target_directory() {
        let path = census_file().expect("census path resolves for a cargo-built test binary");
        let parent = path.parent().expect("census file has a parent directory");

        assert_eq!(
            parent.file_name().and_then(|name| name.to_str()),
            Some(CENSUS_DIR_NAME),
            "census file must sit in the {CENSUS_DIR_NAME} directory, got {path:?}"
        );
        let expected_target = std::env::var_os("ALEF_TEST_TARGET_DIR").map_or_else(
            || {
                let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
                let output = std::process::Command::new(cargo)
                    .current_dir(env!("CARGO_MANIFEST_DIR"))
                    .args(["metadata", "--format-version", "1", "--no-deps"])
                    .output()
                    .expect("run Cargo metadata");
                assert!(output.status.success());
                let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).expect("Cargo metadata JSON");
                PathBuf::from(metadata["target_directory"].as_str().expect("Cargo target directory"))
            },
            PathBuf::from,
        );
        assert_eq!(parent.parent(), Some(expected_target.as_path()));
        assert_eq!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("tsv"),
            "census file must be a TSV the census script can sum, got {path:?}"
        );
    }

    /// The whole point of the gate: a fixture invocation is counted before the caller can decide
    /// what to do about it, so a skip can never go unreported.
    #[test]
    fn opening_a_gate_records_exactly_one_attempt() {
        let _serialized = serialize_gate_tests();
        let before = tally_of(GO.name());

        let resolved = GO.open();

        let after = tally_of(GO.name());
        assert_eq!(
            after.attempted,
            before.attempted + 1,
            "opening the go gate must record exactly one attempt"
        );
        let executed = after.executed - before.executed;
        let absent = after.absent - before.absent;
        let unusable = after.unusable - before.unusable;
        assert_eq!(executed + absent + unusable, 1, "an attempt must land in one outcome");
        assert_eq!(
            executed,
            u32::from(resolved.is_some()),
            "only a usable toolchain executes"
        );
        assert_eq!(
            after.attempted,
            after.executed + after.absent + after.unusable,
            "attempted must equal the sum of every outcome"
        );
    }

    /// `scripts/toolchain-census.sh` fails a required toolchain unless `executed == attempted`, so
    /// the on-disk row must carry every outcome count. Reads the real file back rather than the
    /// in-memory tally so a broken flush is caught here and not in CI. ~keep
    #[test]
    fn the_flushed_row_reports_each_resolution_outcome() {
        let _serialized = serialize_gate_tests();
        let _ = GO.open();
        let path = census_file().expect("census path resolves");

        let rendered = std::fs::read_to_string(&path).expect("census file was flushed to disk");

        let row = rendered
            .lines()
            .find(|line| line.starts_with(&format!("{}\t", GO.name())))
            .unwrap_or_else(|| panic!("no `{}` row in flushed census:\n{rendered}", GO.name()));
        let columns: Vec<&str> = row.split('\t').collect();
        assert_eq!(
            columns.len(),
            5,
            "a census row is <toolchain>\\t<attempted>\\t<executed>\\t<absent>\\t<unusable>, got {row:?}"
        );
        let attempted: u32 = columns[1].parse().expect("attempted column is a number");
        let executed: u32 = columns[2].parse().expect("executed column is a number");
        let absent: u32 = columns[3].parse().expect("absent column is a number");
        let unusable: u32 = columns[4].parse().expect("unusable column is a number");
        assert!(
            attempted > 0,
            "the row must record the attempt that just happened: {row:?}"
        );
        assert_eq!(
            attempted,
            executed + absent + unusable,
            "flushed row does not add up: {row:?}"
        );
    }

    #[test]
    fn concurrent_records_flush_the_latest_complete_tally() {
        const CONCURRENT: ToolchainGate = ToolchainGate {
            name: "concurrent-record-test",
            binary: "unused",
            version_arg: "unused",
            probe: CapabilityProbe::VersionOnly,
            require_env: "ALEF_REQUIRE_UNUSED",
        };
        let before = tally_of(CONCURRENT.name());
        let threads: Vec<_> = (0..32)
            .map(|index| {
                std::thread::spawn(move || {
                    let resolution = if index % 2 == 0 {
                        Resolution::Available(PathBuf::from("unused"))
                    } else {
                        Resolution::Unusable("unused".to_owned())
                    };
                    CONCURRENT.record(&resolution);
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("recording thread");
        }

        let after = tally_of(CONCURRENT.name());
        assert_eq!(after.attempted - before.attempted, 32);
        let rendered = std::fs::read_to_string(census_file().expect("census path")).expect("read census");
        let expected = format!(
            "{}\t{}\t{}\t{}\t{}",
            CONCURRENT.name(),
            after.attempted,
            after.executed,
            after.absent,
            after.unusable
        );
        assert!(
            rendered.lines().any(|line| line == expected),
            "flushed census did not retain the latest tally:\n{rendered}"
        );
    }

    /// The hard half of the contract: on a platform CI installs the toolchain for, a missing
    /// toolchain must fail the run rather than be counted as a skip. Without this the census
    /// alone would let a regressed runner setup pass, since a skip is a legitimate outcome
    /// everywhere else. ~keep
    #[test]
    fn required_mode_fails_when_the_toolchain_is_unavailable() {
        let result = std::panic::catch_unwind(|| GO.require_available(Resolution::Absent, true));

        let panic = result.expect_err("required mode must fail when the toolchain is unavailable");
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("non-string panic");
        assert!(
            message.contains("ALEF_REQUIRE_GO is set"),
            "the panic must name the variable that made the toolchain required, got: {message}"
        );
    }

    #[test]
    fn required_mode_preserves_an_unusable_toolchains_diagnostic() {
        let result = std::panic::catch_unwind(|| {
            GO.require_available(Resolution::Unusable("compiler exploded".to_owned()), true)
        });

        let panic = result.expect_err("required mode must fail for an unusable toolchain");
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("non-string panic");
        assert!(message.contains("present but unusable"), "unexpected panic: {message}");
        assert!(message.contains("compiler exploded"), "unexpected panic: {message}");
    }

    /// The other half: absent and *not* required is a skip, not a failure -- otherwise a
    /// contributor without Go installed cannot run the suite at all, which is how the Go fixtures
    /// came to be permanently red on two of the three CI legs. ~keep
    #[test]
    fn unrequired_mode_reports_an_absent_toolchain_as_a_skip() {
        assert_eq!(
            GO.require_available(Resolution::Absent, false),
            None,
            "an absent, unrequired toolchain must be reported as not-run rather than panicking"
        );
    }

    #[test]
    fn resolve_waits_for_path_lock_before_caching_availability() {
        static RUSTC: ToolchainGate = ToolchainGate {
            name: "path-lock-regression-rustc",
            binary: if cfg!(windows) { "rustc.exe" } else { "rustc" },
            version_arg: "--version",
            probe: CapabilityProbe::VersionOnly,
            require_env: "ALEF_REQUIRE_PATH_LOCK_REGRESSION_RUSTC",
        };
        let path_lock = PATH_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let expected = which::which(RUSTC.binary).expect("cargo tests require rustc on PATH");
        assert!(expected.is_absolute(), "which must resolve rustc to an absolute path");

        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (resolved_tx, resolved_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            started_tx.send(()).expect("signal resolve start");
            resolved_tx.send(RUSTC.resolve()).expect("send resolution");
        });
        started_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("resolve worker started");
        match resolved_rx.recv_timeout(std::time::Duration::from_millis(500)) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(error) => panic!("resolve worker disconnected while PATH was guarded: {error}"),
            Ok(_) => panic!("resolve bypassed the PATH lock"),
        }

        drop(path_lock);
        let resolved = resolved_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("resolve completed after the PATH lock was released");
        worker.join().expect("resolve worker completed");
        match resolved {
            Resolution::Available(path) => assert_eq!(path, expected),
            Resolution::Absent => panic!("rustc remained absent after PATH was restored"),
            Resolution::Unusable(diagnostic) => panic!("rustc was unexpectedly unusable: {diagnostic}"),
        }
    }

    #[test]
    fn should_leave_empty_or_absent_ruby_bindings_to_path_resolution() {
        assert_eq!(explicit_ruby(None), None);
        assert_eq!(explicit_ruby(Some("".into())), None);
    }

    #[test]
    fn should_reject_relative_or_directory_ruby_bindings() {
        let directory = tempfile::tempdir().expect("directory binding control");
        for path in [PathBuf::from("ruby"), directory.path().to_path_buf()] {
            let panic = std::panic::catch_unwind(|| explicit_ruby(Some(path.into_os_string())))
                .expect_err("invalid Ruby binding must fail before PATH resolution");
            let diagnostic = panic.downcast_ref::<String>().expect("string diagnostic");
            assert!(diagnostic.contains("ALEF_TEST_RUBY_EXECUTABLE"), "{diagnostic}");
        }
    }

    #[test]
    fn should_bind_ruby_to_the_explicit_runtime_instead_of_poisoned_path() {
        const TEST: &str = concat!(
            "test_support::toolchain::tests::",
            "should_bind_ruby_to_the_explicit_runtime_instead_of_poisoned_path"
        );
        if crate::test_support::run_in_isolated_process(TEST) {
            return;
        }
        let selected = fake_toolchains(false);
        let poisoned = fake_toolchains(true);
        // ~keep Only this isolated child mutates its process environment.
        unsafe {
            std::env::set_var("ALEF_TEST_RUBY_EXECUTABLE", &selected.ruby);
            std::env::set_var("PATH", poisoned.ruby.parent().unwrap());
        }
        let Resolution::Available(path) = RUBY.resolve() else {
            panic!("explicit Ruby must override poisoned PATH");
        };
        assert_eq!(path, selected.ruby);
    }

    #[test]
    fn should_reject_a_missing_explicit_ruby_without_using_path() {
        const TEST: &str = concat!(
            "test_support::toolchain::tests::",
            "should_reject_a_missing_explicit_ruby_without_using_path"
        );
        if crate::test_support::run_in_isolated_process(TEST) {
            return;
        }
        let fallback = fake_toolchains(false);
        let missing = fallback.ruby.with_file_name("missing-ruby");
        // ~keep Only this isolated child mutates its process environment.
        unsafe {
            std::env::set_var("ALEF_TEST_RUBY_EXECUTABLE", &missing);
            std::env::set_var("PATH", fallback.ruby.parent().unwrap());
        }
        let panic = std::panic::catch_unwind(|| {
            RUBY.resolve();
        })
        .expect_err("an invalid explicit Ruby must fail instead of falling back to PATH");
        let diagnostic = panic.downcast_ref::<String>().expect("string diagnostic");
        assert!(diagnostic.contains("ALEF_TEST_RUBY_EXECUTABLE"), "{diagnostic}");
    }

    #[test]
    fn deterministic_capability_controls_accept_real_work_for_every_probed_language() {
        let tools = fake_toolchains(false);

        GO.probe(&tools.go).expect("Go control performs a build");
        SWIFT
            .probe(&tools.swift)
            .expect("Swift control compiles Foundation source");
        RUBY.probe(&tools.ruby).expect("Ruby control loads JSON");
    }

    #[test]
    fn version_only_tools_are_unusable_for_every_capability_probe() {
        let tools = fake_toolchains(true);

        for (gate, binary) in [(&GO, &tools.go), (&SWIFT, &tools.swift), (&RUBY, &tools.ruby)] {
            let Err(diagnostic) = gate.probe(binary) else {
                panic!("{} version-only control unexpectedly passed", gate.name());
            };
            assert!(
                diagnostic.contains("deliberately-broken"),
                "{} lost the real capability diagnostic: {diagnostic}",
                gate.name()
            );
        }
    }

    struct FakeToolchains {
        _root: tempfile::TempDir,
        go: PathBuf,
        swift: PathBuf,
        ruby: PathBuf,
    }

    fn fake_toolchains(broken: bool) -> FakeToolchains {
        let root = tempfile::tempdir().expect("fake toolchain root");
        let directory = root.path().join(if broken { "broken" } else { "working" });
        std::fs::create_dir(&directory).expect("create fake toolchain directory");
        let source = root.path().join("fake_tool.rs");
        let compiled = root
            .path()
            .join(if cfg!(windows) { "fake_tool.exe" } else { "fake_tool" });
        std::fs::write(&source, FAKE_TOOL_SOURCE).expect("write fake tool source");
        let rustc = {
            // Test helpers share the process PATH with PathWithoutToolGuard. ~keep
            let _path = PATH_LOCK.lock().unwrap_or_else(|error| error.into_inner());
            which::which("rustc").expect("cargo tests require rustc")
        };
        let output = std::process::Command::new(rustc)
            .arg(&source)
            .arg("-o")
            .arg(&compiled)
            .output()
            .expect("compile fake tool");
        assert!(output.status.success(), "fake tool compile failed: {output:?}");

        let named = |name: &str| {
            let path = directory.join(if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.to_owned()
            });
            std::fs::copy(&compiled, &path).expect("copy fake tool");
            path
        };
        let go = named("go");
        let swift = named("swift");
        let _swiftc = named("swiftc");
        let ruby = named("ruby");
        FakeToolchains {
            _root: root,
            go,
            swift,
            ruby,
        }
    }

    const FAKE_TOOL_SOURCE: &str = r#"
use std::path::PathBuf;

fn main() {
    let executable = std::env::current_exe().unwrap();
    let name = executable.file_stem().unwrap().to_string_lossy();
    let broken = executable.parent().unwrap().file_name().unwrap() == "broken";
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("version" | "--version")) {
        return;
    }
    if broken {
        eprintln!("deliberately-broken capability");
        std::process::exit(42);
    }
    let output = if name.starts_with("go") {
        assert_eq!(args.first().map(String::as_str), Some("build"));
        args.iter().position(|arg| arg == "-o").map(|index| PathBuf::from(&args[index + 1]))
    } else if name.starts_with("swiftc") {
        let source = std::fs::read_to_string(&args[0]).unwrap();
        assert!(source.contains("import Foundation"));
        args.iter().position(|arg| arg == "-o").map(|index| PathBuf::from(&args[index + 1]))
    } else if name.starts_with("ruby") {
        assert_eq!(args, ["-e", "require \"json\""]);
        None
    } else {
        panic!("unexpected fake tool invocation: {name} {args:?}");
    };
    if let Some(path) = output {
        std::fs::write(path, b"probe").unwrap();
    }
}
"#;

    fn tally_of(name: &'static str) -> Tally {
        lock().tallies.get(name).copied().unwrap_or_default()
    }
}
