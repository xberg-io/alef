//! Fixture generation and toolchain helpers shared by the authored stub return tests.
#![allow(dead_code)]

use std::path::Path;
use std::process::{Command, Output};

use alef::core::config::NewAlefConfig;
use alef::core::ir::{EnumDef, FieldDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};

pub const RECEIPT: &str = r#"{"id":"invokes_backend","description":"the registered backend is called",
  "call":"register_backend",
  "input":{"backend":{"name":"test-backend","supports_language":true,
                      "process_image":{"content":"receipt from the stub"}}},
  "follow_up":[{"call":"extract","input":{"path":"page.png"},
    "assertions":[{"type":"equals","value":"receipt from the stub"}]}]}"#;

pub fn generate(language: &str, test_file: &str) -> String {
    generate_for(language, test_file, RECEIPT, receipt_methods(), &[])
}

pub fn receipt_methods() -> Vec<MethodDef> {
    let parameter = |name: &str, ty: TypeRef| ParamDef {
        name: name.to_string(),
        ty,
        ..ParamDef::default()
    };
    let methods = vec![
        MethodDef {
            name: "supports_language".to_string(),
            receiver: Some(ReceiverKind::Ref),
            params: vec![parameter("language", TypeRef::String)],
            return_type: TypeRef::Primitive(PrimitiveType::Bool),
            has_default_impl: true,
            ..MethodDef::default()
        },
        MethodDef {
            name: "process_image".to_string(),
            receiver: Some(ReceiverKind::Ref),
            params: vec![parameter("image", TypeRef::Bytes)],
            return_type: TypeRef::Named("Document".to_string()),
            ..MethodDef::default()
        },
    ];
    methods
}

pub fn generate_for(
    language: &str,
    test_file: &str,
    fixture: &str,
    methods: Vec<MethodDef>,
    enums: &[EnumDef],
) -> String {
    generate_files(language, fixture, methods, enums)
        .into_iter()
        .find(|(path, _)| path.ends_with(test_file))
        .unwrap_or_else(|| panic!("{language}: no {test_file}"))
        .1
}

/// Every file of the suite, as its path and content.
pub fn generate_files(
    language: &str,
    fixture: &str,
    methods: Vec<MethodDef>,
    enums: &[EnumDef],
) -> Vec<(std::path::PathBuf, String)> {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("receipt.json"), fixture).expect("fixture");
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "Backend"
super_trait = "Plugin"
register_fn = "register_backend"
unregister_fn = "unregister_backend"

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.packages.node]
name = "sample"
[crates.e2e.packages.wasm]
name = "sample"

[crates.e2e.call]
function = "extract"
module = "sample"

[crates.e2e.calls.register_backend]
function = "register_backend"
returns_void = true
[crates.e2e.calls.register_backend.overrides.elixir]
module = "Sample"
[crates.e2e.calls.register_backend.overrides.c]
function = "sample_register_backend"
extra_args = ["NULL"]
[[crates.e2e.calls.register_backend.args]]
name = "backend"
field = "input.backend"
type = "test_backend"
trait = "Backend"

[crates.e2e.calls.extract]
function = "extract"
result_var = "result"
result_is_simple = true
[crates.e2e.calls.extract.overrides.elixir]
module = "Sample"
[crates.e2e.calls.extract.overrides.c]
function = "sample_extract"
raw_c_result_type = "char*"
[[crates.e2e.calls.extract.args]]
name = "path"
field = "input.path"
type = "string"
"#,
        fixtures = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let backend = TypeDef {
        name: "Backend".to_string(),
        rust_path: "sample::Backend".to_string(),
        is_trait: true,
        methods,
        ..TypeDef::default()
    };
    let document = TypeDef {
        name: "Document".to_string(),
        rust_path: "sample::Document".to_string(),
        has_serde: true,
        fields: vec![
            field("content", TypeRef::String),
            field("page_count", TypeRef::Primitive(PrimitiveType::U32)),
            field(
                "extra",
                TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Primitive(PrimitiveType::U32)),
                ),
            ),
        ],
        ..TypeDef::default()
    };
    let (files, error) = alef::e2e::generate_e2e(
        &resolved,
        &e2e,
        Some(&[language.to_string()]),
        &[backend, document],
        enums,
        &[],
        &[],
    )
    .expect("generation succeeds");
    assert!(error.is_none(), "{language}: {error:?}");
    files.into_iter().map(|file| (file.path, file.content)).collect()
}

pub fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    }
}

/// npm installs `tsc` as a batch file on Windows, which `Command` finds only by its full name, and CI
/// names the Windows Ruby that holds the gems in `ALEF_TEST_RUBY_EXECUTABLE`. ~keep
pub fn program(tool: &str) -> std::ffi::OsString {
    match tool {
        "tsc" if cfg!(windows) => "tsc.cmd".into(),
        "rscript" => "Rscript".into(),
        "elixir" if cfg!(windows) => "elixir.bat".into(),
        "ruby" if cfg!(windows) => std::env::var_os("ALEF_TEST_RUBY_EXECUTABLE").unwrap_or_else(|| tool.into()),
        _ => tool.into(),
    }
}

pub fn available(tool: &str, probe: &[&str]) -> bool {
    let found = Command::new(program(tool))
        .args(probe)
        .output()
        .is_ok_and(|output| output.status.success());
    let required = format!("ALEF_REQUIRE_{}", tool.to_uppercase());
    assert!(
        found || std::env::var_os(&required).is_none(),
        "{required} is set but {tool} is unavailable"
    );
    found
}

pub fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("source");
}

pub fn run(root: &Path, tool: &str, arguments: &[&str]) -> Output {
    Command::new(program(tool))
        .args(arguments)
        .current_dir(root)
        .output()
        .unwrap_or_else(|error| panic!("run {tool}: {error}"))
}

/// The run passes against a binding that calls the backend and fails against one that never does,
/// and unregisters the backend either way.
pub fn assert_receipt(tool: &str, source: &str, outcome: impl Fn(bool) -> Output) {
    for calls_backend in [true, false] {
        let output = outcome(calls_backend);
        let report = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), calls_backend, "{tool}\n{report}\n{source}");
        assert!(
            report.contains("unregistered test-backend"),
            "{tool}\n{report}\n{source}"
        );
        if !calls_backend {
            assert!(report.contains("receipt from the stub"), "{tool}\n{report}");
        }
    }
}
