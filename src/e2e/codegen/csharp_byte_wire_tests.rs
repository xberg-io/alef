//! GH#1337: System.Text.Json reads `byte[]` from a Base64 string, so fixture byte arrays that
//! reach the C# suite as JSON have to be written that way.

use super::csharp::CSharpCodegen;
use super::test_support::generate_from_toml;
use crate::core::ir::{FieldDef, TypeDef, TypeRef};

fn config(args: &str, overrides: &str) -> String {
    format!(
        r#"
[workspace]
languages = ["csharp"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "extract"
module = "sample"
result_var = "result"
args = [{args}]
{overrides}
"#
    )
}

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn types() -> Vec<TypeDef> {
    vec![TypeDef {
        name: "ExtractInput".to_string(),
        fields: vec![
            field("bytes", TypeRef::Optional(Box::new(TypeRef::Bytes))),
            field(
                "pages",
                TypeRef::Vec(Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::U32))),
            ),
        ],
        ..Default::default()
    }]
}

fn render(config: &str, input: serde_json::Value) -> String {
    let fixture = serde_json::json!({
        "id": "extract_bytes",
        "description": "Extracting from bytes",
        "input": input,
        "assertions": [{"type": "not_error"}]
    });
    generate_from_toml(&CSharpCodegen, config, &[fixture], &types(), &[])
}

const SINGLE: &str = r#"{ name = "input", field = "input.item", type = "json_object", element_type = "ExtractInput" }"#;
const BATCH: &str = r#"{ name = "items", field = "input.items", type = "json_object", element_type = "ExtractInput" }"#;

#[test]
fn a_single_input_deserialized_from_json_carries_base64() {
    let out = render(
        &config(
            SINGLE,
            "[crates.e2e.call.overrides.csharp]\noptions_via = \"from_json\"",
        ),
        serde_json::json!({"item": {"bytes": [1, 2, 3], "pages": [1, 2]}}),
    );
    assert!(out.contains(r#"\"bytes\":\"AQID\""#), "{out}");
    // Only byte fields are re-encoded.
    assert!(out.contains(r#"\"pages\":[1,2]"#), "{out}");
}

#[test]
fn a_batch_carries_base64_including_an_empty_array() {
    let out = render(
        &config(BATCH, ""),
        serde_json::json!({"items": [{"bytes": [255, 0]}, {"bytes": []}]}),
    );
    assert!(out.contains(r#"\"bytes\":\"/wA=\""#), "{out}");
    assert!(out.contains(r#"\"bytes\":\"\""#), "{out}");
}

#[test]
fn an_array_that_is_not_bytes_stays_as_written_so_the_binding_rejects_it() {
    let out = render(&config(BATCH, ""), serde_json::json!({"items": [{"bytes": [256]}]}));
    assert!(out.contains(r#"\"bytes\":[256]"#), "{out}");
}

#[test]
fn a_bytes_argument_written_as_an_array_is_a_byte_array() {
    let out = render(
        &config(r#"{ name = "content", field = "input.content", type = "bytes" }"#, ""),
        serde_json::json!({"content": [1, 2]}),
    );
    assert!(out.contains("new byte[] { 1, 2 }"), "{out}");
}
