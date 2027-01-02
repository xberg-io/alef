//! `alef test --e2e --coverage` then `alef coverage` for the bindings written in Rust (Node, PHP, R,
//! C, the FFI layer and WebAssembly), against a minimal binding and suite with the real toolchains
//! (#1297). Each binding has one function the suite calls and one it does not, so the counts show
//! that it was measured. Unix only, like the instrumentation.
#![cfg(unix)]

use std::path::Path;
use std::process::{Command, Output};

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("source");
}

fn alef(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alef"))
        .current_dir(root)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .args(arguments)
        .output()
        .expect("run alef")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// A binding crate at `dir`, with its manifest and `lib.rs`.
fn crate_at(root: &Path, dir: &str, name: &str, kinds: &str, dependencies: &str, source: &str) {
    write(
        root,
        &format!("{dir}/Cargo.toml"),
        &format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
             [lib]\ncrate-type = [{kinds}]\n[dependencies]\n{dependencies}\n"
        ),
    );
    write(root, &format!("{dir}/src/lib.rs"), source);
}

fn workspace(root: &Path, member: Option<&str>) {
    let members = member.map(|dir| format!("\"{dir}\"")).unwrap_or_default();
    write(
        root,
        "Cargo.toml",
        &format!("[workspace]\nresolver = \"2\"\nmembers = [{members}]\nexclude = [\"packages/r/src/rust\"]\n"),
    );
    write(
        root,
        ".cargo/config.toml",
        // The instrumentation must keep the flags the project links its extensions with.
        "[target.'cfg(target_os = \"macos\")']\nrustflags = [\"-C\", \"link-arg=-Wl,-undefined,dynamic_lookup\"]\n",
    );
    write(root, "src/lib.rs", "pub fn run() {}\n");
}

fn configure(root: &Path, language: &str, before: &str, suite: &str) {
    write(
        root,
        "alef.toml",
        &format!(
            r#"
[workspace]
languages = ["{language}"]

[[crates]]
name = "lib"
sources = ["src/lib.rs"]
[crates.e2e]
fixtures = "fixtures"
output = "e2e"
[crates.e2e.call]
function = "run"

[crates.test.{language}]
precondition = "true"
before = '''{before}'''
e2e = '''{suite}'''
"#
        ),
    );
}

/// The `| language | covered / total |` row after an instrumented run.
fn measure(root: &Path, language: &str) -> String {
    let test = alef(root, &["test", "--e2e", "--coverage", "--lang", language]);
    assert!(test.status.success(), "{}", text(&test));
    let table = text(&alef(root, &["coverage"]));
    table
        .lines()
        .find(|line| line.starts_with(&format!("| {language} |")))
        .unwrap_or_else(|| panic!("no row for {language}:\n{table}"))
        .to_string()
}

const C_LIBRARY: &str = "#[unsafe(no_mangle)]\npub extern \"C\" fn used() -> i32 {\n    1\n}\n\n\
                         #[unsafe(no_mangle)]\npub extern \"C\" fn unused() -> i32 {\n    2\n}\n";
const C_PROGRAM: &str = "int used(void);\nint main(void) { return used() - 1; }\n";

fn ffi_project(root: &Path) {
    workspace(root, Some("crates/lib-ffi"));
    crate_at(
        root,
        "crates/lib-ffi",
        "lib-ffi",
        "\"cdylib\", \"staticlib\"",
        "",
        C_LIBRARY,
    );
    write(root, "e2e/c/main.c", C_PROGRAM);
}

#[test]
#[ignore = "requires cargo, the llvm-tools component and a C compiler"]
fn a_c_program_linked_to_the_shared_library_measures_the_ffi_crate() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    ffi_project(root);
    let suite =
        "cd e2e/c && cc main.c -L../../target/debug -llib_ffi -Wl,-rpath,$PWD/../../target/debug -o run && ./run";
    configure(root, "ffi", "cargo build -q -p lib-ffi", suite);

    // The second run finds everything built, and must still measure.
    let first = measure(root, "ffi");
    let second = measure(root, "ffi");

    assert_eq!(first, second);
    assert!(first.contains("| 3 / 6 |"), "{first}");
}

/// A static library needs the profiler runtime in its archive, or its consumer does not link.
#[test]
#[ignore = "requires cargo, the llvm-tools component and a C compiler"]
fn a_c_program_linked_to_the_static_library_measures_the_ffi_crate() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    ffi_project(root);
    let suite = "cd e2e/c && cc main.c ../../target/debug/liblib_ffi.a -lpthread -lm -o run && ./run";
    configure(root, "c", "cargo build -q -p lib-ffi", suite);

    let row = measure(root, "c");

    assert!(row.contains("| 3 / 6 |"), "{row}");
}

#[test]
#[ignore = "requires cargo, the llvm-tools component, a C compiler and crates.io"]
fn a_node_suite_measures_the_napi_crate() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    workspace(root, Some("crates/lib-node"));
    crate_at(
        root,
        "crates/lib-node",
        "lib-node",
        "\"cdylib\"",
        "napi = \"3\"\nnapi-derive = \"3\"",
        "use napi_derive::napi;\n\n#[napi]\npub fn used() -> u32 {\n    1\n}\n\n#[napi]\npub fn unused() -> u32 {\n    2\n}\n",
    );
    // A test runner's worker is killed, not exited: on macOS the counts must be written anyway.
    let end = if cfg!(target_os = "macos") {
        "process.kill(process.pid, \"SIGKILL\")"
    } else {
        "process.exit(0)"
    };
    write(
        root,
        "e2e/node/suite.cjs",
        &format!(
            "const assert = require(\"node:assert\");\nconst fs = require(\"node:fs\");\n\
             assert.strictEqual(require(\"./lib.node\").used(), 1);\nfs.writeFileSync(\"passed\", \"\");\n{end};\n"
        ),
    );
    let build = "cargo build -q -p lib-node && cp target/debug/liblib_node.$(test -f target/debug/liblib_node.dylib \
                 && echo dylib || echo so) e2e/node/lib.node";
    let suite = "cd e2e/node && rm -f passed && (node suite.cjs; test -f passed)";
    configure(root, "node", build, suite);

    let row = measure(root, "node");

    assert!(row.contains("| 3 / 8 |"), "{row}");
}

#[test]
#[ignore = "requires cargo, the llvm-tools component, PHP with its headers and crates.io"]
fn a_php_suite_measures_the_extension_crate() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    workspace(root, Some("crates/lib-php"));
    crate_at(
        root,
        "crates/lib-php",
        "lib-php",
        "\"cdylib\"",
        "ext-php-rs = \"0.17.4\"",
        "use ext_php_rs::prelude::*;\n\n#[php_function]\npub fn used() -> i64 {\n    1\n}\n\n\
         #[php_function]\npub fn unused() -> i64 {\n    2\n}\n\n#[php_module]\n\
         pub fn get_module(module: ModuleBuilder) -> ModuleBuilder {\n    \
         module.function(wrap_function!(used)).function(wrap_function!(unused))\n}\n",
    );
    write(root, "e2e/php/suite.php", "<?php exit(used() === 1 ? 0 : 1);\n");
    let suite = "cd e2e/php && php -d extension=$(ls $PWD/../../target/debug/liblib_php.dylib \
                 $PWD/../../target/debug/liblib_php.so 2>/dev/null) suite.php";
    configure(root, "php", "cargo build -q -p lib-php", suite);

    let row = measure(root, "php");

    assert!(row.contains("| 3 / 6 |"), "{row}");
}

/// The R package as `alef scaffold` writes it: its `Makevars` runs Cargo only when the static
/// library is missing, and the crate is also an `rlib`.
#[test]
#[ignore = "requires cargo, the llvm-tools component, R and crates.io"]
fn an_r_suite_measures_the_extendr_crate_behind_the_generated_makevars() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    workspace(root, None);
    // The generated `PKG_LIBS` names R's Fortran libraries, which nothing here needs and which an
    // R installation without its compiler cannot link.
    write(root, "Makevars.user", "FLIBS =\n");
    let install = "mkdir -p e2e/r/library && R_MAKEVARS_USER=$PWD/Makevars.user R CMD INSTALL -l e2e/r/library \
                   packages/r";
    configure(root, "r", install, "cd e2e/r && Rscript suite.R");
    let config = std::fs::read_to_string(root.join("alef.toml")).expect("config");
    let config = config.replace(
        "sources = [\"src/lib.rs\"]\n",
        "sources = [\"src/lib.rs\"]\n[crates.scaffold]\nauthors = [\"A <a@example.com>\"]\ndescription = \"Lib.\"\n\
         repository = \"https://example.com/lib\"\nlicense = \"MIT\"\n[crates.r]\npackage_name = \"libr\"\n",
    );
    write(root, "alef.toml", &config);
    write(root, "LICENSE", "MIT\n");
    write(
        root,
        "Cargo.toml",
        "[package]\nname = \"lib\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [workspace]\nexclude = [\"packages/r/src/rust\"]\n",
    );
    let scaffold = alef(root, &["scaffold", "--lang", "r"]);
    assert!(scaffold.status.success(), "{}", text(&scaffold));
    let makevars = std::fs::read_to_string(root.join("packages/r/src/Makevars")).expect("generated Makevars");
    assert!(makevars.contains("\n$(STATLIB):\n"), "{makevars}");

    // The generated manifest depends on the core crate; this one keeps its name and crate types.
    crate_at(
        root,
        "packages/r/src/rust",
        "lib-r",
        "\"staticlib\", \"lib\"",
        "extendr-api = \"0.9\"\n[workspace]",
        "use extendr_api::prelude::*;\n\n#[extendr]\nfn used() -> i32 {\n    1\n}\n\n#[extendr]\n\
         fn unused() -> i32 {\n    2\n}\n\nextendr_module! {\n    mod libr;\n    fn used;\n    fn unused;\n}\n",
    );
    write(
        root,
        "packages/r/DESCRIPTION",
        "Package: libr\nTitle: Lib\nVersion: 0.1.0\nDescription: Lib.\nLicense: MIT\nEncoding: UTF-8\n",
    );
    write(root, "packages/r/NAMESPACE", "useDynLib(libr, .registration = TRUE)\n");
    write(
        root,
        "e2e/r/suite.R",
        "library(libr, lib.loc = \"library\")\nstopifnot(.Call(\"wrap__used\", PACKAGE = \"libr\") == 1L)\n",
    );

    // The second run finds the outputs of the first, which `make` would not rebuild.
    let first = measure(root, "r");
    let second = measure(root, "r");

    // `used` and the module registration run; the three lines of `unused` do not.
    assert_eq!(first, second);
    assert!(first.contains("| 5 / 8 |"), "{first}");
}

/// The WebAssembly package is measured through its JavaScript. The module stands in for
/// wasm-bindgen's output.
#[test]
#[ignore = "requires Node, pnpm and the npm registry (or a pnpm store with Vitest and its V8 provider)"]
fn a_wasm_suite_measures_the_package_javascript() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    workspace(root, None);
    write(
        root,
        "crates/lib-wasm/pkg/nodejs/lib.js",
        "\"use strict\";\nfunction used() {\n  return 1;\n}\nfunction unused() {\n  return 2;\n}\n\
         exports.used = used;\nexports.unused = unused;\n",
    );
    write(
        root,
        "e2e/wasm/package.json",
        "{\"private\": true, \"type\": \"module\", \"devDependencies\": \
         {\"vitest\": \"5.1.2\", \"@vitest/coverage-v8\": \"5.1.2\"}}\n",
    );
    write(root, "e2e/wasm/pnpm-workspace.yaml", "packages: []\n");
    write(
        root,
        "e2e/wasm/tests/lib.test.js",
        "import { expect, test } from \"vitest\";\n\
         import * as lib from \"../../../crates/lib-wasm/pkg/nodejs/lib.js\";\n\
         test(\"used\", () => expect(lib.used()).toBe(1));\n",
    );
    configure(root, "wasm", "true", "false");

    let row = measure(root, "wasm");

    assert!(row.contains("| 3 / 4 |"), "{row}");
}

/// A suite that runs an earlier build, or calls nothing, must fail and leave no report behind, even
/// when its build ran the library.
const BUILD_AND_RUN: &str = "cargo build -q -p lib-ffi && cc e2e/c/main.c -Ltarget/debug -llib_ffi \
                             -Wl,-rpath,$PWD/target/debug -o target/smoke && ./target/smoke";

#[test]
#[ignore = "requires cargo, the llvm-tools component and a C compiler"]
fn a_run_that_measures_nothing_fails() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    ffi_project(root);
    for (before, suite, reason) in [
        ("true", "true", "was not compiled"),
        ("cargo build -q -p lib-ffi", "true", "ran no instrumented code"),
        (BUILD_AND_RUN, "true", "ran no instrumented code"),
    ] {
        configure(root, "ffi", before, suite);

        let test = alef(root, &["test", "--e2e", "--coverage", "--lang", "ffi"]);

        assert!(!test.status.success(), "{suite}: {}", text(&test));
        assert!(text(&test).contains(reason), "{}", text(&test));
        let coverage = alef(root, &["coverage", "--min", "0"]);
        assert!(!coverage.status.success(), "{}", text(&coverage));
    }
}

/// Go, Java and C# stage and load the FFI library, so the FFI crate's `before` hook has to run
/// ahead of every suite, and again, instrumented, ahead of its own.
#[test]
fn every_before_hook_runs_ahead_of_the_suites_and_an_instrumented_one_runs_again() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    ffi_project(root);
    write(
        root,
        "alef.toml",
        r#"
[workspace]
languages = ["ffi", "go"]

[[crates]]
name = "lib"
sources = ["src/lib.rs"]
[crates.e2e]
fixtures = "fixtures"
output = "e2e"
[crates.e2e.call]
function = "run"

[crates.test.ffi]
precondition = "true"
before = 'echo "ffi-build ${RUSTC_WORKSPACE_WRAPPER:+instrumented}" >> order'
e2e = "true"

[crates.test.go]
precondition = "true"
e2e = "true"
e2e_coverage = "echo go-suite >> order"
"#,
    );

    // The FFI suite itself fails: its stand-in `before` compiles nothing.
    let test = alef(root, &["test", "--e2e", "--coverage"]);

    let order = std::fs::read_to_string(root.join("order")).unwrap_or_else(|_| panic!("{}", text(&test)));
    assert_eq!(
        order.lines().map(str::trim_end).collect::<Vec<_>>(),
        ["ffi-build", "go-suite", "ffi-build instrumented"],
        "{}",
        text(&test)
    );
}
