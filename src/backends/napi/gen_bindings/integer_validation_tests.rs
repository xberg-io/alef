//! Integer-input validation for generated N-API bindings (issue #1031).
//!
//! `NAPI-RS` converts a JS number to `i64` with `napi_get_value_int64`, which truncates a
//! fractional number and saturates a value beyond the i64 range before the Rust binding runs.
//! These tests pin the generated binding's countermeasure: integer inputs decode through a
//! wrapper that accepts an exact JS integer or a `bigint` and raises a typed `InvalidArg`
//! error otherwise, for `#[napi(object)]` fields and `#[napi]` parameters alike.

use super::NapiBackend;
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

fn node_config() -> crate::core::config::ResolvedCrateConfig {
    node_config_with("")
}

fn node_config_with(crate_tables: &str) -> crate::core::config::ResolvedCrateConfig {
    let base = r#"
[workspace]
languages = ["node"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
"#;
    let cfg: crate::core::config::new_config::NewAlefConfig = toml::from_str(&format!("{base}{crate_tables}")).unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn integer_param(name: &str, ty: PrimitiveType) -> ParamDef {
    ParamDef {
        name: name.to_owned(),
        ty: TypeRef::Primitive(ty),
        ..ParamDef::default()
    }
}

fn integer_field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_owned(),
        ty,
        ..FieldDef::default()
    }
}

/// An API with the shapes the defect covers: i64/u64 struct fields (required and optional)
/// and i64/u64 free-function parameters.
fn integer_api() -> ApiSurface {
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "PageOptions".to_string(),
                rust_path: "test_lib::PageOptions".to_string(),
                fields: vec![
                    integer_field("limit", TypeRef::Primitive(PrimitiveType::I64)),
                    integer_field("offset", TypeRef::Primitive(PrimitiveType::U64)),
                    integer_field(
                        "cursor",
                        TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::I64))),
                    ),
                ],
                ..TypeDef::default()
            },
            // A defaulted options struct: napi makes the field optional on the binding side even
            // though the core field is required, so the conversion has no error channel.
            TypeDef {
                name: "DefaultsOptions".to_string(),
                rust_path: "test_lib::DefaultsOptions".to_string(),
                has_default: true,
                serde_container_default: true,
                fields: vec![integer_field("limit", TypeRef::Primitive(PrimitiveType::I64))],
                ..TypeDef::default()
            },
        ],
        functions: vec![FunctionDef {
            name: "fetch_page".to_string(),
            rust_path: "test_lib::fetch_page".to_string(),
            params: vec![
                integer_param("limit", PrimitiveType::I64),
                integer_param("offset", PrimitiveType::U64),
                ParamDef {
                    name: "cursor".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::I64),
                    optional: true,
                    ..ParamDef::default()
                },
            ],
            return_type: TypeRef::Unit,
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    }
}

fn generated_lib() -> String {
    let files = NapiBackend.generate_bindings(&integer_api(), &node_config()).unwrap();
    files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generate_bindings must emit lib.rs")
        .content
        .clone()
}

/// The defect itself: a struct field declared as a bare `i64`/`u64` accepts any JS number,
/// so napi truncates `1.5` to `1` and saturates a value past the range with no error.
#[test]
fn struct_integer_fields_decode_through_the_validating_wrapper() {
    let lib = generated_lib();

    assert!(
        lib.contains("pub limit: AlefNapiInt64"),
        "an i64 field must not be declared as bare i64:\n{lib}"
    );
    assert!(
        lib.contains("pub offset: AlefNapiUint64"),
        "a u64 field must not be declared as bare i64:\n{lib}"
    );
    assert!(
        lib.contains("pub cursor: Option<AlefNapiInt64>"),
        "an optional integer field must stay optional while validating the present value:\n{lib}"
    );
    assert!(
        !lib.contains("pub limit: i64") && !lib.contains("pub offset: i64"),
        "bare integer field types let napi truncate or saturate the input silently:\n{lib}"
    );
    assert!(
        lib.contains("impl From<JsPageOptions> for test_lib::PageOptions"),
        "an integer field validates at decode and must not force the whole DTO onto a TryFrom path:\n{lib}"
    );
}

/// A defaulted options field is optional on the binding side; its conversion must stay
/// infallible rather than emitting a `?` in an `impl From`.
#[test]
fn defaulted_integer_field_conversion_stays_infallible() {
    let lib = generated_lib();

    assert!(
        lib.contains("impl From<JsDefaultsOptions> for test_lib::DefaultsOptions"),
        "a defaulted integer field must not force the DTO onto TryFrom:\n{lib}"
    );
    assert!(
        lib.contains("__result.limit = (__v).0;"),
        "the defaulted field must unwrap its wrapper without a fallible conversion:\n{lib}"
    );
    assert!(
        !lib.contains("impl TryFrom<JsDefaultsOptions>"),
        "a defaulted integer field must not force the DTO onto TryFrom:\n{lib}"
    );
}

/// A `#[napi]` function parameter needs the same treatment as a struct field.
#[test]
fn function_integer_parameters_decode_through_the_validating_wrapper() {
    let lib = generated_lib();

    assert!(
        lib.contains("pub fn fetch_page(limit: AlefNapiInt64, offset: AlefNapiUint64"),
        "integer parameters must be declared with the validating wrapper:\n{lib}"
    );
    let call = lib
        .find("fetch_page(")
        .map(|index| &lib[index.saturating_sub(40)..])
        .unwrap_or_else(|| panic!("the generated binding must call the core function:\n{lib}"));
    assert!(
        call.contains("limit_core") && call.contains("offset_core"),
        "the wrapper must be converted to the core integer before the core call:\n{call}"
    );
}

/// The emitted helper rejects a fractional JS number instead of truncating it.
#[test]
fn validation_rejects_fractional_numbers() {
    let lib = generated_lib();

    assert_eq!(
        lib.matches("value.fract() != 0.0").count(),
        2,
        "both the signed and unsigned decoders must reject a fractional number:\n{lib}"
    );
    assert!(
        lib.contains("napi::Status::InvalidArg"),
        "rejection must surface as a typed napi error:\n{lib}"
    );
}

/// The emitted helper rejects a JS number beyond the signed/unsigned 64-bit range instead of
/// saturating it.
#[test]
fn validation_rejects_numbers_outside_the_integer_range() {
    let lib = generated_lib();

    assert!(
        lib.contains("9_223_372_036_854_775_808.0"),
        "the signed decoder must compare against the exclusive 2^63 bound:\n{lib}"
    );
    assert!(
        lib.contains("18_446_744_073_709_551_616.0"),
        "the unsigned decoder must compare against the exclusive 2^64 bound:\n{lib}"
    );
    assert!(
        lib.contains("outside the i64 range") && lib.contains("outside the u64 range"),
        "an out-of-range value must report the reason:\n{lib}"
    );
}

/// A valid JS integer is cast to the core type, not routed through napi's numeric conversion.
#[test]
fn validation_accepts_in_range_numbers() {
    let lib = generated_lib();

    assert!(
        lib.contains("Ok(Self(value as i64))"),
        "a validated signed number must reach the core type by an explicit cast:\n{lib}"
    );
    assert!(
        lib.contains("Ok(Self(value as u64))"),
        "a validated unsigned number must reach the core type by an explicit cast:\n{lib}"
    );
}

/// A value that is neither a number nor an in-range integer is rejected with the typed error.
#[test]
fn validation_rejects_non_number_inputs() {
    let lib = generated_lib();

    assert!(
        lib.contains("a value that is not an integer number"),
        "a non-number input must be reported, not coerced:\n{lib}"
    );
    assert!(
        !lib.contains("napi::bindgen_prelude::BigInt") && !lib.contains("napi_get_value_bigint_words"),
        "the wrapper must not depend on napi's napi6-only bigint surface:\n{lib}"
    );
}

/// An absent optional field or parameter stays `None`; only a present value is validated.
#[test]
fn optional_integer_inputs_remain_absentable() {
    let lib = generated_lib();

    assert!(
        lib.contains("pub cursor: Option<AlefNapiInt64>"),
        "an optional struct field must stay optional:\n{lib}"
    );
    assert!(
        lib.contains("cursor: Option<AlefNapiInt64>"),
        "an optional function parameter must stay optional:\n{lib}"
    );
    // `NAPI-RS`'s `Option<T>` decode handles `undefined`/`null` before it reaches the wrapper.
    assert!(
        lib.contains("Option<AlefNapiInt64>"),
        "absent values must bypass validation, not become a required integer:\n{lib}"
    );
}

fn output_api() -> ApiSurface {
    let wide = |name: &str, return_type: TypeRef| FunctionDef {
        name: name.to_owned(),
        rust_path: format!("test_lib::{name}"),
        return_type,
        ..FunctionDef::default()
    };
    let u64_ty = || TypeRef::Primitive(PrimitiveType::U64);
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![
            wide("total", u64_ty()),
            wide("maybe", TypeRef::Optional(Box::new(u64_ty()))),
            wide("rows", TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(u64_ty()))))),
            wide("by_name", TypeRef::Map(Box::new(TypeRef::String), Box::new(u64_ty()))),
            wide("width", TypeRef::Primitive(PrimitiveType::Usize)),
        ],
        ..ApiSurface::default()
    }
}

fn bigint_config() -> crate::core::config::ResolvedCrateConfig {
    node_config_with("\n[crates.node]\nu64_as_bigint = true\n")
}

/// A return-only API needs the wrappers too, and no result may be cast to `i64` (issue #1232).
#[test]
fn unsigned_results_are_wrapped_instead_of_cast() {
    let files = NapiBackend
        .generate_bindings(&output_api(), &node_config())
        .expect("generation succeeds");
    let lib = &files[0].content;

    assert!(
        !lib.contains("test_lib::total() as i64") && !lib.contains("v as i64"),
        "an unsigned result was cast to i64:\n{lib}"
    );
    for signature in [
        "fn total() -> AlefNapiUint64",
        "fn maybe() -> Option<AlefNapiUint64>",
        "fn rows() -> Vec<Vec<AlefNapiUint64>>",
        "fn by_name() -> HashMap<String, AlefNapiUint64>",
        "fn width() -> AlefNapiUsize",
        "pub struct AlefNapiUint64",
    ] {
        assert!(lib.contains(signature), "missing `{signature}`:\n{lib}");
    }
}

/// `u64_as_bigint` changes the `u64` declarations and nothing else (issue #1228).
#[test]
fn bigint_opt_in_changes_only_the_u64_declarations() {
    let default = NapiBackend
        .generate_type_stubs(&output_api(), &node_config())
        .expect("stubs generate");
    let opted_in = NapiBackend
        .generate_type_stubs(&output_api(), &bigint_config())
        .expect("stubs generate");

    let default = &default[0].content;
    let opted_in = &opted_in[0].content;
    assert!(!default.contains("bigint"), "{default}");
    for declaration in [
        "total(): bigint",
        "maybe(): bigint | null",
        "rows(): Array<Array<bigint>>",
        "byName(): Record<string, bigint>",
        "width(): number",
    ] {
        assert!(opted_in.contains(declaration), "missing `{declaration}`:\n{opted_in}");
    }
}

/// `bigint` crosses through napi's `napi6` surface, which only an opted-in crate enables.
#[test]
fn bigint_opt_in_enables_napi6_in_the_scaffold() {
    let manifest = |config: &crate::core::config::ResolvedCrateConfig| {
        crate::scaffold::scaffold(&output_api(), config, &[crate::core::config::Language::Node])
            .expect("scaffold")
            .into_iter()
            .find(|file| file.path.ends_with("test-lib-node/Cargo.toml"))
            .expect("the node manifest")
            .content
    };

    assert!(!manifest(&node_config()).contains("napi6"));
    assert!(manifest(&bigint_config()).contains("\"napi6\""));
}

fn serde_struct(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_owned(),
        rust_path: format!("test_lib::{name}"),
        has_serde: true,
        fields,
        ..TypeDef::default()
    }
}

/// A field the extractor lowered from a homogeneous tuple.
fn tuple_field(name: &str, element: PrimitiveType, optional: bool) -> FieldDef {
    FieldDef {
        optional,
        sanitized: true,
        ..integer_field(name, TypeRef::Vec(Box::new(TypeRef::Primitive(element))))
    }
}

/// A callback that receives a struct with integers nested one level down, and one without any.
fn callback_api() -> ApiSurface {
    let param = |name: &str, ty: &str| ParamDef {
        name: name.to_owned(),
        ty: TypeRef::Named(ty.to_owned()),
        is_ref: true,
        ..ParamDef::default()
    };
    let method = |name: &str, param: ParamDef| MethodDef {
        name: name.to_owned(),
        params: vec![param],
        error_type: Some("TestError".to_owned()),
        ..MethodDef::default()
    };
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            serde_struct(
                "Stats",
                vec![
                    tuple_field("range", PrimitiveType::Usize, false),
                    tuple_field("window", PrimitiveType::U64, true),
                ],
            ),
            serde_struct(
                "Report",
                vec![integer_field("stats", TypeRef::Named("Stats".to_owned()))],
            ),
            serde_struct("Label", vec![integer_field("text", TypeRef::String)]),
            TypeDef {
                name: "Sink".to_owned(),
                rust_path: "test_lib::Sink".to_owned(),
                is_trait: true,
                methods: vec![
                    method("report", param("report", "Report")),
                    method("label", param("label", "Label")),
                ],
                ..TypeDef::default()
            },
        ],
        ..ApiSurface::default()
    }
}

fn callback_lib() -> String {
    let config = node_config_with(
        "\n[[crates.trait_bridges]]\ntrait_name = \"Sink\"\nregister_fn = \"register_sink\"\n\
         registry_getter = \"test_lib::registry\"\n",
    );
    NapiBackend
        .generate_bindings(&callback_api(), &config)
        .expect("generation succeeds")
        .remove(0)
        .content
}

/// `as _` cannot produce the wrapper a tuple field is declared with (E0605).
#[test]
fn sanitized_integer_tuple_fields_wrap_each_element() {
    let lib = callback_lib();
    for initializer in [
        "range: vec![AlefNapiUsize(val.range.0), AlefNapiUsize(val.range.1)]",
        "window: val.window.map(|t| vec![AlefNapiUint64(t.0), AlefNapiUint64(t.1)])",
    ] {
        assert!(lib.contains(initializer), "missing `{initializer}`:\n{lib}");
    }
}

/// A failed conversion of a struct argument leaves no value to pass, so it is checked first.
#[test]
fn struct_callback_arguments_holding_wide_integers_are_checked_before_the_call() {
    let lib = callback_lib();
    for code in [
        "AlefNapiExact::alef_exact(&JsReport::from((*report).clone()))",
        "impl AlefNapiExact for JsReport",
        "self.stats.alef_exact()?;",
        "impl AlefNapiExact for JsStats",
        "self.range.alef_exact()?;",
        "self.window.alef_exact()?;",
    ] {
        assert!(lib.contains(code), "missing `{code}`:\n{lib}");
    }
    assert!(!lib.contains("AlefNapiExact::alef_exact(&JsLabel"), "{lib}");
}
