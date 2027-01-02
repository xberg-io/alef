//! Tests of the Kotlin/Native and Multiplatform suites.

use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::{FunctionDef, ParamDef, TypeRef};
use crate::e2e::codegen::E2eCodegen;
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::{Fixture, FixtureGroup};

/// The generated test of a call to `greet(name, hint?)` whose fixture gives no `hint`.
fn generate(layout: &str, description: &str) -> String {
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = ['kotlin']\n[[crates]]\nname = 'sample'\nsources = ['src/lib.rs']\n\
         [crates.kotlin]\npackage = 'dev.sample'\n{layout}\n",
    ))
    .expect("config");
    let config: ResolvedCrateConfig = raw.resolve().expect("resolves").remove(0);
    let e2e: E2eConfig = toml::from_str(
        r#"
[call]
function = "greet"
result_var = "result"
[[call.args]]
name = "name"
field = "input.name"
type = "string"
[[call.args]]
name = "hint"
field = "input.hint"
type = "string"
optional = true
"#,
    )
    .expect("e2e config");
    let param = |name: &str, optional: bool| ParamDef {
        name: name.into(),
        ty: TypeRef::String,
        optional,
        ..Default::default()
    };
    let functions = [FunctionDef {
        name: "greet".into(),
        params: vec![param("name", false), param("hint", true)],
        return_type: TypeRef::String,
        ..Default::default()
    }];
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "greets",
        "description": description,
        "input": { "name": "a" },
        "assertions": [],
    }))
    .expect("fixture");
    let groups = [FixtureGroup {
        category: "contract".into(),
        fixtures: vec![fixture],
    }];
    super::KotlinE2eCodegen
        .generate(&groups, &e2e, &config, &[], &[], &functions, &[])
        .expect("generation")
        .into_iter()
        .find(|file| file.path.ends_with("ContractTest.kt"))
        .expect("test file")
        .content
}

#[test]
fn native_passes_null_for_an_omitted_optional_argument() {
    let source = generate("target = 'native'", "greets");
    assert!(source.contains("greet(name = \"a\", hint = null)"), "{source}");
}

#[test]
fn multiplatform_leaves_an_omitted_optional_argument_to_its_default() {
    let source = generate("mode = 'kmp'", "greets");
    assert!(source.contains("greet(name = \"a\")"), "{source}");
}

#[test]
fn a_description_cannot_open_or_close_a_comment() {
    let source = generate("target = 'native'", "reads src/*.rs and */ and /*/");
    let comment = source
        .lines()
        .find_map(|line| line.trim().strip_prefix("/**")?.strip_suffix("*/"))
        .expect("description comment");
    assert!(!comment.contains("/*") && !comment.contains("*/"), "{comment}");
}
