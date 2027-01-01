//! A panic in a generated binding aborts the host or reaches it as an untyped error, so the
//! generated Node, PHP, Ruby and Elixir sources must not contain panicking constructs.

use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::php::PhpBackend;
use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;

const PLAIN: &str = include_str!("fixtures/host_panics/core.rs");
const SERVICE: &str = include_str!("fixtures/service_api/core.rs");

const CONFIGURATION: &str = r#"
[workspace]
languages = ["node", "php", "ruby", "elixir"]

[workspace.package_metadata]
license = "MIT"

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "Processor"
super_trait = "Plugin"
registry_getter = "sample_core::registry"
register_fn = "register_processor"
unregister_fn = "unregister_processor"
clear_fn = "clear_processors"
exclude_languages = ["php:callbacks"]

[[crates.trait_bridges]]
trait_name = "Visitor"
type_alias = "VisitorHandle"
param_name = "visitor"
bind_via = "options_field"
options_type = "RenderOptions"
context_type = "NodeContext"
result_type = "VisitResult"
exclude_languages = ["php"]
"#;

const SERVICES: &str = r#"
[[crates.services]]
owner_type = "App"
constructor = "new"
configurators = ["config"]
[[crates.services.registrations]]
method = "route"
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

/// Constructs that panic.
const PANICS: [&str; 6] = [
    ".unwrap()",
    ".expect(",
    "panic!(",
    "unreachable!(",
    "todo!(",
    "unimplemented!(",
];

/// Lines that may panic, each with why no host input can make them.
const UNREACHABLE: [(&str, &str); 12] = [
    (
        ".expect(\"a required handle\")",
        "a required handle is passed as `Some`, so its guard and borrow exist",
    ),
    (
        ".expect(\"the first occurrence of a handle holds its guard\")",
        "the guard array is filled at each handle's first position",
    ),
    (
        ".expect(\"presence-checked by the default-method guard\")",
        "the method returns the trait default before this when the callback is absent",
    ),
    (
        "serde_json::to_value(key).expect(\"failed to serialize enum map key\")",
        "the key is a unit enum of the core crate, which serde writes as a string",
    ),
    (
        ".expect(\"Alef Magnus callback did not run\")",
        "`rb_thread_call_without_gvl` calls the function before returning, and every path stores a result",
    ),
    (
        ".expect(\"Alef Magnus GVL callback did not run\")",
        "`rb_thread_call_with_gvl` calls the function before returning, and every path stores a result",
    ),
    (
        "magnus::Ruby::get().expect(",
        "only Ruby method bodies run this, on a Ruby thread holding the GVL",
    ),
    (
        ".expect(\"function! macro callbacks run on a Ruby thread\")",
        "only a `function!` wrapper, which Ruby calls, runs this",
    ),
    (
        "::std::unreachable!(\"a module with literal name and version always builds\")",
        "both strings are literals",
    ),
    // PHP runs the methods these are in under `__alef_catch_panic`, which throws a `PhpException`.
    ("panic!(\"invalid `", "caught by `__alef_catch_panic` and thrown to PHP"),
    (
        "` is outside the valid u64 range\")",
        "caught by `__alef_catch_panic` and thrown to PHP",
    ),
    (
        "_ => panic!(\"Shape has no kind set\")",
        "caught by `__alef_catch_panic` and thrown to PHP",
    ),
];

fn surface(source: &str, configuration: &str) -> (tempfile::TempDir, ApiSurface, ResolvedCrateConfig) {
    let root = tempfile::tempdir().expect("fixture root");
    let path = root.path().join("crates/sample-core/src/lib.rs");
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(&path, source).expect("fixture source");
    std::fs::write(
        root.path().join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .expect("fixture manifest");
    let api = alef::extract::extractor::extract(&[path.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(configuration).expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.path().to_path_buf());
    (root, api, config)
}

/// The lines of `source` with a panicking construct that is not listed as unreachable.
fn offending(source: &str) -> impl Iterator<Item = &str> {
    source.lines().map(str::trim).filter(|line| {
        !line.starts_with("//")
            && PANICS.iter().any(|construct| line.contains(construct))
            && !UNREACHABLE.iter().any(|(allowed, _)| line.contains(allowed))
    })
}

fn panicking_lines(backend: &dyn Backend, api: &ApiSurface, config: &ResolvedCrateConfig) -> (usize, Vec<String>) {
    let mut files = backend.generate_bindings(api, config).expect("generates bindings");
    if !config.services.is_empty() {
        files.extend(
            backend
                .generate_service_api(api, config)
                .expect("generates the service API"),
        );
    }
    let mut scanned = 0;
    let mut found = Vec::new();
    for file in files
        .iter()
        .filter(|file| file.path.extension().is_some_and(|ext| ext == "rs"))
    {
        scanned += 1;
        found.extend(offending(&file.content).map(|line| format!("{}: {line}", file.path.display())));
    }
    (scanned, found)
}

fn assert_no_panics(backend: &dyn Backend) {
    let mut all = Vec::new();
    for (source, configuration) in [
        (PLAIN.to_string(), CONFIGURATION.to_string()),
        (
            SERVICE.to_string(),
            format!(
                "{}{SERVICES}",
                CONFIGURATION.split("\n[[crates.trait_bridges]]").next().expect("head")
            ),
        ),
    ] {
        let (_root, api, config) = surface(&source, &configuration);
        let (scanned, found) = panicking_lines(backend, &api, &config);
        assert!(scanned > 0, "no generated Rust was scanned");
        all.extend(found);
    }
    assert!(all.is_empty(), "{} panicking lines:\n{}", all.len(), all.join("\n"));
}

#[test]
fn node_bindings_do_not_panic() {
    assert_no_panics(&NapiBackend);
}

#[test]
fn php_bindings_do_not_panic() {
    assert_no_panics(&PhpBackend);
}

#[test]
fn ruby_bindings_do_not_panic() {
    assert_no_panics(&MagnusBackend);
}

#[test]
fn elixir_bindings_do_not_panic() {
    assert_no_panics(&RustlerBackend);
}

/// The fixtures cannot reach every template, so each template of these backends is read too.
#[test]
fn host_binding_templates_do_not_panic() {
    let mut directories: Vec<std::path::PathBuf> = ["napi", "php", "magnus", "rustler"]
        .iter()
        .map(|backend| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("src/backends/{backend}/templates"))
        })
        .collect();
    let mut scanned = 0;
    let mut found = Vec::new();
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).expect("templates directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                directories.push(path);
            } else if path.to_string_lossy().ends_with(".rs.jinja") || path.to_string_lossy().ends_with("_body.jinja") {
                scanned += 1;
                let content = std::fs::read_to_string(&path).expect("template");
                found.extend(offending(&content).map(|line| format!("{}: {line}", path.display())));
            }
        }
    }
    assert!(scanned > 100, "only {scanned} templates were read");
    assert!(found.is_empty(), "{}", found.join("\n"));
}
