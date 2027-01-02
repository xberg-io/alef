//! Assertions that address an element of a list result (`[0]`, `[0].index`) must render in every
//! backend instead of being refused by the field availability oracle.
//!
//! The `#[ignore]`d tests run the generated C, Go, Python, Rust and Zig suites against a
//! hand-written binding, once returning the asserted values and once returning others.

use std::path::Path;
use std::process::{Command, Output};

use alef::core::backend::GeneratedFile;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{EnumDef, EnumVariant, FieldDef, FunctionDef, PrimitiveType, TypeDef, TypeRef};
use alef::e2e::codegen::{E2eCodegen, all_generators};
use alef::e2e::fixture::{Fixture, FixtureGroup};

const TOML: &str = r#"
[workspace]
languages = ["rust"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"
result_fields = ["index", "score", "label", "tags", "note", "kind"]

[crates.e2e.call]
function = "rerank"
module = "MyLib"
result_var = "result"
async = false
returns_result = true
result_is_array = true

[crates.e2e.calls.embed_texts]
function = "embed_texts"
module = "MyLib"
result_var = "result"
async = false
returns_result = true
result_is_array = true
"#;

fn type_defs() -> Vec<TypeDef> {
    let field = |name: &str, ty: TypeRef| FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    };
    vec![TypeDef {
        name: "RerankedDocument".to_string(),
        rust_path: "mylib::RerankedDocument".to_string(),
        has_serde: true,
        fields: vec![
            field("index", TypeRef::Primitive(PrimitiveType::U32)),
            field("score", TypeRef::Primitive(PrimitiveType::F32)),
            field("label", TypeRef::String),
            field("tags", TypeRef::Vec(Box::new(TypeRef::String))),
            FieldDef {
                optional: true,
                ..field("note", TypeRef::Optional(Box::new(TypeRef::String)))
            },
            field("kind", TypeRef::Named("Kind".to_string())),
        ],
        ..TypeDef::default()
    }]
}

fn functions() -> Vec<FunctionDef> {
    let function = |name: &str, return_type: TypeRef| FunctionDef {
        name: name.to_string(),
        rust_path: format!("mylib::{name}"),
        return_type,
        error_type: Some("Error".to_string()),
        ..FunctionDef::default()
    };
    let vec = |inner: TypeRef| TypeRef::Vec(Box::new(inner));
    vec![
        function("rerank", vec(TypeRef::Named("RerankedDocument".to_string()))),
        function("embed_texts", vec(vec(TypeRef::Primitive(PrimitiveType::F32)))),
    ]
}

fn enums() -> Vec<EnumDef> {
    let variant = |name: &str| EnumVariant {
        name: name.to_string(),
        ..EnumVariant::default()
    };
    vec![EnumDef {
        name: "Kind".to_string(),
        rust_path: "mylib::Kind".to_string(),
        variants: vec![variant("Text"), variant("Image")],
        has_serde: true,
        ..EnumDef::default()
    }]
}

fn fixture(id: &str, call: Option<&str>, assertions: serde_json::Value) -> Fixture {
    Fixture {
        id: id.to_string(),
        category: Some("lists".to_string()),
        description: id.to_string(),
        call: call.map(str::to_string),
        input: serde_json::json!({}),
        assertions: serde_json::from_value(assertions).expect("assertions deserialize"),
        ..Fixture::default()
    }
}

fn fixtures() -> Vec<Fixture> {
    vec![
        fixture(
            "rerank_elements",
            None,
            serde_json::json!([
                { "type": "equals", "field": "[0].index", "value": 1 },
                { "type": "greater_than", "field": "[1].score", "value": 0 },
                { "type": "equals", "field": "[0].label", "value": "first" },
                { "type": "count_equals", "field": "[0].tags", "value": 2 },
                { "type": "contains", "field": "[0].tags", "value": "a" },
                { "type": "equals", "field": "[0].note", "value": "n" },
                { "type": "equals", "field": "[1].kind", "value": "Image" }
            ]),
        ),
        fixture(
            "embed_elements",
            Some("embed_texts"),
            serde_json::json!([
                { "type": "count_equals", "field": "[0]", "value": 3 },
                { "type": "not_empty", "field": "[0]" },
                { "type": "count_min", "field": "[1]", "value": 1 }
            ]),
        ),
    ]
}

fn generate(generator: &dyn E2eCodegen, toml_source: &str, fixtures: Vec<Fixture>) -> Vec<GeneratedFile> {
    let config: NewAlefConfig = toml::from_str(toml_source).expect("config parses");
    let e2e = config.crates[0].e2e.clone().expect("[e2e] section");
    let resolved = config.resolve().expect("config resolves").remove(0);
    let groups = vec![FixtureGroup {
        category: "lists".to_string(),
        fixtures,
    }];
    generator
        .generate(&groups, &e2e, &resolved, &type_defs(), &enums(), &functions(), &[])
        .unwrap_or_else(|error| panic!("{}: {error:#}", generator.language_name()))
}

fn generator(language: &str) -> Box<dyn E2eCodegen> {
    all_generators()
        .into_iter()
        .find(|generator| generator.language_name() == language)
        .unwrap_or_else(|| panic!("no {language} e2e generator"))
}

fn text(files: &[GeneratedFile]) -> String {
    files
        .iter()
        .map(|file| file.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Per backend, how it spells `[0].index`, the nested list `[0]` and the optional `[0].note`.
const EXPECTED: &[(&str, [&str; 3])] = &[
    (
        "rust",
        ["result[0].index, 1", "result[0].len(), 3", "result[0].note.as_ref()"],
    ),
    (
        "python",
        ["result[0].index == 1", "len(result[0]) == 3", "result[0].note == \"n\""],
    ),
    (
        "node",
        [
            "result[0].index).toBe(1)",
            "result[0].length).toBe(3)",
            "result[0].note ?? \"\"",
        ],
    ),
    (
        "wasm",
        [
            "result[0].index)).toBe(1)",
            "result[0].length).toBe(3)",
            "result[0].note ?? \"\"",
        ],
    ),
    (
        "go",
        [
            "result[0].Index != 1",
            "len(result[0]), 3",
            "element0Note = string(*result[0].Note)",
        ],
    ),
    (
        "java",
        ["result.get(0).index()", "result.get(0).size()", "result.get(0).note()"],
    ),
    (
        "kotlin",
        ["result.first().index()", "result.first().size", "result.first().note()"],
    ),
    (
        "kotlin_android",
        ["result.first().index", "result.first().size", "result.first().note"],
    ),
    ("csharp", ["result[0].Index == 1", "result[0].Count", "result[0].Note"]),
    (
        "php",
        ["$result[0]->index", "assertCount(3, $result[0])", "$result[0]->note"],
    ),
    (
        "ruby",
        [
            "result[0].index).to eq(1)",
            "result[0].length).to eq(3)",
            "result[0].note",
        ],
    ),
    (
        "elixir",
        [
            "Enum.at(result, 0).index == 1",
            "length(Enum.at(result, 0)) == 3",
            "Enum.at(result, 0).note",
        ],
    ),
    ("r", ["result[[1]]$index", "length(result[[1]]), 3", "result[[1]]$note"]),
    (
        "c",
        [
            "alef_json_get_string(element_0, \"index\")",
            "alef_json_array_count(element_0) == 3",
            "alef_json_get_string(element_0, \"note\")",
        ],
    ),
    (
        "zig",
        [
            "result.array.items[0].object.get(\"index\")",
            "result.array.items[0].array.items.len",
            "result.array.items[0].object.get(\"note\")",
        ],
    ),
    (
        "dart",
        [
            "result[0].index, equals(1)",
            "result[0].length, equals(3)",
            "result[0].note",
        ],
    ),
    ("swift", ["result[0].index, 1", "result[0].count, 3", "result[0].note"]),
    ("brew", [".[0].index", ".[0] | length", ".[0].note"]),
];

#[test]
fn every_backend_renders_assertions_on_list_elements() {
    for (language, expected) in EXPECTED {
        let output = text(&generate(generator(language).as_ref(), TOML, fixtures()));
        for needle in expected {
            assert!(output.contains(needle), "{language}: missing `{needle}` in:\n{output}");
        }
        for refusal in ["not available on", "skipped: field", "element field"] {
            assert!(!output.contains(refusal), "{language}: refused an element:\n{output}");
        }
    }
}

/// Gleam has no index syntax, and Homebrew and the PHP extension render no call assertions.
#[test]
fn the_backends_without_element_access_are_exactly_the_known_ones() {
    let without: Vec<&str> = all_generators()
        .iter()
        .map(|generator| generator.language_name())
        .filter(|language| !EXPECTED.iter().any(|(expected, _)| expected == language))
        .collect();
    assert_eq!(without, ["php_ext", "gleam", "homebrew"]);

    let gleam = text(&generate(generator("gleam").as_ref(), TOML, fixtures()));
    assert!(gleam.contains("array element field '[0]' not yet supported"), "{gleam}");
    assert!(!gleam.contains("r[0]"), "Gleam has no index syntax:\n{gleam}");
}

/// A call that returns one struct has no elements, so `[0]` stays unresolved.
#[test]
fn an_element_path_on_a_single_struct_result_is_still_refused() {
    let toml_source = TOML
        .replace("result_is_array = true", "")
        .replace("\"rerank\"", "\"top\"");
    let single = fixture(
        "single",
        None,
        serde_json::json!([{ "type": "equals", "field": "[0].index", "value": 1 }]),
    );
    let output = text(&generate(generator("rust").as_ref(), &toml_source, vec![single]));
    assert!(
        output.contains("field '[0].index' not available on result type"),
        "{output}"
    );
}

/// `result_is_vec` makes Rust and C# apply a field to the elements; a path that names its
/// element already must not be indexed a second time.
#[test]
fn an_element_path_is_not_indexed_again_on_a_result_is_vec_call() {
    let toml_source = TOML.replacen(
        "[crates.e2e.calls.embed_texts]",
        "[crates.e2e.call.overrides.rust]\nresult_is_vec = true\n\n\
         [crates.e2e.call.overrides.csharp]\nresult_is_vec = true\n\n\
         [crates.e2e.calls.embed_texts]",
        1,
    );
    for (language, expected, repeated) in [
        ("rust", "result[0].index, 1", "for r in &result"),
        ("csharp", "result[0].Index == 1", "result[0][0]"),
    ] {
        let output = text(&generate(generator(language).as_ref(), &toml_source, fixtures()));
        assert!(output.contains(expected), "{language}: {output}");
        assert!(!output.contains(repeated), "{language}: {output}");
    }
}

#[test]
#[ignore = "requires a C compiler"]
fn generated_c_element_assertions_compile_and_check_the_element() {
    run_suite("c", |directory, values| {
        let root = directory.join("e2e/c");
        write(
            &root.join("mylib.h"),
            "char *mylib_rerank(void);\nchar *mylib_embed_texts(void);\nvoid mylib_free_string(char *value);\n",
        );
        let stub = format!(
            "#include <stdlib.h>\n#include <string.h>\n#include \"mylib.h\"\n\
             char *mylib_rerank(void) {{ return strdup({:?}); }}\n\
             char *mylib_embed_texts(void) {{ return strdup({:?}); }}\n\
             void mylib_free_string(char *value) {{ free(value); }}\n",
            values.reranked, values.embeddings
        );
        write(&root.join("stub.c"), &stub);
        let build = [
            "-std=gnu11",
            "-Wall",
            "-Werror",
            "-I.",
            "main.c",
            "test_lists.c",
            "stub.c",
            "-o",
            "suite",
        ];
        succeed(&root, "cc", &build);
        run(&root, "./suite", &[])
    });
}

#[test]
#[ignore = "requires Go and its module proxy"]
fn generated_go_element_assertions_compile_and_check_the_element() {
    run_suite("go", |directory, values| {
        let package = directory.join("packages/go");
        write(&package.join("go.mod"), "module MyLib\n\ngo 1.26\n");
        let binding = format!(
            "package mylib\n\nimport \"encoding/json\"\n\n\
             type Kind string\n\n\
             type RerankedDocument struct {{\n\
             Index uint32 `json:\"index\"`\nScore float32 `json:\"score\"`\nLabel string `json:\"label\"`\n\
             Tags []string `json:\"tags\"`\nNote *string `json:\"note\"`\nKind Kind `json:\"kind\"`\n}}\n\n\
             func Rerank() (result []RerankedDocument, err error) {{\n\
             err = json.Unmarshal([]byte({:?}), &result)\nreturn\n}}\n\n\
             func EmbedTexts() (result [][]float32, err error) {{\n\
             err = json.Unmarshal([]byte({:?}), &result)\nreturn\n}}\n",
            values.reranked, values.embeddings
        );
        write(&package.join("binding.go"), &binding);
        run(&directory.join("e2e/go"), "go", &["test", "-mod=mod", "./..."])
    });
}

#[test]
#[ignore = "requires Python"]
fn generated_python_element_assertions_check_the_element() {
    run_suite("python", |directory, values| {
        let root = directory.join("e2e/python");
        let stub = format!(
            "import json, types\n\n\
             def rerank():\n    return json.loads({:?}, object_hook=lambda d: types.SimpleNamespace(**d))\n\n\
             def embed_texts():\n    return json.loads({:?})\n",
            values.reranked, values.embeddings
        );
        write(&root.join("MyLib.py"), &stub);
        let program = "from tests.test_lists import *; test_rerank_elements(); test_embed_elements()";
        run(&root, "python3", &["-c", program])
    });
}

#[test]
#[ignore = "requires Cargo and the serde_json dependency"]
fn generated_rust_element_assertions_compile_and_check_the_element() {
    run_suite("rust", |directory, values| {
        let package = directory.join("crates/mylib");
        write(
            &package.join("Cargo.toml"),
            "[package]\nname = \"mylib\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
        );
        let documents: serde_json::Value = serde_json::from_str(values.reranked).expect("stub JSON");
        let documents = documents
            .as_array()
            .expect("a list")
            .iter()
            .map(|document| {
                format!(
                    "RerankedDocument {{ index: {}, score: {}, label: {}.into(), tags: (&{} as &[&str]).iter()\
                     .map(|tag| tag.to_string()).collect(), note: Some({}.into()), kind: Kind::{} }}",
                    document["index"],
                    document["score"],
                    document["label"],
                    document["tags"],
                    document["note"],
                    document["kind"].as_str().expect("a variant"),
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let library = format!(
            "#[derive(Debug)]\npub enum Kind {{ Text, Image }}\n\
             pub struct RerankedDocument {{ pub index: u32, pub score: u32, pub label: String,\n\
             pub tags: Vec<String>, pub note: Option<String>, pub kind: Kind }}\n\
             pub fn rerank() -> Result<Vec<RerankedDocument>, String> {{ Ok(vec![{documents}]) }}\n\
             pub fn embed_texts() -> Result<Vec<Vec<f32>>, String> {{ Ok(vec!{}) }}\n",
            values.embeddings.replace('[', "vec![").replacen("vec![", "[", 1)
        );
        write(&package.join("src/lib.rs"), &library);
        run(&directory.join("e2e/rust"), "cargo", &["test", "--quiet"])
    });
}

#[test]
#[ignore = "requires Zig"]
fn generated_zig_element_assertions_compile_and_check_the_element() {
    run_suite("zig", |directory, values| {
        let root = directory.join("e2e/zig");
        let stub = format!(
            "const std = @import(\"std\");\n\
             pub fn rerank() ![]u8 {{ return std.heap.c_allocator.dupe(u8, {:?}); }}\n\
             pub fn embed_texts() ![]u8 {{ return std.heap.c_allocator.dupe(u8, {:?}); }}\n",
            values.reranked, values.embeddings
        );
        write(&root.join("mylib.zig"), &stub);
        let arguments = [
            "test",
            "-lc",
            "--dep",
            "mylib",
            "-Mroot=src/lists_test.zig",
            "-Mmylib=mylib.zig",
        ];
        run(&root, "zig", &arguments)
    });
}

/// What the stub binding returns.
struct Values {
    reranked: &'static str,
    embeddings: &'static str,
}

/// Satisfies every assertion of [`fixtures`]. `score` is integral because the Zig and Go
/// suites compare a float field with an integer bound.
const ASSERTED: Values = Values {
    reranked: r#"[{"index":1,"score":0,"label":"first","tags":["a","b"],"note":"n","kind":"Text"},{"index":2,"score":2,"label":"second","tags":[],"note":"m","kind":"Image"}]"#,
    embeddings: "[[1.0,2.0,3.0],[4.0]]",
};

/// Differs from [`ASSERTED`] only inside the elements.
const OTHERS: Values = Values {
    reranked: r#"[{"index":9,"score":0,"label":"other","tags":["z"],"note":"z","kind":"Text"},{"index":2,"score":0,"label":"second","tags":[],"note":"m","kind":"Text"}]"#,
    embeddings: "[[1.0],[]]",
};

/// Generate the suite of `language`, then require it to pass against the asserted values and to
/// fail against the others, so a green run cannot mean nothing was checked.
fn run_suite(language: &str, run_against: impl Fn(&Path, &Values) -> Output) {
    for (values, passes) in [(&ASSERTED, true), (&OTHERS, false)] {
        let directory = tempfile::tempdir().expect("native fixture");
        for file in generate(generator(language).as_ref(), TOML, fixtures()) {
            write(&directory.path().join(&file.path), &file.content);
        }
        let output = run_against(directory.path(), values);
        let log = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), passes, "{language}:\n{log}");
        if !passes {
            let lower = log.to_lowercase();
            assert!(
                lower.contains("assert") || lower.contains("fail"),
                "{language} broke instead of asserting:\n{log}"
            );
        }
    }
}

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("create directory");
    std::fs::write(path, content).expect("write file");
}

fn run(directory: &Path, program: &str, arguments: &[&str]) -> Output {
    let program = if program.starts_with("./") {
        Command::new(directory.join(program))
    } else {
        alef::core::tool_command(program)
    };
    let mut command = program;
    command
        .args(arguments)
        .current_dir(directory)
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .expect("start the toolchain")
}

fn succeed(directory: &Path, program: &str, arguments: &[&str]) {
    let output = run(directory, program, arguments);
    assert!(
        output.status.success(),
        "{program}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
