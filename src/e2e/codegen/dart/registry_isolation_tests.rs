//! GH#1336: `dart test` runs every suite as an isolate of one process, so they all share the
//! native plugin registries. A case that clears one runs in a process of its own.

use super::DartE2eCodegen;
use crate::core::backend::GeneratedFile;
use crate::e2e::codegen::E2eCodegen;
use crate::e2e::fixture::{Fixture, FixtureGroup};

const CONFIG: &str = r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "Renderer"
register_fn = "register_renderer"
clear_fn = "clear_renderers"

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "list_renderers"
module = "sample"
result_var = "result"

[crates.e2e.calls.clear_renderers]
function = "clear_renderers"
module = "sample"
returns_void = true
"#;

fn fixture(id: &str, call: Option<&str>) -> Fixture {
    Fixture {
        id: id.to_string(),
        description: id.to_string(),
        call: call.map(str::to_string),
        ..Fixture::default()
    }
}

fn generate(fixtures: Vec<Fixture>) -> Vec<GeneratedFile> {
    let parsed: crate::core::config::NewAlefConfig = toml::from_str(CONFIG).expect("config parses");
    let e2e = parsed.crates[0].e2e.clone().expect("e2e config");
    let resolved = parsed.resolve().expect("config resolves").remove(0);
    let groups = [FixtureGroup {
        category: "renderer_management".to_string(),
        fixtures,
    }];
    DartE2eCodegen
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("dart e2e generation succeeds")
}

fn content<'a>(files: &'a [GeneratedFile], name: &str) -> Option<&'a str> {
    files
        .iter()
        .find(|file| file.path.ends_with(name))
        .map(|file| file.content.as_str())
}

#[test]
fn a_clearing_case_runs_in_a_separate_process_and_the_inventory_case_does_not() {
    let files = generate(vec![
        fixture("renderers_clear", Some("clear_renderers")),
        fixture("renderers_list", None),
    ]);

    let shared = content(&files, "test/renderer_management_test.dart").expect("shared suite");
    assert!(shared.contains("listRenderers"), "{shared}");
    assert!(!shared.contains("clearRenderers"), "{shared}");

    // Not named `*_test.dart`, so `dart test` never loads it into the shared process.
    let isolated = content(&files, "test/renderer_management_isolated.dart").expect("isolated suite");
    assert!(isolated.contains("clearRenderers"), "{isolated}");
    assert!(!isolated.contains("listRenderers"), "{isolated}");

    let runner = content(&files, "test/renderer_management_isolated_test.dart").expect("runner");
    assert!(
        runner.contains("Process.run('dart', ['test', 'test/renderer_management_isolated.dart']"),
        "{runner}"
    );
    assert!(runner.contains("expect(result.exitCode, 0"), "{runner}");
}

#[test]
fn a_category_with_no_clearing_case_is_one_suite() {
    let files = generate(vec![fixture("renderers_list", None)]);
    assert!(content(&files, "test/renderer_management_test.dart").is_some());
    assert!(
        !files
            .iter()
            .any(|file| file.path.to_string_lossy().contains("_isolated"))
    );
}
