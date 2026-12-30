//! A call the configured features compile out of a binding is left out of its tests and snippets
//! (#1450).

use alef::core::config::NewAlefConfig;
use alef::core::ir::{FunctionDef, TypeRef};

const LANGUAGES: [&str; 6] = ["go", "java", "csharp", "zig", "swift", "kotlin"];

fn function(name: &str, cfg: Option<&str>) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("sample::{name}"),
        return_type: TypeRef::String,
        cfg: cfg.map(str::to_string),
        ..FunctionDef::default()
    }
}

/// Every generated path and content for `language`, snippets included.
fn generate(language: &str, features: &str) -> String {
    // Swift turns on every feature the surface names, unless it is excluded here. ~keep
    let swift = if features == "[]" {
        "[crates.swift]\nexcluded_default_features = [\"extra\"]"
    } else {
        ""
    };
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    for (id, call) in [("plain_call", "plain_call"), ("gated_call", "gated_call")] {
        std::fs::write(
            fixtures.join(format!("{id}.json")),
            format!(
                r#"{{"id":"{id}","description":"d","call":"{call}","input":{{}},
                    "docs":{{"topic":"calls","stem":"{id}"}},
                    "assertions":[{{"type":"not_error"}}]}}"#
            ),
        )
        .expect("fixture");
    }
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]
features = {features}

[crates.go]
module = "example.com/sample"

{swift}

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.call]
function = "plain_call"
module = "sample"

[crates.e2e.calls.plain_call]
function = "plain_call"
result_var = "result"
result_is_simple = true

[crates.e2e.calls.gated_call]
function = "gated_call"
result_var = "result"
result_is_simple = true

[crates.e2e.snippets]
output = "snippets"
languages = ["{language}"]
"#,
        fixtures = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let functions = [
        function("plain_call", None),
        function("gated_call", Some(r#"feature = "extra""#)),
    ];
    let (files, error) = alef::e2e::generate_e2e(
        &resolved,
        &e2e,
        Some(&[language.to_string()]),
        &[],
        &[],
        &functions,
        &[],
    )
    .expect("generation succeeds");
    assert!(error.is_none(), "{language}: {error:?}");
    files
        .iter()
        .map(|file| format!("{}\n{}\n", file.path.display(), file.content))
        .collect()
}

fn mentions(output: &str, call: [&str; 2]) -> bool {
    let lower = output.to_lowercase();
    // The fixture id names tests; a call is the name followed by its argument list. ~keep
    call.iter().any(|name| lower.contains(&format!("{name}(")))
}

#[test]
fn a_compiled_out_call_is_left_out() {
    for language in LANGUAGES {
        let output = generate(language, "[]");
        assert!(mentions(&output, ["plaincall", "plain_call"]), "{language}: {output}");
        assert!(!mentions(&output, ["gatedcall", "gated_call"]), "{language}: {output}");
    }
}

#[test]
fn an_enabled_call_is_kept() {
    for language in LANGUAGES {
        let output = generate(language, r#"["extra"]"#);
        assert!(mentions(&output, ["gatedcall", "gated_call"]), "{language}: {output}");
    }
}
