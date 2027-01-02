//! The `<<absent>>`, `<<present>>` and `<<uuid>>` header expectations, run against a real server.

use std::path::PathBuf;

use crate::core::config::ResolvedCrateConfig;
use crate::e2e::codegen::go::go_batch::{GoBatchCase, GoBatchLayout, GoCaseOutcome, run_go_batch};
use crate::e2e::codegen::go::{GoTestFileContext, render_test_file};
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

const UUID: &str = "123e4567-e89b-12d3-a456-426614174000";

/// The header lines each server sends, the expectation, and the diagnostic a violation prints.
const CASES: [(&str, &str, &str, Option<&str>); 6] = [
    ("absent_ok", "<<absent>>", "", None),
    ("absent_sent", "<<absent>>", "true", Some("want none")),
    ("present_ok", "<<present>>", "true", None),
    ("present_missing", "<<present>>", "", Some("want a value")),
    ("uuid_ok", "<<uuid>>", UUID, None),
    ("uuid_wrong", "<<uuid>>", "not-a-uuid", Some("want a UUID")),
];

fn render_header_fixture(expected: &str) -> String {
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "header_token",
        "category": "headers",
        "description": "header token",
        "http": {
            "handler": {"route": "/", "method": "GET"},
            "request": {"method": "GET", "path": "/"},
            "expected_response": {"status_code": 200, "headers": {"x-token": expected}}
        }
    }))
    .expect("HTTP fixture");
    render_test_file(
        "headers",
        &[&fixture],
        GoTestFileContext {
            go_module_path: "github.com/example/sample",
            import_alias: "pkg",
            e2e_config: &E2eConfig::default(),
            adapters: &[],
            data_enum_names: &std::collections::HashSet::new(),
            config: &ResolvedCrateConfig::default(),
            type_defs: &[],
            enums: &[],
            errors: &[],
            functions: &[],
            crate_facts: None,
        },
    )
}

fn server_source(sent: &str) -> String {
    let set = if sent.is_empty() {
        String::new()
    } else {
        format!("w.Header().Set(\"x-token\", \"{sent}\")")
    };
    format!(
        "package e2e_test\n\nimport (\n\t\"net/http\"\n\t\"net/http/httptest\"\n\t\"os\"\n)\n\n\
         func init() {{\n\tserver := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {{\n\
         \t\t{set}\n\t}}))\n\t_ = os.Setenv(\"SUT_URL\", server.URL)\n}}\n"
    )
}

#[test]
fn header_tokens_are_asserted_by_the_generated_go_test() {
    let cases: Vec<GoBatchCase> = CASES
        .iter()
        .map(|(name, expected, sent, _)| GoBatchCase {
            name: (*name).to_owned(),
            files: vec![
                ("headers_test.go".to_owned(), render_header_fixture(expected)),
                ("server_test.go".to_owned(), server_source(sent)),
            ],
        })
        .collect();
    let layout = GoBatchLayout {
        root_files: vec![(
            PathBuf::from("go.mod"),
            "module example.com/headers\n\ngo 1.26\n".to_owned(),
        )],
        module_dir: PathBuf::new(),
        module_path: "example.com/headers".to_owned(),
        extra_args: Vec::new(),
    };
    let Some(report) = run_go_batch(&layout, &cases) else {
        return;
    };

    let inventory: Vec<String> = cases.iter().map(|case| case.name.clone()).collect();
    report.assert_inventory(&inventory);
    for (name, _, _, diagnostic) in CASES {
        match diagnostic {
            None => report.assert_outcome(name, GoCaseOutcome::Passed),
            Some(diagnostic) => {
                report.assert_outcome(name, GoCaseOutcome::Failed);
                report.assert_output_contains(name, diagnostic);
            }
        }
    }
    assert_eq!(report.total_test_cases(), CASES.len());
}
