//! The generated Java loader picks the `linux-musl-*` native resource on a musl JVM and keeps the `linux-*` one on
//! glibc, and falls back to `linux-*` when the bundle holds no musl resource.

#[path = "backends_java_blocker_regressions/support.rs"]
mod support;

use alef::backends::java::JavaBackend;
use alef::core::backend::Backend;
use alef::core::ir::ApiSurface;
use support::{compile_java, extract_java_method, java_available, run_java, test_config, write_file};

/// The generated files the loader needs to compile: itself and the exception classes it throws.
fn loader_files() -> Vec<(String, String)> {
    let api = ApiSurface {
        crate_name: "test_lib".into(),
        version: "0.1.0".into(),
        ..Default::default()
    };
    JavaBackend
        .generate_bindings(&api, &test_config())
        .expect("Java generation")
        .into_iter()
        .filter_map(|file| {
            let name = file.path.file_name()?.to_string_lossy().into_owned();
            (name == "NativeLib.java" || name.ends_with("Exception.java")).then_some((name, file.content))
        })
        .collect()
}

fn native_lib() -> String {
    loader_files()
        .into_iter()
        .find(|(name, _)| name == "NativeLib.java")
        .expect("generated NativeLib")
        .1
}

#[test]
fn generated_loader_chooses_the_classifier_from_the_process_libc() {
    if !java_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temporary loader directory");
    let mut sources = Vec::new();
    for (name, content) in loader_files() {
        let relative = format!("com/test/{name}");
        write_file(directory.path(), &relative, &content);
        sources.push(relative);
    }
    write_file(
        directory.path(),
        "com/test/NativePlatformMain.java",
        include_str!("fixtures/java_native_platform_main.java"),
    );
    sources.push("com/test/NativePlatformMain.java".into());
    let arguments: Vec<&str> = sources.iter().map(String::as_str).collect();
    compile_java(directory.path(), &arguments);
    run_java(directory.path(), "com.test.NativePlatformMain");
}

#[test]
fn generated_loader_asks_the_process_libc_before_it_picks_the_resource() {
    let source = native_lib();
    let loader = extract_java_method(&source, "private static Path loadNativeLibrary()");
    assert!(
        loader.contains("NativePlatform.chooseNativesRid("),
        "the loader must pick its classifier through the libc-aware choice:\n{loader}"
    );
    assert!(
        loader.contains("NativePlatform.isMuslProcess(Paths.get(\"/proc/self/maps\"))"),
        "the loader must read the libc of its own process:\n{loader}"
    );
    assert!(
        loader.contains("getResource(NATIVES_RESOURCE_ROOT + \"/\" + rid + \"/\" + libName + libExt) != null"),
        "the loader must keep the glibc classifier when the bundle lacks the musl resource:\n{loader}"
    );
}
