//! GH#1369: `contains` on a string-list result is membership of a whole element.

use super::E2eCodegen;
use super::string_list::json_array_element_fragments;
use super::test_support::generate_from_toml;
use crate::cli::registry::get_backend;
use crate::core::config::{Language, NewAlefConfig};
use crate::core::ir::{ApiSurface, EnumDef, FunctionDef, ParamDef, TypeRef};
use crate::e2e::fixture::FixtureGroup;

fn config() -> String {
    r#"
[workspace]
languages = ["python", "node", "ruby", "php", "go", "java", "kotlin", "csharp", "swift", "dart", "gleam", "zig", "elixir", "r", "ffi"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "list_renderers"
module = "sample"
result_var = "result"
returns_result = true
args = []
"#
    .to_string()
}

fn fixture() -> serde_json::Value {
    serde_json::json!({
        "id": "list_renderers",
        "description": "Listing renderers",
        "input": {},
        "assertions": [
            {"type": "contains", "value": "markdown"},
            {"type": "contains_all", "values": ["plain"]},
            {"type": "contains_any", "values": ["html", "djot"]},
            {"type": "not_contains", "value": "pdf"}
        ]
    })
}

fn render(codegen: &dyn E2eCodegen, return_type: TypeRef) -> String {
    let functions = [FunctionDef {
        name: "list_renderers".into(),
        rust_path: "sample::list_renderers".into(),
        return_type,
        error_type: Some("Error".into()),
        ..Default::default()
    }];
    generate_from_toml(codegen, &config(), &[fixture()], &[], &functions)
}

fn string_list() -> TypeRef {
    TypeRef::Vec(Box::new(TypeRef::String))
}

fn assert_emits(codegen: &dyn E2eCodegen, expected: &[&str]) {
    let out = render(codegen, string_list());
    for line in expected {
        assert!(out.contains(line), "missing {line:?} in:\n{out}");
    }
}

#[test]
fn rust_compares_whole_elements() {
    assert_emits(
        &super::rust::RustE2eCodegen,
        &[
            r##"assert!((result.iter().any(|item| *item == r#"markdown"#)), "##,
            r##"assert!((result.iter().any(|item| *item == r#"html"#) || result.iter().any(|item| *item == r#"djot"#)), "##,
            r##"assert!(!(result.iter().any(|item| *item == r#"pdf"#)), "##,
        ],
    );
}

#[test]
fn go_compares_whole_elements_and_imports_slices() {
    assert_emits(
        &super::go::GoCodegen,
        &[
            "\t\"slices\"\n",
            "if !(slices.Contains(result, `markdown`)) {",
            "if (slices.Contains(result, `pdf`)) {",
        ],
    );
}

#[test]
fn csharp_searches_the_list_rather_than_its_json() {
    assert_emits(
        &super::csharp::CSharpCodegen,
        &[
            r#"Assert.True(result.Contains("markdown"), "#,
            r#"Assert.True(result.Contains("html") || result.Contains("djot"), "#,
            r#"Assert.False(result.Contains("pdf"), "#,
        ],
    );
}

#[test]
fn ruby_php_elixir_gleam_and_r_compare_whole_elements() {
    assert_emits(
        &super::ruby::RubyCodegen,
        &[
            "expect(result.include?('markdown')).to be(true)",
            "expect(result.include?('pdf')).to be(false)",
        ],
    );
    assert_emits(
        &super::php::PhpCodegen,
        &[
            r#"$this->assertTrue(in_array("markdown", $result, true), "#,
            r#"$this->assertFalse(in_array("pdf", $result, true), "#,
        ],
    );
    assert_emits(
        &super::elixir::ElixirCodegen,
        &[r#"assert "markdown" in result"#, r#"refute "pdf" in result"#],
    );
    assert_emits(
        &super::gleam::GleamE2eCodegen,
        &[
            "import gleam/list\n",
            r#"{ list.contains(r, "markdown") } |> should.equal(True)"#,
            r#"{ list.contains(r, "pdf") } |> should.equal(False)"#,
        ],
    );
    assert_emits(
        &super::r::RCodegen,
        &[
            "result <- list_renderers()",
            r#"expect_true("markdown" %in% result)"#,
            r#"expect_false("pdf" %in% result)"#,
        ],
    );
}

#[test]
fn c_and_zig_search_the_json_array_for_a_whole_element() {
    assert_emits(&super::c::CCodegen, &[r#"strstr(result, "[\"markdown\",") != NULL"#]);
    assert_emits(
        &super::zig::ZigE2eCodegen,
        &[r#"std.mem.indexOf(u8, result, "[\"markdown\",") != null"#],
    );
}

#[test]
fn a_text_result_keeps_substring_search() {
    let out = render(&super::rust::RustE2eCodegen, TypeRef::String);
    assert!(out.contains(r##"result.contains(r#"markdown"#)"##), "{out}");
    let out = render(&super::go::GoCodegen, TypeRef::String);
    assert!(out.contains("strings.Contains("), "{out}");
    assert!(!out.contains("slices"), "{out}");
}

#[test]
fn the_json_fragments_accept_the_element_and_reject_a_longer_one() {
    let holds = |list: &[&str]| {
        let text = serde_json::to_string(list).expect("list serializes");
        json_array_element_fragments("markdown")
            .iter()
            .any(|fragment| text.contains(fragment))
    };
    for list in [
        &["markdown"][..],
        &["markdown", "plain"],
        &["plain", "markdown", "html"],
        &["plain", "markdown"],
    ] {
        assert!(holds(list), "{list:?}");
    }
    for list in [&["markdown_extra", "plain"][..], &["a\"markdown"], &[]] {
        assert!(!holds(list), "{list:?}");
    }
}

/// The extendr binding returns a string list as JSON text when the function is JSON-bridged, here
/// because of its enum parameter. The test must parse it, and the binding must agree.
#[test]
fn r_parses_the_json_text_of_a_bridged_function() {
    let function = FunctionDef {
        name: "list_renderers".into(),
        rust_path: "sample::list_renderers".into(),
        params: vec![ParamDef {
            name: "format".into(),
            ty: TypeRef::Named("Format".into()),
            ..Default::default()
        }],
        return_type: string_list(),
        error_type: Some("Error".into()),
        ..Default::default()
    };
    let format = EnumDef {
        name: "Format".into(),
        rust_path: "sample::Format".into(),
        ..Default::default()
    };
    let parsed: NewAlefConfig = toml::from_str(&config()).expect("config parses");
    let e2e = parsed.crates[0].e2e.clone().expect("e2e config");
    let resolved = parsed.resolve().expect("config resolves").remove(0);
    let group = FixtureGroup {
        category: "sample".to_string(),
        fixtures: vec![serde_json::from_value(fixture()).expect("fixture parses")],
    };
    let functions = [function.clone()];
    let enums = [format.clone()];
    let out: String = super::r::RCodegen
        .generate(&[group], &e2e, &resolved, &[], &enums, &functions, &[])
        .expect("e2e codegen succeeds")
        .into_iter()
        .map(|file| file.content)
        .collect();
    assert!(out.contains("result <- jsonlite::fromJSON(list_renderers("), "{out}");
    assert!(out.contains(r#"expect_true("markdown" %in% result)"#), "{out}");

    let api = ApiSurface {
        crate_name: "sample".into(),
        functions: vec![function],
        enums: vec![format],
        ..Default::default()
    };
    let binding: String = get_backend(Language::R)
        .generate_bindings(&api, &resolved)
        .expect("R bindings generate")
        .into_iter()
        .map(|file| file.content)
        .collect();
    assert!(
        binding.contains("pub fn list_renderers(format: String) -> String {"),
        "{binding}"
    );
}
