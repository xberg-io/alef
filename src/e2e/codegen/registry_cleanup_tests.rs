//! GH#1534, GH#1535: a generated test removes what it registered by the stub's own name, through
//! the configured `unregister_fn`, and never clears a registry it can unregister from.

use crate::core::backend::GeneratedFile;
use crate::e2e::codegen::E2eCodegen;
use crate::e2e::codegen::test_support::generate_files_from_toml;

/// `Renderer` is a trait name alef once had a hard-coded cleanup for, `WidgetSource` one it had not.
fn config(extra: &str) -> String {
    format!(
        r#"
[workspace]
languages = ["go", "dart", "swift", "kotlin_android", "wasm"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "Renderer"
register_fn = "register_renderer"
unregister_fn = "unregister_renderer"
clear_fn = "clear_renderers"

[[crates.trait_bridges]]
trait_name = "WidgetSource"
register_fn = "register_widget_source"
unregister_fn = "unregister_widget_source"

{extra}
[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "process"
module = "sample"

[crates.e2e.calls.register_renderer]
function = "register_renderer"
module = "sample"
returns_void = true

[crates.e2e.calls.register_widget_source]
function = "register_widget_source"
module = "sample"
returns_void = true
"#
    )
}

/// A fixture that declares the stub argument itself, not through its call.
fn registration(function: &str, trait_name: &str, name: &str) -> serde_json::Value {
    serde_json::json!({
        "id": format!("{function}_trait_bridge"), "description": "Register", "category": "plugins",
        "call": function, "tags": ["trait-bridge"], "input": {"backend": {"name": name}},
        "args": [{"name": "backend", "field": "input.backend", "type": "test_backend", "trait": trait_name}],
        "assertions": [{"type": "not_error"}]
    })
}

fn generate(codegen: &dyn E2eCodegen, config: &str) -> Vec<GeneratedFile> {
    let fixtures = [
        registration("register_renderer", "Renderer", "stub-renderer"),
        registration("register_widget_source", "WidgetSource", "stub-widgets"),
    ];
    generate_files_from_toml(codegen, config, &fixtures, &[], &[])
}

fn all(files: &[GeneratedFile]) -> String {
    files.iter().map(|file| file.content.as_str()).collect()
}

fn assert_contains_all(output: &str, expected: &[&str]) {
    for expected in expected {
        assert_eq!(output.matches(expected).count(), 1, "{expected}\n{output}");
    }
}

#[test]
fn go_unregisters_each_stub_by_name_and_clears_no_registry() {
    let output = all(&generate(&crate::e2e::codegen::go::GoCodegen, &config("")));
    assert_contains_all(
        &output,
        &[
            "UnregisterRenderer(\"stub-renderer\")",
            "UnregisterWidgetSource(\"stub-widgets\")",
        ],
    );
    assert_eq!(output.matches("t.Cleanup(func()").count(), 2, "{output}");
    assert!(!output.contains("ClearRenderers("), "{output}");
    assert!(!output.contains("ALEF_ISOLATED_TEST"), "{output}");
}

#[test]
fn dart_unregisters_each_stub_by_name_and_clears_no_registry() {
    let output = all(&generate(&crate::e2e::codegen::dart::DartE2eCodegen, &config("")));
    assert_contains_all(
        &output,
        &[
            "unregisterRenderer('stub-renderer')",
            "unregisterWidgetSource('stub-widgets')",
        ],
    );
    assert!(!output.contains("clearRenderers("), "{output}");
}

#[test]
fn dart_clears_through_the_configured_clear_fn_when_a_bridge_cannot_unregister() {
    let config = config("").replace("unregister_fn = \"unregister_renderer\"\n", "");
    let files = generate(&crate::e2e::codegen::dart::DartE2eCodegen, &config);
    let isolated = files
        .iter()
        .find(|file| file.path.ends_with("sample_isolated.dart"))
        .expect("the registration that cannot unregister runs in a process of its own");
    assert_contains_all(&isolated.content, &["clearRenderers()"]);
}

#[test]
fn swift_unregisters_stubs_declared_by_the_fixture_arguments() {
    let output = all(&generate(&crate::e2e::codegen::swift::SwiftE2eCodegen, &config("")));
    assert_contains_all(&output, &["(\"stub-renderer\") }", "(\"stub-widgets\") }"]);
}

#[test]
fn kotlin_android_unregisters_stubs_declared_by_the_fixture_arguments() {
    let output = all(&generate(
        &crate::e2e::codegen::kotlin_android::KotlinAndroidE2eCodegen,
        &config(""),
    ));
    assert_contains_all(
        &output,
        &[
            "RendererBridge.unregister(\"stub-renderer\")",
            "WidgetSourceBridge.unregister(\"stub-widgets\")",
        ],
    );
    assert_eq!(output.matches("} finally {").count(), 2, "{output}");
}

#[test]
#[should_panic(expected = "`unregister_renderer` is listed in `[crates.wasm] exclude_functions`")]
fn wasm_refuses_a_registration_whose_unregister_function_is_excluded() {
    let config = config("[crates.wasm]\nexclude_functions = [\"unregister_renderer\"]\n");
    generate(&crate::e2e::codegen::wasm::WasmCodegen, &config);
}
