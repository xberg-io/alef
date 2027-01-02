//! The Kotlin/Native bindings compile against the generated FFI crate and pass every converted
//! shape through it.

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::kotlin::KotlinBackend;
use alef::core::backend::Backend;
use alef::core::config::KotlinTarget;
use ffi_cancel::{run, write};
use std::path::PathBuf;
use std::process::Command;

const FIXTURE: &str = include_str!("fixtures/kotlin_native/values.rs.txt");
const PROBE: &str = include_str!("fixtures/kotlin_native/Probe.kt");

/// A tool of the Kotlin/Native distribution: from `KOTLIN_NATIVE_HOME` when set, else from `PATH`.
fn tool(name: &str) -> Command {
    match std::env::var_os("KOTLIN_NATIVE_HOME") {
        Some(home) => Command::new(PathBuf::from(home).join("bin").join(name)),
        None => Command::new(name),
    }
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a Kotlin/Native distribution and a host it targets"]
fn should_pass_every_converted_shape_from_kotlin_native() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare(root, FIXTURE);
    let library = ffi_cancel::build_library(root, &api, &config);

    let package = root.join("packages/kotlin-native");
    let mut sources = Vec::new();
    for file in KotlinBackend.generate_bindings(&api, &config).expect("bindings") {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.extension().is_some_and(|extension| extension == "kt") {
            sources.push(path);
        }
    }
    assert_eq!(sources.len(), 1, "one generated Kotlin source");
    let bindings = std::fs::read_to_string(&sources[0]).expect("generated source");
    assert!(!bindings.contains("fun echoGuarded("), "{bindings}");
    let probe = root.join("Probe.kt");
    write(&probe, PROBE);

    // The name the `.def` file links, whatever Cargo called the artifact.
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).expect("library directory");
    let linked = lib.join(format!(
        "{}sample_ffi{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    std::fs::copy(&library, linked).expect("copy native library");

    run(tool("cinterop")
        .arg("-def")
        .arg(package.join("sample-core.def"))
        .arg("-compiler-option")
        .arg(format!("-I{}", root.join("crates/sample-core-ffi/include").display()))
        .arg("-o")
        .arg(root.join("sample"))
        .current_dir(root));
    run(tool("konanc")
        .args(&sources)
        .arg(&probe)
        .arg("-library")
        .arg(root.join("sample.klib"))
        // Kotlin/Native links against an older glibc than the one that built the library; the
        // generated Gradle build passes the same option.
        .arg("-linker-options")
        .arg(format!("-L{} --allow-shlib-undefined", lib.display()))
        .arg("-o")
        .arg(root.join("probe"))
        .current_dir(root));

    let output = run(Command::new(root.join("probe.kexe")).env("LD_LIBRARY_PATH", &lib));
    assert_eq!(output.trim_end(), "kotlin/native: 91 checks passed");
}

const ERRORS: &str = include_str!("fixtures/kotlin_native/errors.rs.txt");
const ERROR_PROBE: &str = include_str!("fixtures/kotlin_native/ErrorProbe.kt");

/// Compiles the generated error classes and throw sites to a klib, for `KOTLIN_NATIVE_TARGET` or
/// the host. Nothing is linked or run, so a host that cannot link its own binaries can cross-compile.
#[test]
#[ignore = "requires Cargo FFI dependencies and a Kotlin/Native distribution"]
fn should_compile_every_typed_error_shape_for_kotlin_native() {
    for mode in ["native", "multiplatform"] {
        compile_errors(mode);
    }
}

fn compile_errors(mode: &str) {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, mut config) = ffi_cancel::prepare(root, &format!("{FIXTURE}{ERRORS}"));
    config.kotlin.as_mut().expect("kotlin").target = match mode {
        "native" => KotlinTarget::Native,
        _ => KotlinTarget::Multiplatform,
    };
    ffi_cancel::build_library(root, &api, &config);

    let mut common = Vec::new();
    let mut native = Vec::new();
    let mut definition = None;
    for file in KotlinBackend.generate_bindings(&api, &config).expect("bindings") {
        let path = root.join(&file.path);
        write(&path, &file.content);
        let text = path.to_string_lossy().into_owned();
        if text.ends_with(".def") {
            definition = Some(path);
        } else if text.contains("/commonMain/") {
            common.push(path);
        } else if text.ends_with(".kt") && !text.contains("/jvmMain/") {
            native.push(path);
        }
    }
    // The probe is a native source of the same module.
    let probe = root.join("ErrorProbe.kt");
    let package = config.kotlin_package();
    let package = match mode {
        "multiplatform" if package == config.java_package() => format!("{package}.kt"),
        _ => package,
    };
    write(
        &probe,
        &ERROR_PROBE.replacen("package sample", &format!("package {package}"), 1),
    );
    native.push(probe);

    let target = std::env::var("KOTLIN_NATIVE_TARGET").ok();
    let mut cinterop = tool("cinterop");
    let mut konanc = tool("konanc");
    if let Some(target) = &target {
        cinterop.arg("-target").arg(target);
        konanc.arg("-target").arg(target);
    }
    run(cinterop
        .arg("-def")
        .arg(definition.expect("cinterop definition"))
        .arg("-compiler-option")
        .arg(format!("-I{}", root.join("crates/sample-core-ffi/include").display()))
        .arg("-o")
        .arg(root.join("sample"))
        .current_dir(root));
    if !common.is_empty() {
        let list = |paths: &[PathBuf]| paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>();
        konanc.args(["-Xmulti-platform", "-Xexpect-actual-classes"]);
        konanc.arg(format!("-Xcommon-sources={}", list(&common).join(",")));
    }
    run(konanc
        .args(&common)
        .args(&native)
        .arg("-library")
        .arg(root.join("sample.klib"))
        .args(["-p", "library"])
        .arg("-o")
        .arg(root.join("bindings"))
        .current_dir(root));
}

/// CI installs the compiler version the generated Gradle build asks for.
#[test]
fn ci_installs_the_kotlin_version_the_generated_build_uses() {
    let workflow = include_str!("../.github/workflows/ci.yml");
    let step = workflow
        .split("- name: Install Kotlin/Native\n")
        .nth(1)
        .and_then(|rest| rest.split("- name:").next())
        .expect("ci.yml installs Kotlin/Native");
    let version = format!(
        "version: \"{}\"",
        alef::core::template_versions::maven::KOTLIN_JVM_PLUGIN
    );
    assert!(step.contains(&version), "expected {version} in:\n{step}");
    assert!(step.contains("install-native: true"), "{step}");
    // setup-kotlin reuses a cached install of the same version without adding Kotlin/Native. ~keep
    let installs = workflow.matches(&version).count();
    assert_eq!(installs, 1, "another step installs the same Kotlin version first");
}
