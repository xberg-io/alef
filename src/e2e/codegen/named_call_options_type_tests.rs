//! GH#1332: the default call's `options_type` is only a default. A named call that names its
//! own config type, on the argument or on the call, constructs that type.

use super::E2eCodegen;
use super::test_support::generate_from_toml;

const LANGUAGES: &[&str] = &[
    "ruby", "python", "node", "java", "kotlin", "csharp", "php", "elixir", "go", "dart", "swift", "r",
];

fn config(language: &str) -> String {
    format!(
        r#"
[workspace]
languages = ["{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "extract"
module = "Sample"
result_var = "result"
args = [{{ name = "config", field = "input.config", type = "json_object" }}]

[crates.e2e.call.overrides.{language}]
options_type = "GlobalConfig"

[crates.e2e.calls.classify_chunks]
function = "classify_chunks"
module = "Sample"
result_var = "result"
args = [{{ name = "config", field = "input.config", type = "json_object", element_type = "ChunkClassificationConfig" }}]

[crates.e2e.calls.crawl]
function = "crawl"
module = "Sample"
result_var = "result"
options_type = "UrlConfig"
args = [{{ name = "config", field = "input.config", type = "json_object" }}]
"#
    )
}

fn render(codegen: &dyn E2eCodegen, language: &str, call: Option<&str>) -> String {
    let mut fixture = serde_json::json!({
        "id": "run_with_config",
        "description": "Running with a config",
        "input": {"config": {"limit": 1}},
        "assertions": [{"type": "not_error"}]
    });
    if let Some(call) = call {
        fixture["call"] = call.into();
    }
    generate_from_toml(codegen, &config(language), &[fixture], &[], &[])
}

fn codegen(language: &str) -> Box<dyn E2eCodegen> {
    crate::e2e::codegen::all_generators()
        .into_iter()
        .find(|generator| generator.language_name() == language)
        .unwrap_or_else(|| panic!("no generator for {language}"))
}

#[test]
fn an_argument_type_and_a_named_call_type_beat_the_default_calls_options_type() {
    let mut wrong = Vec::new();
    for language in LANGUAGES {
        let generator = codegen(language);
        for (call, expected) in [
            (None, "GlobalConfig"),
            (Some("classify_chunks"), "ChunkClassificationConfig"),
            (Some("crawl"), "UrlConfig"),
        ] {
            let out = render(generator.as_ref(), language, call);
            // Imports may name more types than the call constructs, and hosts re-case them.
            let constructed: String = out
                .lines()
                .filter(|line| {
                    !["import ", "use ", "from "]
                        .iter()
                        .any(|prefix| line.starts_with(prefix))
                })
                .filter(|line| line.to_lowercase().contains("config"))
                .collect::<Vec<_>>()
                .join("\n");
            let lowered = constructed.to_lowercase();
            let inherited = call.is_some() && lowered.contains("globalconfig");
            if !lowered.contains(&expected.to_lowercase()) || inherited {
                wrong.push(format!("{language} {call:?} expected {expected}:\n{constructed}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

#[test]
fn a_named_calls_type_is_imported_where_the_language_imports_types() {
    let mut missing = Vec::new();
    for language in ["python", "node", "java", "kotlin", "php"] {
        let generator = codegen(language);
        for (call, expected) in [("classify_chunks", "ChunkClassificationConfig"), ("crawl", "UrlConfig")] {
            let out = render(generator.as_ref(), language, Some(call));
            let imported = out
                .lines()
                .filter(|line| {
                    ["import ", "use ", "from "]
                        .iter()
                        .any(|prefix| line.starts_with(prefix))
                })
                .any(|line| line.contains(expected));
            if !imported {
                missing.push(format!("{language} {call}: {expected}"));
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
