//! A category whose HTTP tests are all skipped still has to compile.

use std::path::PathBuf;

use crate::core::config::ResolvedCrateConfig;
use crate::e2e::codegen::go::go_batch::{GoBatchCase, GoBatchLayout, GoCaseOutcome, run_go_batch};
use crate::e2e::codegen::go::{GoTestFileContext, render_test_file};
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

#[test]
fn a_file_of_skipped_http_tests_compiles() {
    // The body expectations predict imports that a skipped test never uses.
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "skipped",
        "category": "headers",
        "description": "skipped",
        "skip": {"languages": ["go"], "reason": "n/a"},
        "http": {
            "handler": {"route": "/", "method": "GET"},
            "request": {"method": "GET", "path": "/"},
            "expected_response": {"status_code": 200, "body": {"a": 1}, "body_partial": {"a": 1}}
        }
    }))
    .expect("HTTP fixture");
    let source = render_test_file(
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
    );
    let cases = [GoBatchCase {
        name: "skipped".to_owned(),
        files: vec![("headers_test.go".to_owned(), source)],
    }];
    let layout = GoBatchLayout {
        root_files: vec![(
            PathBuf::from("go.mod"),
            "module example.com/skips\n\ngo 1.26\n".to_owned(),
        )],
        module_dir: PathBuf::new(),
        module_path: "example.com/skips".to_owned(),
        extra_args: Vec::new(),
    };
    let Some(report) = run_go_batch(&layout, &cases) else {
        return;
    };

    report.assert_inventory(&["skipped".to_owned()]);
    report.assert_outcome("skipped", GoCaseOutcome::Passed);
    report.assert_output_contains("skipped", "--- SKIP:");
}
