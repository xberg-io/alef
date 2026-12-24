//! alef#1239: a class passed to an export stays usable, and config types can take an options object.
//!
//! These are source-text assertions on the generated binding.

use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, FieldDef, FunctionDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

fn generate(extra: &str) -> String {
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["wasm"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.wasm]
{extra}
"#
    ))
    .expect("test config must parse");
    let config = config.resolve().expect("test config must resolve").remove(0);
    let settings = TypeDef {
        name: "Settings".to_string(),
        rust_path: "test_lib::Settings".to_string(),
        fields: vec![FieldDef {
            name: "max_depth".to_string(),
            ty: TypeRef::Primitive(PrimitiveType::U32),
            ..Default::default()
        }],
        is_clone: true,
        has_default: true,
        ..Default::default()
    };
    let engine = TypeDef {
        name: "Engine".to_string(),
        rust_path: "test_lib::Engine".to_string(),
        is_opaque: true,
        is_clone: true,
        ..Default::default()
    };
    let param = |name: &str, ty: &str, optional: bool| ParamDef {
        name: name.to_string(),
        ty: TypeRef::Named(ty.to_string()),
        optional,
        is_ref: true,
        ..Default::default()
    };
    let function = |name: &str, params: Vec<ParamDef>| FunctionDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        params,
        return_type: TypeRef::Primitive(PrimitiveType::U32),
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![settings, engine],
        functions: vec![
            function("run", vec![param("engine", "Engine", false)]),
            function("run_maybe", vec![param("engine", "Engine", true)]),
        ],
        ..Default::default()
    };
    WasmBackend
        .generate_bindings(&api, &config)
        .expect("generation should succeed")
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be generated")
        .content
}

#[test]
fn a_required_class_argument_is_borrowed_and_an_optional_one_is_copied() {
    let content = generate("");

    assert!(content.contains("pub fn run(engine: &WasmEngine)"), "{content}");
    assert!(
        content.contains("engine: Option<AlefOptionalWasmEngine>"),
        "an optional class must not be taken by value:\n{content}"
    );
    assert!(content.contains("alef_wasm_copy_argument::<WasmEngine>"), "{content}");
    assert!(content.contains("typescript_type = \"WasmEngine\""), "{content}");
    assert_eq!(content.matches("fn alef_wasm_copy_argument<T>").count(), 1, "{content}");
}

#[test]
fn options_constructors_are_opt_in() {
    let content = generate("");

    assert!(!content.contains("alef_wasm_apply_options"), "{content}");
    assert!(!content.contains("WasmSettingsInit"), "{content}");
}

#[test]
fn an_options_constructor_starts_from_the_rust_default() {
    let content = generate("options_constructors = true");

    assert!(
        content.contains("pub fn new(options: Option<AlefWasmSettingsInit>) -> Result<WasmSettings, JsValue>"),
        "{content}"
    );
    assert!(
        content.contains("<WasmSettings as ::core::default::Default>::default()"),
        "{content}"
    );
    assert!(
        content.contains("export type WasmSettingsInit = Partial<Pick<WasmSettings, 'maxDepth'>>;"),
        "{content}"
    );
    assert!(
        content.contains("const ALEF_WASMSETTINGSINIT_KEYS: &[&str] = &[\"maxDepth\"];"),
        "{content}"
    );
}
