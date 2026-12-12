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

const MUSL_MAPS: &str = "7f00-7f01 r--p 0 08:01 1 /lib/ld-musl-x86_64.so.1\n";
const MUSL_AARCH64_MAPS: &str = "7f00-7f01 r--p 0 08:01 1 /lib/ld-musl-aarch64.so.1\n";
const GLIBC_MAPS: &str = "7f00-7f01 r--p 0 08:01 1 /usr/lib/x86_64-linux-gnu/libc.so.6\n";

/// One loader start-up: the maps file the JVM reads (`None` leaves it absent), the classifier directories the
/// jar holds, the OS architecture. Returns the classifier the real loader picked, read from its own error.
struct LoaderCase {
    name: &'static str,
    maps: Option<&'static str>,
    bundled: &'static [&'static str],
    os_arch: &'static str,
    expected: &'static str,
}

fn library_file(source: &str) -> String {
    let start = source.find("libName = \"lib").expect("Linux library name") + "libName = \"".len();
    let end = start + source[start..].find('"').expect("library name end");
    format!("{}.so", &source[start..end])
}

/// The system property the generated loader reads the maps file path from; it carries the native library name.
fn maps_property_name(source: &str) -> String {
    let marker = "PROCESS_MAPS_PROPERTY = \"";
    let start = source.find(marker).expect("maps property") + marker.len();
    let end = start + source[start..].find('"').expect("maps property end");
    source[start..end].to_string()
}

fn picked_classifier(directory: &std::path::Path, library: &str, property: &str, case: &LoaderCase) -> String {
    let case_dir = directory.join(format!("case-{}", case.name));
    for rid in case.bundled {
        write_file(&case_dir, &format!("natives/{rid}/{library}"), "not a library");
    }
    std::fs::create_dir_all(&case_dir).expect("case directory");
    let maps_path = case_dir.join("maps");
    if let Some(maps) = case.maps {
        std::fs::write(&maps_path, maps).expect("maps file");
    }
    // The JVM separates classpath entries with `;` on Windows and `:` everywhere else.
    let separator = if cfg!(windows) { ";" } else { ":" };
    let class_path = format!(".{separator}{}", case_dir.display());
    let maps_property = format!("-D{property}={}", maps_path.display());
    let output = std::process::Command::new("java")
        .args([
            "-cp",
            &class_path,
            &maps_property,
            "com.test.LoaderProbe",
            "Linux",
            case.os_arch,
        ])
        .current_dir(directory)
        .output()
        .expect("run the loader probe");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn generated_loader_loads_the_resource_its_libc_selects() {
    if !java_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temporary loader directory");
    let mut sources = Vec::new();
    let mut library = String::new();
    let mut property = String::new();
    for (name, content) in loader_files() {
        if name == "NativeLib.java" {
            library = library_file(&content);
            property = maps_property_name(&content);
        }
        let relative = format!("com/test/{name}");
        write_file(directory.path(), &relative, &content);
        sources.push(relative);
    }
    write_file(
        directory.path(),
        "com/test/LoaderProbe.java",
        include_str!("fixtures/java_loader_probe.java"),
    );
    sources.push("com/test/LoaderProbe.java".into());
    let arguments: Vec<&str> = sources.iter().map(String::as_str).collect();
    compile_java(directory.path(), &arguments);

    let cases = [
        LoaderCase {
            name: "musl-x86_64-bundle-holds-musl",
            maps: Some(MUSL_MAPS),
            bundled: &["linux-x86_64", "linux-musl-x86_64"],
            os_arch: "amd64",
            expected: "RID=linux-musl-x86_64",
        },
        LoaderCase {
            name: "musl-aarch64-bundle-holds-musl",
            maps: Some(MUSL_AARCH64_MAPS),
            bundled: &["linux-aarch64", "linux-musl-aarch64"],
            os_arch: "aarch64",
            expected: "RID=linux-musl-aarch64",
        },
        LoaderCase {
            name: "musl-bundle-lacks-musl",
            maps: Some(MUSL_MAPS),
            bundled: &["linux-x86_64"],
            os_arch: "amd64",
            expected: "RID=linux-x86_64",
        },
        LoaderCase {
            name: "glibc-bundle-holds-both",
            maps: Some(GLIBC_MAPS),
            bundled: &["linux-x86_64", "linux-musl-x86_64"],
            os_arch: "amd64",
            expected: "RID=linux-x86_64",
        },
        LoaderCase {
            name: "glibc-aarch64-bundle-holds-both",
            maps: Some(GLIBC_MAPS),
            bundled: &["linux-aarch64", "linux-musl-aarch64"],
            os_arch: "aarch64",
            expected: "RID=linux-aarch64",
        },
        LoaderCase {
            name: "unreadable-maps-bundle-holds-both",
            maps: None,
            bundled: &["linux-x86_64", "linux-musl-x86_64"],
            os_arch: "amd64",
            expected: "RID=linux-x86_64",
        },
    ];
    for case in &cases {
        assert_eq!(
            picked_classifier(directory.path(), &library, &property, case),
            case.expected,
            "the loader picked the wrong classifier in case {}",
            case.name
        );
    }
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
        loader.contains("NativePlatform.isMuslProcess(")
            && loader.contains("System.getProperty(PROCESS_MAPS_PROPERTY), \"/proc/self/maps\""),
        "the loader must read the libc of its own process:\n{loader}"
    );
    assert!(
        loader.contains("getResource(NATIVES_RESOURCE_ROOT + \"/\" + rid + \"/\" + libName + libExt) != null"),
        "the loader must keep the glibc classifier when the bundle lacks the musl resource:\n{loader}"
    );
}
