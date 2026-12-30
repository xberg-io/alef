//! Regression coverage for the nested-config public-identity defect: a native type with NO
//! core `Default` impl of its own but whose nested field type gets a public `options.py`
//! dataclass twin must itself join the dataclass twin set --
//! otherwise its native `#[new]` demands a native `LlmConfig` instance while the public name
//! `LlmConfig` resolves to the unrelated dataclass, and `CaptioningConfig(llm=LlmConfig(...))`
//! raises `TypeError: 'LlmConfig' object is not an instance of 'LlmConfig'`.
//!
//! Every assertion here fails against the pre-fix code, where `options_dataclass_type_names`
//! (and the three independent `typ.has_default` gates in `gen_options_py`/`gen_init_py` this
//! test also exercises) considered only `has_default`, or only a required direct field, never
//! the complete nested field closure of an already-dataclass-backed type.

use super::errors::gen_init_py;
use super::types::{gen_options_py, options_dataclass_type_names};
use crate::core::config::DtoConfig;
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};

const LLM_CONFIG: &str = "LlmConfig";
const CAPTIONING_CONFIG: &str = "CaptioningConfig";
const OCR_PIPELINE_STAGE: &str = "OcrPipelineStage";

/// `LlmConfig`: has a core `Default` impl (the seed of the dataclass set) and one plain field.
/// `CaptioningConfig`: no core `Default` impl (mirrors the real type -- `llm` has no sensible
/// default), a required `llm: LlmConfig` field, and an optional `prompt: Option<String>` field
/// that DOES have a synthesizable default -- so the fix's "required fields with no default sort
/// first" reordering has something to actually reorder against.
fn captioning_config_api() -> ApiSurface {
    ApiSurface {
        types: vec![
            TypeDef {
                name: LLM_CONFIG.to_owned(),
                rust_path: format!("sample_core::{LLM_CONFIG}"),
                has_default: true,
                fields: vec![FieldDef {
                    name: "model".to_owned(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                ..TypeDef::default()
            },
            TypeDef {
                name: CAPTIONING_CONFIG.to_owned(),
                rust_path: format!("sample_core::{CAPTIONING_CONFIG}"),
                has_default: false,
                fields: vec![
                    FieldDef {
                        name: "llm".to_owned(),
                        ty: TypeRef::Named(LLM_CONFIG.to_owned()),
                        optional: false,
                        ..FieldDef::default()
                    },
                    FieldDef {
                        name: "prompt".to_owned(),
                        ty: TypeRef::Optional(Box::new(TypeRef::String)),
                        optional: true,
                        ..FieldDef::default()
                    },
                ],
                ..TypeDef::default()
            },
        ],
        ..ApiSurface::default()
    }
}

fn optional_nested_config_api() -> ApiSurface {
    ApiSurface {
        types: vec![
            TypeDef {
                name: LLM_CONFIG.to_owned(),
                rust_path: format!("sample_core::{LLM_CONFIG}"),
                has_default: true,
                fields: vec![FieldDef {
                    name: "model".to_owned(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                ..TypeDef::default()
            },
            TypeDef {
                name: OCR_PIPELINE_STAGE.to_owned(),
                rust_path: format!("sample_core::{OCR_PIPELINE_STAGE}"),
                has_default: false,
                fields: vec![
                    FieldDef {
                        name: "backend".to_owned(),
                        ty: TypeRef::String,
                        ..FieldDef::default()
                    },
                    FieldDef {
                        name: "llm_config".to_owned(),
                        ty: TypeRef::Optional(Box::new(TypeRef::Named(LLM_CONFIG.to_owned()))),
                        optional: true,
                        ..FieldDef::default()
                    },
                ],
                ..TypeDef::default()
            },
        ],
        ..ApiSurface::default()
    }
}

/// `options_dataclass_type_names` must include the closure-added type, not just the
/// `has_default` seed -- this is the single source of truth every other emitter in this module
/// (and `e2e::codegen::python`) consults to decide a type's public spelling.
#[test]
fn options_dataclass_type_names_includes_a_required_field_of_a_dataclass_type() {
    let api = captioning_config_api();
    let names = options_dataclass_type_names(&api, &[]);
    assert!(names.contains(LLM_CONFIG), "the has_default seed must still be present");
    assert!(
        names.contains(CAPTIONING_CONFIG),
        "a native type with no Default of its own, but a required field whose type IS in the \
         dataclass set, must join the set too -- otherwise its constructor demands a native \
         instance of a type whose public name now resolves to the dataclass twin"
    );
}

#[test]
fn options_dataclass_type_names_includes_a_holder_of_an_optional_dataclass_type() {
    let api = optional_nested_config_api();
    let names = options_dataclass_type_names(&api, &[]);
    assert!(names.contains(LLM_CONFIG), "the has_default seed must still be present");
    assert!(
        names.contains(OCR_PIPELINE_STAGE),
        "a native type with no Default of its own, but an optional field whose type is a public \
         dataclass, must join the set so its constructor accepts the package's public nested type"
    );
}

#[test]
fn gen_options_py_emits_optional_nested_config_holder_as_a_dataclass() {
    let api = optional_nested_config_api();
    let options_py = gen_options_py(
        &api,
        "test_lib",
        "_rust",
        &DtoConfig::default(),
        &[],
        false,
        &[],
        &[],
        false,
    );

    assert!(
        options_py.contains("class OcrPipelineStage:"),
        "options.py must define the optional nested-config holder as a public dataclass:\n{options_py}"
    );
    assert!(
        options_py.contains("    llm_config: LlmConfig | None = None\n"),
        "the holder must accept the public nested dataclass through its optional field:\n{options_py}"
    );
}

/// `options.py` must actually render a `CaptioningConfig` dataclass body (not just report it in
/// the name set) -- and its genuinely required `llm` field must be emitted with NO Python
/// default (a real Rust `Default::default()` for `LlmConfig` was never asked for, so fabricating
/// one and letting `CaptioningConfig()` silently omit `llm` would be a second, quieter defect).
#[test]
fn gen_options_py_emits_captioning_config_with_a_required_llm_field() {
    let api = captioning_config_api();
    let options_py = gen_options_py(
        &api,
        "test_lib",
        "_rust",
        &DtoConfig::default(),
        &[],
        false,
        &[],
        &[],
        false,
    );

    assert!(
        options_py.contains("class CaptioningConfig:"),
        "options.py must define the CaptioningConfig dataclass:\n{options_py}"
    );
    assert!(
        options_py.contains("    llm: LlmConfig\n"),
        "the required `llm` field must have no default (bare `name: Type`, no `= ...`):\n{options_py}"
    );
    assert!(
        !options_py.contains("llm: LlmConfig ="),
        "the required `llm` field must not be given a fabricated default:\n{options_py}"
    );
    assert!(
        !options_py.contains("llm: LlmConfig | None"),
        "the required `llm` field must not be widened to Optional:\n{options_py}"
    );
}

/// `__init__.py` must route `CaptioningConfig` to `.options` (its public spelling is the
/// dataclass), not to the native extension module -- this is the actual surface the reported
/// `pkg.CaptioningConfig is pkg._native.CaptioningConfig -> True` bug lived on.
#[test]
fn gen_init_py_routes_captioning_config_to_options_not_native() {
    let api = captioning_config_api();
    let init_py = gen_init_py(
        &api,
        "_rust",
        "0.0.0",
        &DtoConfig::default(),
        &[],
        &[],
        &std::collections::BTreeMap::new(),
        &std::collections::HashMap::new(),
        &[],
        &std::collections::BTreeMap::new(),
        &ahash::AHashSet::new(),
    );

    // The `.options` import renders either as one line (`from .options import A, B`) or, once
    // the joined names are long enough, as a parenthesized multi-line block -- read from the
    // opening line up to the next blank line so both shapes are covered.
    let options_import_start = init_py
        .find("from .options import")
        .unwrap_or_else(|| panic!("expected a `from .options import ...` statement:\n{init_py}"));
    let options_import_block = init_py[options_import_start..]
        .split("\n\n")
        .next()
        .unwrap_or(&init_py[options_import_start..]);
    assert!(
        options_import_block.contains(CAPTIONING_CONFIG),
        "CaptioningConfig must be imported from .options: {options_import_block}"
    );

    if let Some(native_import_start) = init_py.find("from ._rust import") {
        let native_import_block = init_py[native_import_start..]
            .split("\n\n")
            .next()
            .unwrap_or(&init_py[native_import_start..]);
        assert!(
            !native_import_block.contains(CAPTIONING_CONFIG),
            "CaptioningConfig must NOT also be imported from the native module: {native_import_block}"
        );
    }
}

#[test]
fn gen_options_py_qualifies_a_field_named_after_its_own_builtin_annotation() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "ExtractInput".to_owned(),
            rust_path: "sample_core::ExtractInput".to_owned(),
            has_default: true,
            fields: vec![
                FieldDef {
                    name: "bytes".to_owned(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Bytes)),
                    optional: true,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "label".to_owned(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Bytes)),
                    optional: true,
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };
    let options_py = gen_options_py(
        &api,
        "test_lib",
        "_rust",
        &DtoConfig::default(),
        &[],
        false,
        &[],
        &[],
        false,
    );

    assert!(
        options_py.contains("    bytes: builtins.bytes | None = None\n"),
        "a field named `bytes` must annotate with `builtins.bytes`:\n{options_py}"
    );
    assert!(
        options_py.contains("    label: builtins.bytes | None = None\n"),
        "a sibling field's bare `bytes` also resolves to the shadowing field, so it is qualified too:\n{options_py}"
    );
    assert!(
        options_py.contains("if TYPE_CHECKING:\n    import builtins\n"),
        "options.py must import builtins under TYPE_CHECKING when it uses it:\n{options_py}"
    );
    assert!(
        options_py.contains("from typing import TYPE_CHECKING"),
        "the TYPE_CHECKING block needs its typing import:\n{options_py}"
    );
}

#[test]
fn gen_options_py_omits_builtins_import_when_no_field_shadows() {
    let api = optional_nested_config_api();
    let options_py = gen_options_py(
        &api,
        "test_lib",
        "_rust",
        &DtoConfig::default(),
        &[],
        false,
        &[],
        &[],
        false,
    );
    assert!(!options_py.contains("import builtins"), "{options_py}");
}
