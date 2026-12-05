//! Integer-input validation for generated N-API bindings (issue #1031).
//!
//! `NAPI-RS` converts a JS number to `i64` with `napi_get_value_int64`, which truncates a
//! fractional number and saturates a value beyond the i64 range before the Rust binding runs.
//! These tests pin the generated binding's countermeasure: integer inputs decode through a
//! wrapper that accepts an exact JS integer or a `bigint` and raises a typed `InvalidArg`
//! error otherwise, for `#[napi(object)]` fields and `#[napi]` parameters alike.

use super::NapiBackend;
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

fn node_config() -> crate::core::config::ResolvedCrateConfig {
    let cfg: crate::core::config::new_config::NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["node"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
"#,
    )
    .unwrap();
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

/// A `bigint` inside the range is accepted, so callers can pass values beyond 2^53 exactly.
#[test]
fn validation_accepts_in_range_bigints() {
    let lib = generated_lib();

    assert!(
        lib.contains("alef_napi_bigint_magnitude") && lib.contains("napi_get_value_bigint_words"),
        "a bigint must be read through the raw N-API surface, without requiring the napi6 feature:\n{lib}"
    );
    assert!(
        lib.contains("u128::from(words[0])"),
        "the bigint words must be combined into an exact magnitude:\n{lib}"
    );
}

/// A `bigint` outside the range is rejected rather than truncated.
#[test]
fn validation_rejects_out_of_range_bigints() {
    let lib = generated_lib();

    assert!(
        lib.contains("magnitude > 1u128 << 63") && lib.contains("magnitude > i64::MAX as u128"),
        "a signed bigint outside the i64 range must be rejected:\n{lib}"
    );
    assert!(
        lib.contains("negative || magnitude > u64::MAX as u128"),
        "a negative or oversized unsigned bigint must be rejected:\n{lib}"
    );
    assert!(
        lib.contains("bigint outside the i64 range") && lib.contains("bigint outside the u64 range"),
        "an out-of-range bigint must report the reason:\n{lib}"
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
