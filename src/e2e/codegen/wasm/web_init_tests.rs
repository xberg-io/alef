//! GH#1328: a wasm-bindgen web build instantiates nothing until its default export is awaited,
//! so a documentation snippet for such a package does that before the first binding call.

use crate::core::ir::{FieldDef, TypeDef, TypeRef};
use crate::e2e::codegen::E2eCodegen;

fn config(targets: &str) -> String {
    format!(
        r#"
[workspace]
languages = ["wasm", "node"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.wasm]
{targets}

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "extract"
module = "sample"
result_var = "result"
args = [{{ name = "config", field = "input.config", type = "json_object" }}]

[crates.e2e.call.overrides.wasm]
options_type = "ExtractInput"
[crates.e2e.call.overrides.node]
options_type = "ExtractInput"
"#
    )
}

fn snippet(codegen: &dyn E2eCodegen, targets: &str) -> String {
    let parsed: crate::core::config::NewAlefConfig = toml::from_str(&config(targets)).expect("config parses");
    let e2e = parsed.crates[0].e2e.clone().expect("e2e config");
    let resolved = parsed.resolve().expect("config resolves").remove(0);
    let fixture = serde_json::from_value(serde_json::json!({
        "id": "extract_mbox",
        "description": "Extracting a mailbox",
        "input": {"config": {"limit": 1}}
    }))
    .expect("fixture parses");
    let types = [TypeDef {
        name: "ExtractInput".to_string(),
        has_default: true,
        fields: vec![FieldDef {
            name: "limit".to_string(),
            ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
            ..Default::default()
        }],
        ..Default::default()
    }];
    codegen
        .render_snippet_body(&fixture, &e2e, &resolved, &types, &[])
        .expect("snippet renders")
}

#[test]
fn a_web_entry_is_initialized_once_before_the_arguments_are_built() {
    let body = snippet(&super::WasmCodegen, "targets = [\"web\"]");
    assert!(body.starts_with("import init, { "), "{body}");
    assert_eq!(body.matches("await init();").count(), 1, "{body}");
    let init = body.find("await init();").expect("initializer awaited");
    let construction = body.find("WasmExtractInput.default()").expect("argument construction");
    let call = body.find("extract(").expect("binding call");
    assert!(init < construction && init < call, "{body}");
    assert!(body.contains("console.log(result)"), "{body}");
}

#[test]
fn a_browser_only_web_build_is_initialized_when_it_is_the_one_resolved() {
    for targets in [
        "",
        "targets = [\"nodejs\", \"web\"]",
        "targets = [\"bundler\", \"web\"]",
    ] {
        let body = snippet(&super::WasmCodegen, targets);
        let expected = concat!(
            "import { WasmExtractInput, extract } from \"sample-wasm\";\n",
            "import * as bindings from \"sample-wasm\";\n",
            "\n",
            "// Only the browser build has an initializer to await.\n",
            "const init = (bindings as Record<string, unknown>)[\"default\"];\n",
            "if (typeof init === \"function\") {\n",
            "  await init();\n",
            "}\n",
        );
        assert!(body.starts_with(expected), "{targets}: {body}");
        assert_eq!(body.matches("await init();").count(), 1, "{body}");
    }
}

#[test]
fn a_package_without_a_web_build_has_no_initializer_to_call() {
    for targets in ["targets = [\"nodejs\"]", "targets = [\"bundler\"]"] {
        let body = snippet(&super::WasmCodegen, targets);
        assert!(!body.contains("init"), "{targets}: {body}");
    }
}

#[test]
fn a_node_snippet_is_unaffected_by_the_wasm_targets() {
    let body = snippet(
        &crate::e2e::codegen::typescript::TypeScriptCodegen,
        "targets = [\"web\"]",
    );
    assert!(!body.contains("init"), "{body}");
}
