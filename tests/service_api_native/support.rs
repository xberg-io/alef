use alef::backends::go::GoBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::Path;
use std::process::Command;

pub const CORE: &str = include_str!("../fixtures/service_api/core.rs");

pub const CONFIGURATION: &str = r#"
[workspace]
languages = ["ffi", "php", "zig", "swift", "dart"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]
version_from = "crates/sample-core/Cargo.toml"

[crates.package_metadata]
authors = ["Sample Author"]
license = "MIT"

[crates.ffi]
prefix = "sample"
lib_name = "sample_core_ffi"

[[crates.services]]
owner_type = "App"
constructor = "new"
configurators = ["config"]
[[crates.services.registrations]]
method = "route"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.registrations]]
method = "mount"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.entrypoints]]
method = "run"
kind = "run"

[[crates.handler_contracts]]
trait_name = "Handler"
dispatch_method = "call"
wire_request_type = "Request"
wire_response_type = "Response"
"#;

pub fn write(root: &Path, path: &Path, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

/// Write the core crate under `root` and extract it the way `alef generate` does.
pub fn fixture(root: &Path, extra: &str) -> (ApiSurface, ResolvedCrateConfig) {
    fixture_from(root, CORE, &format!("{CONFIGURATION}{extra}"))
}

/// [`fixture`] with `methods` appended to the core crate and also listed as configurators.
pub fn fixture_with_configurators(
    root: &Path,
    methods: &str,
    names: &[&str],
    extra: &str,
) -> (ApiSurface, ResolvedCrateConfig) {
    let listed: String = names.iter().map(|name| format!(", \"{name}\"")).collect();
    let configuration = CONFIGURATION.replace(
        "configurators = [\"config\"]",
        &format!("configurators = [\"config\"{listed}]"),
    );
    fixture_from(root, &format!("{CORE}{methods}"), &format!("{configuration}{extra}"))
}

pub fn fixture_from(root: &Path, core_source: &str, relative: &str) -> (ApiSurface, ResolvedCrateConfig) {
    write(root, Path::new("crates/sample-core/src/lib.rs"), core_source);
    write(
        root,
        Path::new("crates/sample-core/Cargo.toml"),
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
         [dependencies]\nserde={version='1',features=['derive']}\n",
    );
    let core = root.join("crates/sample-core").to_string_lossy().replace('\\', "/");
    let absolute = relative.replace("crates/sample-core/", &format!("{core}/"));
    write(root, Path::new("alef.toml"), &absolute);
    let resolve = |text: &str| {
        let raw: NewAlefConfig = toml::from_str(text).expect("configuration");
        raw.resolve().expect("resolved configuration").remove(0)
    };
    let mut config = resolve(&absolute);
    config.workspace_root = Some(root.to_path_buf());
    let api = alef::cli::pipeline::extract(&config, &root.join("alef.toml"), true).expect("service extraction");
    let paths = resolve(relative);
    config.sources = paths.sources;
    config.version_from = paths.version_from;
    (api, config)
}

/// Write the scaffold files of `language` that live under `prefix`.
pub fn scaffold(root: &Path, api: &ApiSurface, config: &ResolvedCrateConfig, language: Language, prefix: &str) {
    for file in alef::scaffold::scaffold(api, config, &[language]).expect("scaffold") {
        if file.path.starts_with(prefix) || file.path.starts_with(root.join(prefix)) {
            write(root, &file.path, &file.content);
        }
    }
}

/// A scratch workspace, kept under `ALEF_SERVICE_API_WORK_DIR` when set, to inspect the output.
pub struct Workspace {
    path: std::path::PathBuf,
    _temporary: Option<tempfile::TempDir>,
}

impl Workspace {
    pub fn new(name: &str) -> Self {
        let kept = std::env::var_os("ALEF_SERVICE_API_WORK_DIR").map(|root| Path::new(&root).join(name));
        let temporary = kept.is_none().then(|| tempfile::tempdir().expect("fixture"));
        let path = kept.unwrap_or_else(|| temporary.as_ref().expect("fixture").path().to_path_buf());
        std::fs::create_dir_all(&path).expect("fixture directory");
        Self {
            path,
            _temporary: temporary,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Make the generated crate in `directory` its own Cargo workspace and return its manifest.
pub fn standalone(root: &Path, directory: &str) -> std::path::PathBuf {
    let manifest = root.join(directory).join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(root, &manifest, &format!("{content}\n[workspace]\n"));
    }
    manifest
}

pub fn run(command: &mut Command) {
    let output = command.output().expect("command starts");
    assert!(
        output.status.success(),
        "{command:?} failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn cargo(root: &Path, manifest: &Path, arguments: &[&str]) {
    let target =
        std::env::var_os("ALEF_SERVICE_API_TARGET_DIR").map_or_else(|| root.join("target"), std::path::PathBuf::from);
    run(Command::new("cargo")
        .args(arguments)
        .arg("--manifest-path")
        .arg(manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .env("ALEF_EXPORT_GENERATED_HEADERS", "1"));
}

/// Every C string `service.go` allocates is named, and that name is freed within the next few lines.
/// `cResp` is exempt: Rust owns it and returns it through the paired free callback.
#[allow(dead_code)] // Only `go_package_test` calls it.
fn assert_c_strings_freed(package: &str) {
    let lines: Vec<&str> = package.lines().collect();
    let leaked: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter(|(_, line)| line.contains("C.CString(") && !line.contains("cResp"))
        .filter(|(index, line)| {
            let name = line.split('=').next().unwrap_or_default().trim_end_matches(':').trim();
            let free = format!("C.free(unsafe.Pointer({name}))");
            !lines.iter().skip(index + 1).take(4).any(|next| next.contains(&free))
        })
        .map(|(_, line)| *line)
        .collect();
    assert!(leaked.is_empty(), "C strings never freed: {leaked:?}");
}

/// Generate the Go package over the FFI crate already built in `target`, then `go test` it with
/// `driver`, the body of a `_test.go` file in the generated package.
#[allow(dead_code)] // Only the Go test includes this module and calls it.
pub fn go_package_test(root: &Path, api: &ApiSurface, config: &ResolvedCrateConfig, target: &Path, driver: &str) {
    scaffold(root, api, config, Language::Go, "packages/go");
    let mut files = GoBackend.generate_bindings(api, config).expect("Go bindings");
    files.extend(GoBackend.generate_service_api(api, config).expect("Go service API"));
    for file in &files {
        write(root, &file.path, &file.content);
    }
    let service = files
        .iter()
        .find(|file| file.path.ends_with("service.go"))
        .expect("service.go");
    assert_c_strings_freed(&service.content);
    let package_dir = root.join(service.path.parent().expect("Go package directory"));
    let header = std::fs::read_dir(root.join("crates/sample-core-ffi/include"))
        .expect("include directory")
        .map(|entry| entry.expect("entry").path())
        .find(|path| path.extension().is_some_and(|extension| extension == "h"))
        .expect("generated header");
    write(
        &package_dir,
        &Path::new("include").join(header.file_name().expect("header name")),
        &std::fs::read_to_string(&header).expect("header"),
    );
    let clause = service
        .content
        .lines()
        .find(|line| line.starts_with("package "))
        .expect("package clause");
    write(
        &package_dir,
        Path::new("driver_test.go"),
        &format!("{clause}\n{driver}"),
    );
    let library = target.join("debug");
    run(Command::new("go")
        .args(["test", "-mod=mod", "-count=1", "."])
        .current_dir(&package_dir)
        .env("GOWORK", "off")
        .env("CGO_LDFLAGS", format!("-L{0} -Wl,-rpath,{0}", library.display())));
}
