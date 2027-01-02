//! Coverage of the bindings written in Rust (Node, PHP, R, C and the FFI layer): the suite's own
//! build compiles the binding crate with LLVM source coverage, and `llvm-cov` reports it.
//!
//! The flags go through `RUSTC_WORKSPACE_WRAPPER`, which adds to the project's own `rustflags`
//! instead of replacing them, as `RUSTFLAGS` would. Cargo keys its build cache on the wrapper, so
//! instrumented and ordinary artifacts do not mix.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use anyhow::Context as _;

use super::{Instrumentation, convert};
use crate::core::config::shell::quote_word;
use crate::core::config::{Language, ResolvedCrateConfig, resolve_output_dir};

/// The binding crate of one language and where its coverage data goes.
#[derive(Debug)]
pub struct RustGlue {
    language: Language,
    base_dir: PathBuf,
    /// The binding crate, relative to `base_dir`.
    crate_dir: String,
    /// Where the wrapper lists the files that carry the coverage mapping of what it compiled.
    objects: PathBuf,
    profiles: PathBuf,
    report: PathBuf,
    /// The files beside the crate that its host loads and the build writes again.
    loaded: Vec<PathBuf>,
}

/// The directory of the crate that implements `lang`'s binding, or `None` for a language whose
/// binding is not a Rust crate that the suite loads natively.
fn crate_dir(config: &ResolvedCrateConfig, lang: Language) -> Option<String> {
    let dir = match lang {
        Language::Node | Language::Php => {
            let suffix = lang.to_string();
            let default = format!("crates/{{name}}-{suffix}/src/");
            let sources = resolve_output_dir(config.output_paths.get(&suffix), &config.name, &default);
            let sources = sources.trim_end_matches('/');
            sources.strip_suffix("/src").unwrap_or(sources).to_string()
        }
        Language::R => format!("{}/src/rust", config.package_dir(Language::R)),
        Language::Ffi | Language::C => config.ffi_crate_relative_dir(),
        _ => return None,
    };
    Some(dir)
}

/// The compiler wrapper: instruments the crate in `crate_dir` and passes every other one through.
///
/// A static library does not carry the profiler runtime its objects refer to, so it is added to the
/// archive. A Node test runner kills its workers, so their counters are written as they change
/// ([`profile_pattern`]); `os` says what that takes: page-aligned sections on macOS, relocatable
/// counters elsewhere.
fn wrapper(crate_dir: &Path, lang: Language, os: &str) -> String {
    let mut flags = "-C instrument-coverage".to_string();
    if lang == Language::Node && os == "macos" {
        for section in ["cnts", "data", "bits"] {
            flags.push_str(&format!(
                " -C link-arg=-Wl,-sectalign,__DATA,__llvm_prf_{section},0x4000"
            ));
        }
    } else if lang == Language::Node {
        flags.push_str(" -C llvm-args=-runtime-counter-relocation");
    }
    // Nothing at a Linux link asks an archive for the profiler runtime, as clang's `-u` would, so
    // the runtime is linked into the crate's own object, which the consumer does pull.
    let add_runtime = if os == "linux" {
        r#"(cd "$members" && ar x "$archive") &&
    (cd "$members" && ld -r -o "$runtime/alef-$stem.o" "$stem".*.o "$runtime"/*.o && ar d "$archive" "$stem".*.o) &&
    (cd "$runtime" && ar rs "$archive" "alef-$stem.o")"#
    } else {
        r#"(cd "$runtime" && ar rs "$archive" ./*.o)"#
    };
    let crate_dir = quote_word(&crate_dir.display().to_string());
    format!(
        r#"#!/bin/sh
rustc=$1
shift
[ "${{CARGO_MANIFEST_DIR:-}}" -ef {crate_dir} ] || exec "$rustc" "$@"
name= out= extra= kinds= target= previous=
for argument in "$@"; do
    case $previous in
        --crate-name) name=$argument ;;
        --out-dir) out=$argument ;;
        --crate-type) kinds="$kinds $argument" ;;
        --target) target=$argument ;;
        -C) case $argument in extra-filename=*) extra=${{argument#extra-filename=}} ;; esac ;;
    esac
    previous=$argument
done
case "$name:$kinds" in
    :* | *: | build_script_* | *proc-macro*) exec "$rustc" "$@" ;;
esac
"$rustc" "$@" {flags} || exit
# Only a link produces something to report on, not `cargo check`.
case "$*" in *--emit=*link*) ;; *) exit 0 ;; esac
stem=$name$extra
archive=$out/lib$stem.a
members=$out/lib$stem.alef-objects
rm -rf "$members" && mkdir "$members" || exit
linked=
for library in "$out/lib$stem.dylib" "$out/lib$stem.so"; do
    if [ -f "$library" ]; then printf '%s\n' "$library" >>"$ALEF_COVERAGE_OBJECTS"; linked=1; break; fi
done
# `llvm-cov` reads no archive, `rlib` or static, so such a crate is reported from its objects.
if [ -z "$linked" ]; then
    for library in "$archive" "$out/lib$stem.rlib"; do
        [ -f "$library" ] || continue
        (cd "$members" && ar x "$library") || exit
        for object in "$members/$stem".*.o; do
            if grep -q __llvm_covmap "$object"; then printf '%s\n' "$object" >>"$ALEF_COVERAGE_OBJECTS"; fi
        done
        break
    done
fi
case $kinds in *staticlib*) ;; *) exit 0 ;; esac
libdir=$("$rustc" --print target-libdir ${{target:+--target "$target"}}) &&
    runtime=$(mktemp -d) &&
    (cd "$runtime" && ar x "$libdir"/libprofiler_builtins-*.rlib && rm -f lib.rmeta*) &&
    {add_runtime} &&
    rm -rf "$runtime"
"#
    )
}

/// The name of the raw profiles. `%c` writes a Node binding's counters as they change, so that a
/// killed test worker keeps them.
fn profile_pattern(lang: Language) -> &'static str {
    if lang == Language::Node {
        "%c%p-%m.profraw"
    } else {
        "%p-%m.profraw"
    }
}

/// The name of the library Cargo builds from the manifest in `crate_dir`.
fn library_name(crate_dir: &Path) -> anyhow::Result<Option<String>> {
    let path = crate_dir.join("Cargo.toml");
    let manifest: toml::Table = std::fs::read_to_string(&path)
        .with_context(|| format!("failed to read {}", path.display()))?
        .parse()
        .with_context(|| format!("failed to parse {}", path.display()))?;
    let name = |table: &str| manifest.get(table)?.get("name")?.as_str();
    Ok(name("lib")
        .or_else(|| name("package"))
        .map(|name| name.replace('-', "_")))
}

/// Where Cargo builds the crate, which `CARGO_TARGET_DIR` or a config file may have moved.
fn cargo_target_dir(crate_dir: &Path) -> Option<PathBuf> {
    let output = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version=1"])
        .current_dir(crate_dir)
        .output()
        .ok()?;
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    metadata["target_directory"].as_str().map(PathBuf::from)
}

/// The entries of `dir`, none when it does not exist.
fn entries(dir: &Path) -> anyhow::Result<Vec<std::fs::DirEntry>> {
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).with_context(|| format!("failed to read {}", dir.display())),
    };
    read.collect::<std::io::Result<_>>()
        .with_context(|| format!("failed to read {}", dir.display()))
}

fn directories(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let entries = entries(dir)?.into_iter().map(|entry| entry.path());
    Ok(entries.filter(|path| path.is_dir()).collect())
}

/// Whether git tracks `path`, or whether it cannot tell inside a repository.
fn tracked(path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return true;
    };
    let status = Command::new("git")
        .args(["ls-files", "--error-unmatch", "--"])
        .arg(name)
        .current_dir(dir)
        .output()
        .ok()
        .and_then(|output| output.status.code());
    match status {
        Some(1) => false,
        Some(0) => true,
        _ => dir.ancestors().any(|ancestor| ancestor.join(".git").exists()),
    }
}

/// Remove a build output: `path` only if it is a regular file, not a link, that git does not track.
fn remove_built(path: &Path) -> anyhow::Result<()> {
    if !std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file()) || tracked(path) {
        return Ok(());
    }
    std::fs::remove_file(path).with_context(|| format!("failed to remove {}", path.display()))
}

/// The names `napi build` gives this host's binding of the package in `crate_dir`, with and without
/// `--platform`. None when there is no `package.json` to name it.
fn node_bindings(crate_dir: &Path) -> Vec<PathBuf> {
    let Some(package) = std::fs::read_to_string(crate_dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
    else {
        return Vec::new();
    };
    let binary = package["napi"]["binaryName"]
        .as_str()
        .or_else(|| package["napi"]["name"].as_str())
        .unwrap_or("index");
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    let platform = match std::env::consts::OS {
        "macos" => format!("darwin-{arch}"),
        os if cfg!(target_env = "musl") => format!("{os}-{arch}-musl"),
        os => format!("{os}-{arch}-gnu"),
    };
    [format!("{binary}.node"), format!("{binary}.{platform}.node")]
        .map(|name| crate_dir.join(name))
        .to_vec()
}

fn make_executable(path: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .with_context(|| format!("failed to make {} executable", path.display()))?;
    }
    Ok(())
}

/// Prepare the instrumentation of `lang`'s binding crate, or `None` when it has none.
pub(super) fn instrumentation(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    reports: &Path,
    lang: Language,
) -> anyhow::Result<Option<Instrumentation>> {
    let Some(crate_dir) = crate_dir(config, lang) else {
        return Ok(None);
    };
    // The wrapper is a shell script.
    if cfg!(windows) {
        return Ok(None);
    }
    anyhow::ensure!(
        std::env::var_os("RUSTC_WORKSPACE_WRAPPER").is_none(),
        "[{lang}] coverage needs RUSTC_WORKSPACE_WRAPPER, which is already set"
    );
    let source = base_dir.join(&crate_dir);
    anyhow::ensure!(
        source.join("Cargo.toml").is_file() && source.join("src/lib.rs").is_file(),
        "[{lang}] no binding crate with `src/lib.rs` at {crate_dir}"
    );
    let script = reports.join(format!("{lang}.rustc-wrapper.sh"));
    std::fs::write(&script, wrapper(&source, lang, std::env::consts::OS))
        .with_context(|| format!("failed to write {}", script.display()))?;
    make_executable(&script)?;

    let loaded = match lang {
        Language::Node => node_bindings(&source),
        Language::R => {
            let package = config.r_package_name();
            let dir = source.parent().unwrap_or(&source);
            ["so", "dll"].map(|kind| dir.join(format!("{package}.{kind}"))).to_vec()
        }
        _ => Vec::new(),
    };
    let glue = RustGlue {
        loaded,
        language: lang,
        base_dir: base_dir.to_path_buf(),
        crate_dir,
        objects: reports.join(format!("{lang}.objects")),
        profiles: reports.join(format!("{lang}-profraw")),
        report: reports.join(format!("{lang}.lcov")),
    };
    let text = |path: &Path| path.display().to_string();
    Ok(Some(Instrumentation {
        env: vec![
            ("RUSTC_WORKSPACE_WRAPPER", text(&script)),
            // A compiler cache would answer from its store without running the wrapper.
            ("RUSTC_WRAPPER", String::new()),
            ("ALEF_COVERAGE_OBJECTS", text(&glue.objects)),
            ("LLVM_PROFILE_FILE", text(&glue.profiles.join(profile_pattern(lang)))),
        ],
        rust_glue: Some(glue),
        ..Instrumentation::default()
    }))
}

/// An `llvm-tools` binary of the toolchain that `base_dir` builds with.
fn llvm_tool(base_dir: &Path, name: &str) -> anyhow::Result<Command> {
    let output = Command::new("rustc")
        .args(["--print", "target-libdir"])
        .current_dir(base_dir)
        .output()
        .context("failed to run rustc")?;
    anyhow::ensure!(output.status.success(), "rustc --print target-libdir failed");
    let libdir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let tool = libdir
        .parent()
        .context("target libdir has no parent")?
        .join("bin")
        .join(name);
    anyhow::ensure!(
        tool.is_file(),
        "{name} not found; install it with `rustup component add llvm-tools`"
    );
    Ok(Command::new(tool))
}

fn run(mut command: Command) -> anyhow::Result<Vec<u8>> {
    let output = command.output().with_context(|| format!("failed to run {command:?}"))?;
    anyhow::ensure!(
        output.status.success(),
        "{command:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

impl RustGlue {
    /// Before the suite's build: forget the last run's data, and make the build compile the crate
    /// again so that the list of artifacts describes this run.
    pub fn start(&self) -> anyhow::Result<()> {
        self.discard_counts()?;
        self.remove_outputs()?;
        std::fs::write(&self.objects, "").with_context(|| format!("failed to write {}", self.objects.display()))?;
        let lib = self.base_dir.join(&self.crate_dir).join("src/lib.rs");
        std::fs::File::options()
            .write(true)
            .open(&lib)
            .and_then(|file| file.set_modified(SystemTime::now()))
            .with_context(|| format!("failed to touch {}", lib.display()))
    }

    /// Remove what an earlier build of the crate left for the suite to load. A build step that skips
    /// on an existing output, as the generated R `Makevars` does on its static library, would
    /// otherwise keep the uninstrumented one and never run Cargo. Only the exact files this build
    /// writes go: see [`remove_built`].
    fn remove_outputs(&self) -> anyhow::Result<()> {
        for path in &self.loaded {
            remove_built(path)?;
        }
        let crate_dir = self.base_dir.join(&self.crate_dir);
        let Some(library) = library_name(&crate_dir)? else {
            return Ok(());
        };
        let outputs: Vec<String> = ["a", "so", "dylib", "rlib"]
            .iter()
            .map(|kind| format!("lib{library}.{kind}"))
            .chain(["dll", "lib"].iter().map(|kind| format!("{library}.{kind}")))
            .collect();
        let mut targets = BTreeSet::from([self.base_dir.join("target"), crate_dir.join("target")]);
        targets.extend(cargo_target_dir(&crate_dir));
        for target in targets {
            // `<profile>`, and `<triple>/<profile>` for a build with `--target`.
            for first in directories(&target)? {
                for dir in directories(&first)?.into_iter().chain([first.clone()]) {
                    for output in &outputs {
                        remove_built(&dir.join(output))?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Forget the counts written so far: a build that loads what it built, as `R CMD INSTALL` does,
    /// must not count as the suite running the binding.
    pub fn discard_counts(&self) -> anyhow::Result<()> {
        match std::fs::remove_dir_all(&self.profiles) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("failed to remove {}", self.profiles.display()));
            }
            _ => {}
        }
        std::fs::create_dir_all(&self.profiles).with_context(|| format!("failed to create {}", self.profiles.display()))
    }

    /// After the suite: write `<language>.lcov`, or fail when there is nothing it measured.
    pub fn report(&self) -> anyhow::Result<()> {
        let Self {
            language, crate_dir, ..
        } = self;
        let log = std::fs::read_to_string(&self.objects)
            .with_context(|| format!("failed to read {}", self.objects.display()))?;
        let objects: BTreeSet<&Path> = log.lines().map(Path::new).filter(|path| path.is_file()).collect();
        anyhow::ensure!(
            !objects.is_empty(),
            "[{language}] {crate_dir} was not compiled by the suite's `before` or `e2e` commands; add its build to \
             `[crates.test.{language}] before`"
        );
        let mut profiles = Vec::new();
        for entry in
            std::fs::read_dir(&self.profiles).with_context(|| format!("failed to read {}", self.profiles.display()))?
        {
            profiles.push(entry?.path());
        }
        anyhow::ensure!(
            !profiles.is_empty(),
            "[{language}] the suite ran no instrumented code of {crate_dir}: it loaded another build, or its process \
             was killed before writing its counters"
        );

        let merged = self.profiles.join("merged.profdata");
        let mut merge = llvm_tool(&self.base_dir, "llvm-profdata")?;
        merge.args(["merge", "-sparse", "-o"]).arg(&merged).args(&profiles);
        run(merge)?;
        let mut export = llvm_tool(&self.base_dir, "llvm-cov")?;
        export.args(["export", "-format=lcov"]);
        export.arg(format!("-instr-profile={}", merged.display()));
        for (index, object) in objects.iter().enumerate() {
            if index > 0 {
                export.arg("-object");
            }
            export.arg(object);
        }
        let lcov = String::from_utf8(run(export)?).context("llvm-cov wrote a report that is not UTF-8")?;
        let lcov = convert::under(
            &convert::repository_paths(&lcov, &self.base_dir, None),
            &format!("{crate_dir}/src"),
        );
        let covered = lcov
            .lines()
            .filter_map(|line| line.strip_prefix("DA:")?.split(',').nth(1))
            .any(|hits| hits != "0");
        anyhow::ensure!(
            covered,
            "[{language}] the suite ran no instrumented code of {crate_dir}"
        );
        std::fs::write(&self.report, lcov).with_context(|| format!("failed to write {}", self.report.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(extra: &str) -> ResolvedCrateConfig {
        let parsed: crate::core::config::NewAlefConfig = toml::from_str(&format!(
            "[workspace]\nlanguages = [\"ffi\", \"node\", \"php\", \"r\"]\n[[crates]]\nname = \"lib\"\n\
             sources = [\"src/lib.rs\"]\n{extra}"
        ))
        .expect("config parses");
        parsed.resolve().expect("config resolves").remove(0)
    }

    #[test]
    fn each_rust_binding_has_its_crate_and_other_languages_have_none() {
        let dirs = |config: &ResolvedCrateConfig| {
            [
                Language::Node,
                Language::Php,
                Language::R,
                Language::Ffi,
                Language::C,
                Language::Wasm,
                Language::Zig,
                Language::Go,
            ]
            .map(|lang| crate_dir(config, lang))
        };
        let some = |dir: &str| Some(dir.to_string());

        assert_eq!(
            dirs(&config("")),
            [
                some("crates/lib-node"),
                some("crates/lib-php"),
                some("packages/r/src/rust"),
                some("crates/lib-ffi"),
                some("crates/lib-ffi"),
                None,
                None,
                None
            ]
        );
        let moved = config("[crates.output]\nnode = \"bindings/node/src/\"\nffi = \"bindings/ffi/src/\"\n");
        assert_eq!(crate_dir(&moved, Language::Node), some("bindings/node"));
        assert_eq!(crate_dir(&moved, Language::C), some("bindings/ffi"));
    }

    #[test]
    fn a_node_binding_writes_its_counters_as_they_change_on_macos_and_linux() {
        let dir = Path::new("/work/crates/lib-node");
        let flags = |lang, os| wrapper(dir, lang, os);

        assert!(flags(Language::Node, "linux").contains("-C llvm-args=-runtime-counter-relocation"));
        assert!(flags(Language::Node, "macos").contains("__llvm_prf_cnts,0x4000"));
        assert!(!flags(Language::Node, "linux").contains("sectalign"));
        assert!(!flags(Language::Ffi, "linux").contains("relocation"));
        // Nothing at a Linux link pulls the profiler runtime out of an archive, so it joins the crate.
        assert!(flags(Language::R, "linux").contains("ld -r -o"));
        assert!(!flags(Language::R, "macos").contains("ld -r -o"));
        assert_eq!(profile_pattern(Language::Node), "%c%p-%m.profraw");
        assert_eq!(profile_pattern(Language::Ffi), "%p-%m.profraw");
    }

    #[cfg(unix)]
    #[test]
    fn the_outputs_a_build_step_could_skip_on_are_removed_and_other_files_stay() {
        let workspace = tempfile::tempdir().expect("workspace");
        let root = workspace.path();
        let write = |path: &str, content: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
            std::fs::write(path, content).expect("file");
        };
        write("packages/r/src/rust/Cargo.toml", "[package]\nname = \"lib-r\"\n");
        write("packages/r/src/rust/src/lib.rs", "");
        let outputs = [
            "packages/r/src/rust/target/release/liblib_r.a",
            "packages/r/src/rust/target/x86_64-pc-windows-gnu/release/lib_r.lib",
            "packages/r/src/lib.so",
        ];
        let others = [
            "packages/r/src/rust/target/release/libother.a",
            "packages/r/src/entrypoint.c",
        ];
        for path in outputs.iter().chain(&others) {
            write(path, "");
        }

        let prepared = instrumentation(&config(""), root, root, Language::R).expect("prepare");
        let glue = prepared.and_then(|prepared| prepared.rust_glue).expect("glue");
        glue.start().expect("start");

        assert_eq!(outputs.map(|path| root.join(path).exists()), [false; 3]);
        assert_eq!(others.map(|path| root.join(path).exists()), [true; 2]);
    }

    /// Only what the rebuild writes again may go: not another platform's binding, a vendored
    /// library, a committed file or a link, whatever its name.
    #[cfg(unix)]
    #[test]
    fn foreign_vendored_committed_and_linked_files_are_not_removed() {
        let workspace = tempfile::tempdir().expect("workspace");
        let root = workspace.path();
        let write = |path: &str, content: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
            std::fs::write(path, content).expect("file");
        };
        for dir in ["crates/lib-node", "packages/r/src/rust"] {
            write(&format!("{dir}/src/lib.rs"), "");
        }
        write("crates/lib-node/Cargo.toml", "[package]\nname = \"lib-node\"\n");
        write("packages/r/src/rust/Cargo.toml", "[package]\nname = \"lib-r\"\n");
        write("crates/lib-node/package.json", r#"{"napi": {"binaryName": "addon"}}"#);
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        let host = match (cfg!(target_os = "macos"), cfg!(target_env = "musl")) {
            (true, _) => format!("darwin-{arch}"),
            (false, true) => format!("linux-{arch}-musl"),
            (false, false) => format!("linux-{arch}-gnu"),
        };
        let rebuilt = [
            format!("crates/lib-node/addon.{host}.node"),
            "packages/r/src/lib.so".to_string(),
        ];
        let kept = [
            "crates/lib-node/addon.win32-x64-msvc.node",
            "crates/lib-node/vendored.node",
            "packages/r/src/libvendored.so",
            "packages/r/src/vendored.dll",
        ];
        // Names the rebuild does write, but these are the repository's or point elsewhere.
        let committed = ["crates/lib-node/addon.node", "packages/r/src/lib.dll"];
        let linked = "target/release/liblib_node.so";
        for path in rebuilt
            .iter()
            .map(String::as_str)
            .chain(kept)
            .chain(committed)
            .chain(["vendor/liblib_node.so"])
        {
            write(path, "");
        }
        std::fs::create_dir_all(root.join("target/release")).expect("target");
        std::os::unix::fs::symlink(root.join("vendor/liblib_node.so"), root.join(linked)).expect("link");
        for arguments in [vec!["init", "-q"], [vec!["add", "-f"], committed.to_vec()].concat()] {
            let status = Command::new("git").args(arguments).current_dir(root).status();
            assert!(status.expect("git").success());
        }

        for lang in [Language::Node, Language::R] {
            let prepared = instrumentation(&config(""), root, root, lang).expect("prepare");
            let glue = prepared.and_then(|prepared| prepared.rust_glue).expect("glue");
            glue.start().expect("start");
        }

        for path in kept.into_iter().chain(committed).chain([linked]) {
            assert!(root.join(path).symlink_metadata().is_ok(), "{path} was removed");
        }
        for path in &rebuilt {
            assert!(!root.join(path).exists(), "{path} was kept");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_run_without_a_build_of_the_crate_fails_and_writes_no_report() {
        let workspace = tempfile::tempdir().expect("workspace");
        let root = workspace.path();
        std::fs::create_dir_all(root.join("crates/lib-ffi/src")).expect("crate");
        std::fs::write(root.join("crates/lib-ffi/Cargo.toml"), "").expect("manifest");
        std::fs::write(root.join("crates/lib-ffi/src/lib.rs"), "").expect("source");

        let prepared = instrumentation(&config(""), root, root, Language::Ffi)
            .expect("prepare")
            .expect("ffi is instrumented");
        let glue = prepared.rust_glue.expect("glue");
        glue.start().expect("start");
        let error = glue.report().expect_err("nothing was compiled");

        assert!(error.to_string().contains("was not compiled"), "{error}");
        assert!(!root.join("ffi.lcov").exists());
        assert!(
            instrumentation(&config(""), root, root, Language::Node).is_err(),
            "no node crate"
        );
    }
}
