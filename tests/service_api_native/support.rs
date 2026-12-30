use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::Path;
use std::process::Command;

const CORE: &str = include_str!("../fixtures/service_api/core.rs");

const CONFIGURATION: &str = r#"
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

fn fixture_from(root: &Path, core_source: &str, relative: &str) -> (ApiSurface, ResolvedCrateConfig) {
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
