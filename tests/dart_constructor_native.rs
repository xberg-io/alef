//! alef#1241: the flutter_rust_bridge bindings alef generates, compiled and driven from Dart.
//! A number the Rust type cannot hold fails naming the field, and with `constructor_defaults` a
//! constructor without arguments builds the Rust default.

use alef::backends::dart::{
    DartBackend, apply_constructor_defaults, fix_handler_executor_calls, repair_undefined_dart_fn_decoders,
    rewrite_frb_sealed_variants,
};
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use std::path::Path;
use std::process::Command;

const CORE: &str = include_str!("fixtures/dart_constructor_native/core.rs");

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn rewrite(path: &Path, apply: impl FnOnce(&str) -> String) {
    let source = std::fs::read_to_string(path).expect("FRB output");
    write(path, &apply(&source));
}

fn run(root: &Path, program: &str, arguments: &[&str]) -> String {
    let output = Command::new(program)
        .args(arguments)
        .current_dir(root)
        .env("CARGO_TARGET_DIR", root.join("rust/target"))
        .output()
        .unwrap_or_else(|error| panic!("{program}: {error}"));
    assert!(
        output.status.success(),
        "{program} {arguments:?}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

/// The classes and enums of the generated `lib.dart`, followed by `probe`: compiled for the web,
/// where `PlatformInt64` is a `BigInt` and integer literals are JavaScript numbers. The package as
/// a whole imports `dart:ffi` for its native loader, so only the data classes are compiled.
fn run_on_web(root: &Path, library: &str, probe: &str) -> String {
    let mut source = String::from(
        "import 'dart:typed_data';\nimport 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';\n",
    );
    let mut inside = false;
    for line in library.lines() {
        inside |= line.starts_with("class ") || line.starts_with("enum ");
        if inside {
            source.push_str(line);
            source.push('\n');
            inside = !(line == "}" || line.starts_with("enum ") && line.ends_with('}'));
        }
    }
    write(&root.join("web_check.dart"), &format!("{source}\n{probe}"));
    run(root, "dart", &["compile", "js", "web_check.dart", "-o", "web_check.js"]);
    run(root, "node", &["web_check.js"])
}

/// Generate the bridge and facade, run FRB codegen, apply the rewrites `alef build` applies to its
/// output, compile the native library and run `script` against it. `web_probe` is also run against
/// the data classes compiled for the web.
fn drive(script: &str, web_probe: Option<&str>) -> String {
    let directory = tempfile::Builder::new()
        .prefix("alef-dart-constructor-")
        .tempdir()
        .expect("tempdir");
    let root = directory.path();
    let source = root.join("core/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("core/Cargo.toml"),
        include_str!("fixtures/dart_constructor_native/core_Cargo.toml"),
    );
    write(
        &root.join("rust/Cargo.toml"),
        include_str!("fixtures/dart_constructor_native/bridge_Cargo.toml"),
    );
    write(
        &root.join("pubspec.yaml"),
        include_str!("fixtures/dart_constructor_native/pubspec.yaml"),
    );
    write(&root.join("check.dart"), script);

    let api = alef::extract::extractor::extract(&[&source], "range-sample", "1.0.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"range-sample\"\nsources = [\"src/lib.rs\"]\n\
         [crates.dart]\nconstructor_defaults = true\n",
    )
    .expect("configuration");
    let config = raw.resolve().expect("resolves").remove(0);
    let mut mirror = None;
    for file in DartBackend.generate_bindings(&api, &config).expect("generates") {
        let relative = file.path.strip_prefix("packages/dart").expect("Dart package file");
        if relative == Path::new("rust/src/lib.rs") {
            mirror = Some(file.content.clone());
        } else if !relative.starts_with("lib") {
            continue;
        }
        write(&root.join(relative), &file.content);
    }
    let mirror = mirror.expect("bridge source");

    run(root, "dart", &["pub", "get"]);
    run(
        root,
        "flutter_rust_bridge_codegen",
        &[
            "generate",
            "--rust-root",
            "rust",
            "--rust-input",
            "crate",
            "--rust-output",
            "rust/src/frb_generated.rs",
            "--dart-root",
            ".",
            "--dart-output",
            "lib/src/range_sample_bridge_generated",
            "--no-add-mod-to-lib",
            "--no-web",
            "--no-deps-check",
            "--no-auto-upgrade-dependency",
            "--stop-on-error",
        ],
    );
    let bridge = root.join("lib/src/range_sample_bridge_generated");
    rewrite(&bridge.join("lib.dart"), |source| {
        let source = rewrite_frb_sealed_variants(source, &config.dart_pubspec_name());
        apply_constructor_defaults(&source, &mirror).expect("constructor defaults")
    });
    rewrite(&bridge.join("frb_generated.dart"), |source| {
        let source = rewrite_frb_sealed_variants(source, &config.dart_pubspec_name());
        repair_undefined_dart_fn_decoders(&fix_handler_executor_calls(&source))
    });

    let web = web_probe.map(|probe| {
        let library = std::fs::read_to_string(bridge.join("lib.dart")).expect("FRB output");
        run_on_web(root, &library, probe)
    });

    run(root, "cargo", &["build", "--manifest-path", "rust/Cargo.toml"]);
    let library = root.join("rust/target/debug").join(format!(
        "{}range_sample_dart{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    let output = run(
        root,
        "dart",
        &["run", "check.dart", library.to_str().expect("UTF-8 path")],
    );
    web.unwrap_or_default() + &output
}

#[test]
#[ignore = "requires Dart and flutter_rust_bridge_codegen 2.13.0"]
fn should_reject_out_of_range_numbers_from_dart_naming_the_field() {
    let output = drive(include_str!("fixtures/dart_constructor_native/range.dart"), None);
    assert!(output.ends_with("range_cases=40\n"), "{output}");
}

#[test]
#[ignore = "requires Dart, Node and flutter_rust_bridge_codegen 2.13.0"]
fn should_construct_the_rust_default_from_dart_without_arguments() {
    let output = drive(
        include_str!("fixtures/dart_constructor_native/defaults.dart"),
        Some(include_str!("fixtures/dart_constructor_native/web.dart")),
    );
    assert!(output.starts_with("web_cases=5\n"), "{output}");
    assert!(output.ends_with("default_cases=7\n"), "{output}");
}

/// The `dart:ffi` style's data classes, built by freezed and json_serializable.
#[test]
#[ignore = "requires Dart"]
fn should_construct_ffi_classes_with_fallback_defaults() {
    let directory = tempfile::Builder::new()
        .prefix("alef-dart-ffi-constructor-")
        .tempdir()
        .expect("tempdir");
    let root = directory.path();
    let source = root.join("core/src/lib.rs");
    write(&source, include_str!("fixtures/dart_constructor_native/ffi_core.rs"));
    write(
        &root.join("pubspec.yaml"),
        include_str!("fixtures/dart_constructor_native/ffi_pubspec.yaml"),
    );
    write(
        &root.join("check.dart"),
        include_str!("fixtures/dart_constructor_native/ffi.dart"),
    );

    let api = alef::extract::extractor::extract(&[&source], "range-sample", "1.0.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"range-sample\"\nsources = [\"src/lib.rs\"]\n\
         [crates.dart]\nstyle = \"ffi\"\nconstructor_defaults = true\n",
    )
    .expect("configuration");
    let config = raw.resolve().expect("resolves").remove(0);
    for file in DartBackend.generate_bindings(&api, &config).expect("generates") {
        let relative = file.path.strip_prefix("packages/dart").expect("Dart package file");
        write(&root.join(relative), &file.content);
    }

    run(root, "dart", &["pub", "get"]);
    run(root, "dart", &["run", "build_runner", "build"]);
    let output = run(root, "dart", &["run", "check.dart"]);
    assert!(output.ends_with("ffi_cases=6\n"), "{output}");
}
