//! GH#1615: a string-list element is a `String` in a `[String]` and a `RustStringRef` in a
//! `RustVec`, so the generated `contains` must compile against either.

use crate::core::backend::GeneratedFile;
use crate::core::ir::{FieldDef, FunctionDef, TypeDef, TypeRef};
use crate::e2e::codegen::test_support::generate_files_from_toml;
use crate::test_support::{spawn_from_stable_dir, toolchain};

const CONFIG: &str = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "sentences"
module = "sample"
result_is_simple = true
result_is_array = true
returns_result = false
args = []

[crates.e2e.calls.extract]
function = "extract"
module = "sample"
returns_result = false
args = []
"#;

fn strings() -> TypeRef {
    TypeRef::Vec(Box::new(TypeRef::String))
}

fn list_of(name: &str) -> TypeRef {
    TypeRef::Vec(Box::new(TypeRef::Named(name.into())))
}

fn dto(name: &str, field: &str, ty: TypeRef) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("sample::{name}"),
        has_serde: true,
        fields: vec![FieldDef {
            name: field.into(),
            ty,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn generate() -> Vec<GeneratedFile> {
    let types = [
        dto("Response", "documents", list_of("Document")),
        dto("Document", "tables", list_of("Table")),
        dto("Table", "cells", TypeRef::Vec(Box::new(strings()))),
    ];
    let functions = [
        FunctionDef {
            name: "sentences".into(),
            return_type: strings(),
            ..Default::default()
        },
        FunctionDef {
            name: "extract".into(),
            return_type: TypeRef::Named("Response".into()),
            ..Default::default()
        },
    ];
    let fixtures = [
        serde_json::json!({
            "id": "bare_list", "description": "Bare list", "input": {},
            "assertions": [{"type": "contains", "value": "a"}]
        }),
        serde_json::json!({
            "id": "nested_cells", "description": "Nested cells", "input": {}, "call": "extract",
            "assertions": [{"type": "contains", "field": "documents[0].tables[0].cells[0]", "value": "a"}]
        }),
    ];
    generate_files_from_toml(&super::SwiftE2eCodegen, CONFIG, &fixtures, &types, &functions)
}

fn file<'a>(files: &'a [GeneratedFile], name: &str) -> &'a str {
    &files
        .iter()
        .find(|file| file.path.ends_with(name))
        .unwrap_or_else(|| panic!("no {name}"))
        .content
}

/// The generated assertions and element helpers, over stand-ins for the binding and XCTest.
fn program(files: &[GeneratedFile]) -> String {
    let helpers: Vec<&str> = file(files, "TestHelpers.swift")
        .lines()
        .filter(|line| line.starts_with("func alefString("))
        .collect();
    let assertions: Vec<&str> = file(files, "SampleTests.swift")
        .lines()
        .filter(|line| line.trim_start().starts_with("XCTAssertTrue("))
        .collect();
    assert_eq!(assertions.len(), 2, "{assertions:?}");
    format!(
        r#"struct RustStr {{ let value: String; func toString() -> String {{ value }} }}
struct RustStringRef {{ let value: String; func as_str() -> RustStr {{ RustStr(value: value) }} }}
func XCTAssertTrue(_ condition: Bool, _ message: String) {{ print(condition) }}
struct Table {{ let cells: [[String]] }}
struct Document {{ let tables: [Table] }}
struct Response {{ let documents: [Document] }}
{helpers}
do {{
    let result: [String] = ["a"]
{bare}
}}
do {{
    let result = Response(documents: [Document(tables: [Table(cells: [["a"]])])])
{nested}
}}
print([RustStringRef(value: "b")].map {{ alefString($0) }} == ["b"])
"#,
        helpers = helpers.join("\n"),
        bare = assertions[0],
        nested = assertions[1],
    )
}

#[test]
fn contains_on_a_string_list_compiles_against_the_public_swift_types() {
    let files = generate();
    let program = program(&files);
    let Some(swift) = toolchain::SWIFT.open() else { return };
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("probe.swift");
    std::fs::write(&path, &program).expect("probe written");
    let output = spawn_from_stable_dir(swift).arg(path).output().expect("swift ran");
    assert!(
        output.status.success(),
        "{}\n{program}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true\ntrue\ntrue\n");
}
