use super::*;
use crate::e2e::config::ArgMapping;
use serde_json::json;

fn fixture() -> Fixture {
    serde_json::from_value(json!({
        "id": "sample_case",
        "description": "sample",
        "input": { "config": { "url": "$mock_url/v1" } }
    }))
    .expect("fixture")
}

fn argument() -> ArgMapping {
    serde_json::from_value(json!({ "name": "config", "field": "input.config" })).expect("argument")
}

fn docs_file(field: &str, path: &str) -> FixtureDocsFileInput {
    serde_json::from_value(json!({ "field": field, "path": path })).expect("docs file")
}

#[test]
fn only_a_position_still_holding_the_path_is_marked() {
    let files = [docs_file("/0/bytes", "a.pdf"), docs_file("/1/bytes", "b.pdf")];
    let value = json!([{ "bytes": "a.pdf" }, { "bytes": "inline data" }]);

    let marked = mark_docs_files(&value, &files, "");

    assert_eq!(
        marked,
        json!([{ "bytes": "__ALEF_DOC_FILE_0__" }, { "bytes": "inline data" }])
    );
}

#[test]
fn a_placeholder_inside_a_literal_is_replaced_in_each_host_language() {
    let cases = [
        (
            &JAVA,
            r#"f("$mock_url/v1")"#,
            r#"f("$mock_url/v1".replace("$mock_url", configMockBaseUrl))"#,
        ),
        (
            &RUBY,
            "f('$mock_url/v1')",
            "f('$mock_url/v1'.gsub('$mock_url', config_mock_base_url))",
        ),
        (
            &GO,
            "f(`$mock_url/v1`)",
            r#"f(strings.ReplaceAll(`$mock_url/v1`, `$mock_url`, configMockBaseURL))"#,
        ),
        (
            &KOTLIN,
            r#"f("\$mock_url")"#,
            r#"f("\$mock_url".replace("\$mock_url", configMockBaseUrl))"#,
        ),
        (
            &DART,
            "f(r'$mock_url')",
            r"f(r'$mock_url'.replaceAll('\$mock_url', configMockBaseUrl))",
        ),
    ];
    for (host, source, expected) in cases {
        let mut part = source.to_string();
        let mut setup_lines = Vec::new();
        let output = ArgOutput {
            setup_lines: &mut setup_lines,
            setup: 0..0,
            parts: &mut [&mut part],
        };

        splice_arg(host, &fixture(), &argument(), output, true);

        assert_eq!(part, expected);
        assert_eq!(setup_lines.len(), 1, "{source}: {setup_lines:?}");
    }
}

#[test]
fn an_argument_without_a_placeholder_is_left_as_rendered() {
    let mut part = r#"f("https://example.com")"#.to_string();
    let mut setup_lines = vec!["x = 1".to_string()];
    let output = ArgOutput {
        setup_lines: &mut setup_lines,
        setup: 0..1,
        parts: &mut [&mut part],
    };

    splice_arg(&RUBY, &fixture(), &argument(), output, true);

    assert_eq!(part, r#"f("https://example.com")"#);
    assert_eq!(setup_lines, vec!["x = 1".to_string()]);
}

const CONFIG: &str = r#"
[workspace]
languages = ["ruby", "elixir", "csharp", "php", "dart", "java", "go", "node"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.go]
module = "example.com/sample"

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "process"
module = "sample"

[[crates.e2e.call.args]]
name = "items"
field = "input.items"
type = "json_object"
"#;

/// A mock address and a documented file, both inside a list item.
fn generated(codegen: &dyn crate::e2e::codegen::E2eCodegen) -> String {
    let fixtures = [json!({
        "id": "batch_mock", "description": "Batch", "category": "batch",
        "input": { "items": [{ "url": "$mock_url/a" }] },
        "assertions": [{ "type": "not_error" }]
    })];
    crate::e2e::codegen::test_support::generate_files_from_toml(codegen, CONFIG, &fixtures, &[], &[])
        .into_iter()
        .map(|file| file.content)
        .collect()
}

#[test]
fn a_mock_address_inside_a_list_item_is_substituted_by_each_generator() {
    use crate::e2e::codegen as generators;
    let cases: [(&dyn generators::E2eCodegen, &str); 6] = [
        (
            &generators::ruby::RubyCodegen,
            ".gsub('$mock_url', items_mock_base_url)",
        ),
        (&generators::elixir::ElixirCodegen, "String.replace("),
        (
            &generators::csharp::CSharpCodegen,
            ".Replace(\"$mock_url\", Items_MockBaseUrl)",
        ),
        (&generators::php::PhpCodegen, "str_replace("),
        (
            &generators::dart::DartE2eCodegen,
            ".replaceAll('\\$mock_url', itemsMockBaseUrl)",
        ),
        (&generators::go::GoCodegen, "strings.ReplaceAll("),
    ];
    for (codegen, expected) in cases {
        let output = generated(codegen);
        assert!(output.contains(expected), "{expected} not in:\n{output}");
    }
}
