//! GH#1343: a JSON object argument that names its type both as `element_type` and as
//! `options_type` imports that identifier once.

use crate::core::ir::TypeDef;
use crate::e2e::codegen::test_support::generate_from_toml;

const CONFIG: &str = r#"
[workspace]
languages = ["node"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "classify"
module = "sample"
result_var = "result"
args = [{ name = "config", field = "input.config", type = "json_object", element_type = "ClassifierConfig" }]

[crates.e2e.call.overrides.node]
options_type = "ClassifierConfig"
"#;

#[test]
fn a_type_named_twice_is_imported_once_and_as_a_type() {
    let types = [TypeDef {
        name: "ClassifierConfig".into(),
        has_default: true,
        ..TypeDef::default()
    }];
    let rendered = generate_from_toml(
        &super::typescript::TypeScriptCodegen,
        CONFIG,
        &[serde_json::json!({
            "id": "classify_document",
            "description": "Classify",
            "input": {"config": {"limit": 1}},
            "assertions": [{"type": "not_error"}]
        })],
        &types,
        &[],
    );
    let imports = rendered
        .lines()
        .find(|line| line.starts_with("import {") && line.contains("from \"sample\""))
        .unwrap_or_else(|| panic!("binding import: {rendered}"));
    assert_eq!(imports.matches("ClassifierConfig").count(), 1, "{imports}");
    assert!(imports.contains("type ClassifierConfig"), "{imports}");
}
