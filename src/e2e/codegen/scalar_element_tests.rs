//! GH#1338: a list of unsigned integers is a list of numbers in every backend, never a list of
//! DTOs named `u32`.

use super::E2eCodegen;
use super::test_support::generate_from_toml;

fn config(element_type: &str) -> String {
    format!(
        r#"
[workspace]
languages = ["java", "kotlin", "csharp", "php", "dart"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "render_pages"
module = "sample"
result_var = "result"
args = [{{ name = "pages", field = "input.pages", type = "json_object", element_type = "{element_type}" }}]
"#
    )
}

fn render(codegen: &dyn E2eCodegen, element_type: &str, pages: serde_json::Value) -> String {
    let fixture = serde_json::json!({
        "id": "render_selected_pages",
        "description": "Rendering selected pages",
        "input": {"pages": pages},
        "assertions": [{"type": "not_error"}]
    });
    generate_from_toml(codegen, &config(element_type), &[fixture], &[], &[])
}

#[test]
fn java_passes_boxed_numbers_of_the_binding_width_without_importing_them() {
    for (element_type, expected) in [
        ("u32", "java.util.List.of(1, 2)"),
        ("u64", "java.util.List.of(1L, 2L)"),
        ("usize", "java.util.List.of(1L, 2L)"),
        ("u16", "java.util.List.of((short) 1, (short) 2)"),
        ("u8", "new byte[] {(byte) 1, (byte) 2}"),
    ] {
        let out = render(&super::java::JavaCodegen, element_type, serde_json::json!([1, 2]));
        assert!(out.contains(expected), "{element_type}: {out}");
        assert!(!out.contains(&format!(".{element_type};")), "{element_type}: {out}");
        assert!(!out.contains(&format!("{element_type}.class")), "{element_type}: {out}");
    }
}

#[test]
fn kotlin_passes_numbers_of_the_binding_width_without_importing_them() {
    for (element_type, expected) in [
        ("u32", "listOf(1, 2)"),
        ("u64", "listOf(1L, 2L)"),
        ("u16", "listOf(1.toShort(), 2.toShort())"),
        ("u8", "byteArrayOf(1.toByte(), 2.toByte())"),
    ] {
        let out = render(
            &super::kotlin::KotlinE2eCodegen,
            element_type,
            serde_json::json!([1, 2]),
        );
        assert!(out.contains(expected), "{element_type}: {out}");
        assert!(!out.contains(&format!(".{element_type}\n")), "{element_type}: {out}");
    }
}

#[test]
fn csharp_builds_a_numeric_list() {
    for (element_type, expected) in [
        ("u32", "new List<uint>() { 1, 2 }"),
        ("u64", "new List<ulong>() { 1, 2 }"),
        ("i16", "new List<short>() { 1, 2 }"),
    ] {
        let out = render(&super::csharp::CSharpCodegen, element_type, serde_json::json!([1, 2]));
        assert!(out.contains(expected), "{element_type}: {out}");
        assert!(
            !out.contains(&format!("Deserialize<{element_type}>")),
            "{element_type}: {out}"
        );
    }
}

#[test]
fn php_passes_a_plain_array() {
    let out = render(&super::php::PhpCodegen, "u32", serde_json::json!([1, 2]));
    assert!(out.contains("[1, 2]"), "{out}");
    assert!(!out.contains("u32"), "{out}");
}

#[test]
fn dart_passes_the_typed_list_the_bridge_takes() {
    let out = render(&super::dart::DartE2eCodegen, "u32", serde_json::json!([1, 2]));
    assert!(out.contains("Int64List.fromList([1, 2])"), "{out}");
    assert!(out.contains("import 'dart:typed_data';"), "{out}");
    assert!(!out.contains("createU32FromJson"), "{out}");
}
