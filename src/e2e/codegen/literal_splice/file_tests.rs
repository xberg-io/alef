//! What each generator emits for `docs.presentation.files`, across a whole generated file.

use crate::e2e::codegen::E2eCodegen;
use crate::e2e::codegen::test_support::generate_files_from_toml;
use crate::e2e::codegen::{self as generators};
use serde_json::json;

const CONFIG: &str = r#"
[workspace]
languages = ["java", "csharp", "php", "dart", "go"]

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
args = [{ name = "items", field = "input.items", type = "json_object", element_type = "Item" }]

[crates.e2e.calls.read_data]
function = "read_data"
module = "sample"
args = [{ name = "data", field = "input.data", type = "bytes" }]

[crates.e2e.calls.read_path]
function = "read_path"
module = "sample"
args = [{ name = "path", field = "input.path", type = "file_path" }]

[crates.e2e.calls.inspect]
function = "inspect"
module = "sample"
args = [{ name = "limit", field = "input.limit", type = "u32", optional = true }]

[crates.e2e.calls.extract_file]
function = "extract_file"
module = "sample"
args = [{ name = "label", field = "input.label", type = "string" }]

[crates.e2e.calls.classify]
function = "classify"
module = "sample"
args = [{ name = "config", field = "input.config", type = "json_object" }]

[crates.e2e.calls.classify.overrides.dart]
options_type = "Config"
"#;

fn generate(codegen: &dyn E2eCodegen, fixtures: &[serde_json::Value], suffix: &str) -> String {
    generate_files_from_toml(codegen, CONFIG, fixtures, &[], &[])
        .into_iter()
        .filter(|file| file.path.to_string_lossy().ends_with(suffix))
        .map(|file| file.content)
        .collect()
}

/// A fixture whose input holds the documented file's own path at `pointer`.
fn documented(id: &str, call: Option<&str>, input: serde_json::Value, pointer: &str) -> serde_json::Value {
    let mut fixture = json!({
        "id": id, "description": id, "category": "files", "input": input,
        "docs": { "topic": "files", "title": id, "description": id,
                  "presentation": { "files": [{ "field": pointer, "path": "docs/a.pdf" }] } },
        "assertions": [{ "type": "not_error" }]
    });
    if let Some(call) = call {
        fixture["call"] = json!(call);
    }
    fixture
}

#[test]
fn a_whole_file_argument_is_read_at_most_once_and_a_path_stays_a_path() {
    let data = [documented(
        "reads_data",
        Some("read_data"),
        json!({ "data": "docs/a.pdf" }),
        "/data",
    )];
    let path = [documented(
        "reads_path",
        Some("read_path"),
        json!({ "path": "docs/a.pdf" }),
        "/path",
    )];

    let java = generate(&generators::java::JavaCodegen, &data, "Test.java");
    assert!(java.contains("readAllBytes("), "{java}");
    assert!(!java.contains("Path.of(java.nio.file.Files"), "{java}");

    let java = generate(&generators::java::JavaCodegen, &path, "Test.java");
    assert!(java.contains("java.nio.file.Path.of(\"docs/a.pdf\")"), "{java}");

    let csharp = generate(&generators::csharp::CSharpCodegen, &path, "Tests.cs");
    assert!(csharp.contains("ReadPath(\"docs/a.pdf\")"), "{csharp}");

    let php = generate(&generators::php::PhpCodegen, &path, "Test.php");
    assert!(!php.contains("file_get_contents("), "{php}");
}

#[test]
fn a_go_package_declares_its_file_reader_once_and_each_file_imports_what_it_uses() {
    let items = json!({ "items": [{ "bytes": "docs/a.pdf" }] });
    let mut fixtures = vec![
        documented("first", None, items.clone(), "/items/0/bytes"),
        documented("second", None, items.clone(), "/items/0/bytes"),
        documented("third", None, items, "/items/0/bytes"),
    ];
    fixtures[2]["category"] = json!("other");

    let go = generate(&generators::go::GoCodegen, &fixtures, "_test.go");

    assert_eq!(go.matches("func mustReadFile(").count(), 1, "{go}");
    for file in go
        .split("package e2e_test")
        .filter(|file| file.contains("mustReadFile("))
    {
        assert_eq!(file.contains("\"os\""), file.contains("os."), "{file}");
        assert_eq!(file.contains("\"encoding/base64\""), file.contains("base64."), "{file}");
    }
}

#[test]
fn a_go_package_declares_its_pointer_helper_once() {
    let fixture = |id: &str, category: &str| {
        json!({ "id": id, "description": id, "category": category, "call": "inspect",
                "input": { "limit": 1 }, "assertions": [{ "type": "not_error" }] })
    };

    let go = generate(
        &generators::go::GoCodegen,
        &[fixture("a", "one"), fixture("b", "two")],
        "_test.go",
    );

    assert_eq!(go.matches("ptr(uint32(1))").count(), 2, "{go}");
    assert_eq!(go.matches("func ptr[").count(), 1, "{go}");
}

#[test]
fn a_dart_file_imports_what_its_file_reads_need() {
    let fixtures = [documented(
        "first",
        Some("classify"),
        json!({ "config": { "cert": "docs/a.pdf" } }),
        "/config/cert",
    )];

    let dart = generate(&generators::dart::DartE2eCodegen, &fixtures, "sample_test.dart");

    assert!(dart.contains("jsonEncode(File("), "{dart}");
    assert!(dart.contains("import 'dart:convert';"), "{dart}");
    assert!(dart.contains("import 'dart:io';"), "{dart}");
}

#[test]
fn a_package_name_inside_a_string_or_a_longer_name_imports_nothing() {
    let fixture = |call: &str, input: serde_json::Value| {
        json!({ "id": "quoted", "description": "quoted", "category": "files", "call": call,
                "input": input, "assertions": [{ "type": "not_error" }] })
    };

    let go = [fixture(
        "extract_file",
        json!({ "label": "see base64. os. strings. context." }),
    )];
    let go = generate(&generators::go::GoCodegen, &go, "sample_test.go");
    assert!(go.contains("see base64. os. strings. context."), "{go}");
    for import in ["encoding/base64", "\"os\"", "\"strings\"", "\"context\""] {
        assert!(!go.contains(import), "{import}: {go}");
    }

    let dart = [fixture("extract_file", json!({ "label": "File( jsonEncode(" }))];
    let dart = generate(&generators::dart::DartE2eCodegen, &dart, "sample_test.dart");
    assert!(dart.contains("extractFile("), "{dart}");
    assert!(!dart.contains("import 'dart:io';"), "{dart}");
    assert!(!dart.contains("import 'dart:convert';"), "{dart}");
}

#[test]
fn a_go_string_neither_interpolates_nor_imports_the_packages_it_names() {
    let label = "${os.Args} assert. errors.As( big.Rat exec.Command(self slices.Contains(";
    let fixtures = [json!({ "id": "quoted", "description": "quoted", "category": "files",
        "call": "extract_file", "input": { "label": label }, "assertions": [] })];

    let go = generate(&generators::go::GoCodegen, &fixtures, "sample_test.go");

    assert!(go.contains(label), "{go}");
    for import in [
        "\"os\"",
        "testify/assert",
        "\"errors\"",
        "\"math/big\"",
        "\"os/exec\"",
        "\"slices\"",
    ] {
        assert!(!go.contains(&format!("\t{import}")), "{import}: {go}");
    }
    assert!(!go.contains("stretchr/testify/assert\""), "{go}");
}
