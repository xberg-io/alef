//! A fixture argument named like the call's result local must not make a generated test declare
//! that local twice (alef#1387).

use super::{E2eCodegen, all_generators};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};
use crate::e2e::config::{ArgMapping, CallConfig, CallOverride, E2eConfig};
use crate::e2e::fixture::{Assertion, Fixture, FixtureGroup};

/// Languages that reject a second declaration of a local in the same scope.
const DECLARING: &[&str] = &[
    "java",
    "csharp",
    "kotlin",
    "kotlin_android",
    "swift",
    "dart",
    "node",
    "wasm",
    "go",
    "zig",
    "c",
];

/// `owned` is the arg setting under which Java passes a fresh value instead of the local.
fn generate(language: &str, owned: bool) -> String {
    let (fixture, e2e_config, config, documents, classify) = contract(owned);
    let generator = generator(language);
    let files = generator
        .generate(
            &[FixtureGroup {
                category: "contract".into(),
                fixtures: vec![fixture],
            }],
            &e2e_config,
            &config,
            &[documents],
            &[],
            &[classify],
            &[],
        )
        .expect("generates");
    files
        .into_iter()
        .filter(|file| file.path.to_string_lossy().to_lowercase().contains("contract"))
        .map(|file| format!("==== {}\n{}", file.path.display(), file.content))
        .collect()
}

fn generator(language: &str) -> Box<dyn E2eCodegen> {
    all_generators()
        .into_iter()
        .find(|generator| generator.language_name() == language)
        .expect("a generator")
}

/// A call whose one argument is named like its result local.
fn contract(owned: bool) -> (Fixture, E2eConfig, ResolvedCrateConfig, TypeDef, FunctionDef) {
    let fixture = Fixture {
        id: "classify_owned".into(),
        description: "Classify".into(),
        input: serde_json::json!({ "result": { "content": "a" } }),
        assertions: vec![Assertion {
            assertion_type: "not_empty".into(),
            ..Assertion::default()
        }],
        ..Fixture::default()
    };
    let mut call = CallConfig {
        function: "classify".into(),
        module: "sample_core".into(),
        result_var: "result".into(),
        args: vec![ArgMapping {
            name: "result".into(),
            field: "input.result".into(),
            arg_type: "json_object".into(),
            optional: false,
            owned,
            element_type: Some("Document".into()),
            go_type: Some("Document".into()),
            vec_inner_is_ref: false,
            trait_name: None,
        }],
        ..CallConfig::default()
    };
    // The Java shape of alef#1387: the input is bound to a local the call then passes on.
    call.overrides.insert(
        "java".into(),
        CallOverride {
            options_via: Some("from_json".into()),
            options_type: Some("Document".into()),
            ..CallOverride::default()
        },
    );
    let documents = TypeDef {
        name: "Document".into(),
        rust_path: "sample_core::Document".into(),
        fields: vec![FieldDef {
            name: "content".into(),
            ty: TypeRef::String,
            ..FieldDef::default()
        }],
        has_serde: true,
        ..TypeDef::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample_core".into(),
        ..ResolvedCrateConfig::default()
    };
    let classify = FunctionDef {
        name: "classify".into(),
        rust_path: "sample_core::classify".into(),
        params: vec![ParamDef {
            name: "result".into(),
            ty: TypeRef::Named("Document".into()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Named("Document".into()),
        ..FunctionDef::default()
    };
    let e2e_config = E2eConfig {
        call,
        ..E2eConfig::default()
    };
    (fixture, e2e_config, config, documents, classify)
}

/// Lines declaring a local named `result`, per generated test file.
fn declarations(file: &str) -> usize {
    file.lines()
        .map(str::trim_start)
        .filter(|line| {
            [
                "var result ",
                "val result ",
                "let result ",
                "const result ",
                "final result ",
            ]
            .iter()
            .any(|declaration| line.starts_with(declaration))
                || line.starts_with("result, err :=")
                || line.starts_with("result :=")
        })
        .count()
}

#[test]
fn no_language_declares_the_result_local_twice() {
    for language in DECLARING {
        let output = generate(language, false);
        assert!(!output.is_empty(), "{language}: no contract test was generated");
        for file in output.split("==== ") {
            assert!(declarations(file) <= 1, "{language} declares `result` twice:\n{file}");
        }
    }
}

#[test]
fn java_keeps_the_argument_local_and_renames_the_result_local() {
    let output = generate("java", false);

    assert!(output.contains("var result = JsonUtil.fromJson("), "{output}");
    assert!(
        output.contains("var outcome = SampleCore.classify(result);"),
        "{output}"
    );
    assert!(output.contains("assertFalse(outcome.isEmpty()"), "{output}");
}

/// The generated Java contract test compiles against stubs of the binding and of JUnit.
#[test]
fn java_contract_test_with_a_result_argument_compiles() {
    let javac = crate::core::tool_command("javac").arg("--version").output();
    if !javac.is_ok_and(|output| output.status.success()) {
        assert!(
            std::env::var_os("ALEF_REQUIRE_JAVAC").is_none(),
            "ALEF_REQUIRE_JAVAC is set but javac is unavailable"
        );
        return;
    }
    for owned in [false, true] {
        let output = generate("java", owned);
        let (header, test) = output.split_once('\n').expect("a path header");
        assert!(header.ends_with("ContractTest.java"), "{header}");
        compile_java("e2e/ContractTest.java", test);
    }
}

/// The Java docs snippet of a recipe with a `result` input, and of one without the collision.
#[test]
fn java_snippet_with_a_result_argument_compiles() {
    let (fixture, e2e_config, config, documents, _) = contract(false);
    let render = |e2e_config: &E2eConfig| {
        generator("java")
            .render_snippet_body(&fixture, e2e_config, &config, std::slice::from_ref(&documents), &[])
            .expect("renders")
    };
    let colliding = render(&e2e_config);
    assert!(
        colliding.contains("var outcome = SampleCore.classify(result);"),
        "{colliding}"
    );
    assert!(colliding.contains("System.out.println(outcome);"), "{colliding}");

    let mut renamed = e2e_config.clone();
    renamed.call.args[0].name = "document".into();
    let simple = render(&renamed);
    assert!(
        simple.contains("var result = SampleCore.classify(document);"),
        "{simple}"
    );
    assert!(simple.contains("System.out.println(result);"), "{simple}");

    let javac = crate::core::tool_command("javac").arg("--version").output();
    if javac.is_ok_and(|output| output.status.success()) {
        compile_java("Example.java", &colliding);
        compile_java("Example.java", &simple);
    } else {
        assert!(
            std::env::var_os("ALEF_REQUIRE_JAVAC").is_none(),
            "ALEF_REQUIRE_JAVAC is set but javac is unavailable"
        );
    }
}

/// Compile `source`, written to `name` under the package, against the stubs.
fn compile_java(name: &str, test: &str) {
    let package = "unconfigured/alef";
    let stubs = [
        (
            format!("{package}/Document.java"),
            "package unconfigured.alef; public class Document { public boolean isEmpty() { return false; } }",
        ),
        (
            format!("{package}/JsonUtil.java"),
            "package unconfigured.alef; public class JsonUtil { \
             public static <T> T fromJson(String json, Class<T> type) { return null; } }",
        ),
        (
            format!("{package}/SampleCore.java"),
            "package unconfigured.alef; public class SampleCore { \
             public static Document classify(Document value) { return value; } }",
        ),
        (
            "org/junit/jupiter/api/Test.java".to_string(),
            "package org.junit.jupiter.api; public @interface Test {}",
        ),
        (
            "org/junit/jupiter/api/Assertions.java".to_string(),
            "package org.junit.jupiter.api; public class Assertions { \
             public static void assertFalse(boolean value, String message) {} }",
        ),
        (format!("{package}/{name}"), test),
    ];
    let directory = tempfile::tempdir().expect("temp dir");
    let mut command = crate::core::tool_command("javac");
    command.arg("-d").arg(directory.path().join("out"));
    for (name, source) in stubs {
        let file = directory.path().join(name);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("create package");
        std::fs::write(&file, source).expect("write source");
        command.arg(file);
    }
    let compiled = command.output().expect("run javac");
    assert!(
        compiled.status.success(),
        "{}\n{test}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}
