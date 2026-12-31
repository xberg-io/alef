//! `[[crates.services]] skip_languages` leaves out the host wrapper files and keeps the native glue.

use alef::core::config::{Language, NewAlefConfig};
use alef::core::ir::ApiSurface;

const CORE: &str = include_str!("fixtures/service_api/core.rs");

fn generate(language: Language, skip: &str, scaffold: bool) -> Vec<(String, String)> {
    let directory = tempfile::tempdir().expect("fixture directory");
    let root = directory.path();
    let source = root.join("lib.rs");
    std::fs::write(&source, CORE).expect("core source");
    let source = source.to_string_lossy().replace('\\', "/");
    let toml = format!(
        r#"
[workspace]
languages = ["ffi", "java", "node", "zig"]

[[crates]]
name = "sample-core"
sources = ["{source}"]

[crates.ffi]
prefix = "sample"

[[crates.services]]
owner_type = "App"
constructor = "new"
skip_languages = [{skip}]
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
"#
    );
    std::fs::write(root.join("alef.toml"), &toml).expect("configuration");
    let config: NewAlefConfig = toml::from_str(&toml).expect("configuration parses");
    let mut config = config.resolve().expect("configuration resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let api: ApiSurface =
        alef::cli::pipeline::extract(&config, &root.join("alef.toml"), true).expect("service extraction");
    let files = if scaffold {
        alef::scaffold::scaffold(&api, &config, &[language]).expect("scaffold")
    } else {
        alef::cli::pipeline::generate_service_api(&api, &config, &[language])
            .expect("service generation")
            .into_iter()
            .flat_map(|(_, files)| files)
            .collect()
    };
    files
        .into_iter()
        .map(|file| (file.path.to_string_lossy().replace('\\', "/"), file.content))
        .collect()
}

fn service_files(language: Language, skip: &str) -> Vec<String> {
    generate(language, skip, false)
        .into_iter()
        .map(|(path, _)| path)
        .collect()
}

#[test]
fn a_skipped_language_keeps_the_glue_and_loses_the_wrapper() {
    let all = service_files(Language::Java, "");
    assert!(all.iter().any(|path| path.ends_with("/App.java")), "{all:?}");

    let skipped = service_files(Language::Java, r#""java""#);
    assert!(skipped.iter().all(|path| path.ends_with(".rs")), "{skipped:?}");

    let glue = service_files(Language::Node, r#""node""#);
    assert_eq!(glue.len(), 1, "{glue:?}");
    assert!(glue[0].ends_with("/service.rs"), "{glue:?}");
}

#[test]
fn node_writes_one_typescript_wrapper() {
    let files = service_files(Language::Node, "");
    let wrappers: Vec<&String> = files.iter().filter(|path| path.ends_with("service.ts")).collect();
    assert_eq!(wrappers.len(), 1, "{files:?}");
    assert!(wrappers[0].starts_with("crates/"), "{wrappers:?}");
}

#[test]
fn a_skipped_node_wrapper_is_not_required_by_the_package() {
    let wrapper_users = |skip: &str| {
        generate(Language::Node, skip, true)
            .into_iter()
            .filter(|(_, content)| content.contains("service.cjs"))
            .map(|(path, _)| path)
            .collect::<Vec<_>>()
    };
    assert!(!wrapper_users("").is_empty());
    assert_eq!(wrapper_users(r#""node""#), Vec::<String>::new());
}
