//! alef#1048: a `has_default` DTO parameter (xberg's `ExtractInput`) used to cross the Elixir
//! NIF boundary as a JSON string: the facade ran `Jason.encode!` (turning every `bytes` field into
//! a decimal integer array) and the NIF decoded with `serde_json::from_str`. The binding's mirror
//! struct already has the byte-aware `AlefBytes` field type, so the parameter must arrive as a
//! native term and be decoded from that struct instead, with only a `nil` argument falling back to
//! `Default::default()`. A top-level `Vec<DTO>` (the batch entry point) takes the same path,
//! decoding element-wise instead of encoding the whole list. Plain `Vec<u8>` fields stay numeric
//! lists: only `TypeRef::Bytes` is a byte payload.

use super::{RustlerBackend, test_api, test_config};
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, DefaultValue, FieldDef, FunctionDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn extract_input_api_surface() -> ApiSurface {
    let mut api = test_api();
    api.types.push(TypeDef {
        name: "ExtractInput".to_string(),
        rust_path: "my_lib::ExtractInput".to_string(),
        original_rust_path: "my_lib::ExtractInput".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![
            field("bytes", TypeRef::Bytes),
            field("optional_bytes", TypeRef::Optional(Box::new(TypeRef::Bytes))),
            field(
                "plain_data",
                TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U8))),
            ),
            field("mime_type", TypeRef::Optional(Box::new(TypeRef::String))),
            field("label", TypeRef::String),
        ],
        ..Default::default()
    });
    api.functions.push(FunctionDef {
        name: "extract".to_string(),
        rust_path: "my_lib::extract".to_string(),
        original_rust_path: "my_lib::extract".to_string(),
        params: vec![ParamDef {
            name: "input".to_string(),
            ty: TypeRef::Named("ExtractInput".to_string()),
            ..Default::default()
        }],
        return_type: TypeRef::Unit,
        is_async: false,
        error_type: Some("MyError".to_string()),
        ..Default::default()
    });
    api
}

/// The batch shape issue #1048 calls out: `xberg_extract_batch(inputs: Vec<ExtractInput>)`. A
/// top-level `Vec<has_default DTO>` parameter still took the JSON string fallback after the
/// single-DTO path moved to a native term, so every element's bytes crossed as decimal integers.
fn extract_batch_api_surface() -> ApiSurface {
    let mut api = extract_input_api_surface();
    for (name, is_async) in [("extract_batch", false), ("extract_batch_async", true)] {
        api.functions.push(FunctionDef {
            name: name.to_string(),
            rust_path: format!("my_lib::{name}"),
            original_rust_path: format!("my_lib::{name}"),
            params: vec![ParamDef {
                name: "inputs".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("ExtractInput".to_string()))),
                ..Default::default()
            }],
            return_type: TypeRef::Unit,
            is_async,
            error_type: Some("MyError".to_string()),
            ..Default::default()
        });
    }
    api
}

fn nested_config_api_surface() -> ApiSurface {
    let mut api = test_api();
    api.types.push(TypeDef {
        name: "InnerConfig".to_string(),
        rust_path: "my_lib::InnerConfig".to_string(),
        original_rust_path: "my_lib::InnerConfig".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![field("mode", TypeRef::String), field("bytes", TypeRef::Bytes)],
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "OuterConfig".to_string(),
        rust_path: "my_lib::OuterConfig".to_string(),
        original_rust_path: "my_lib::OuterConfig".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![
            field("primary", TypeRef::Named("InnerConfig".to_string())),
            field(
                "maybe",
                TypeRef::Optional(Box::new(TypeRef::Named("InnerConfig".to_string()))),
            ),
            field(
                "many",
                TypeRef::Vec(Box::new(TypeRef::Named("InnerConfig".to_string()))),
            ),
        ],
        ..Default::default()
    });
    api.functions.push(FunctionDef {
        name: "configure".to_string(),
        rust_path: "my_lib::configure".to_string(),
        original_rust_path: "my_lib::configure".to_string(),
        params: vec![ParamDef {
            name: "config".to_string(),
            ty: TypeRef::Named("OuterConfig".to_string()),
            ..Default::default()
        }],
        return_type: TypeRef::Unit,
        is_async: false,
        error_type: Some("MyError".to_string()),
        ..Default::default()
    });
    api
}

fn generated_native(api: &ApiSurface) -> String {
    RustlerBackend
        .generate_bindings(api, &test_config())
        .expect("native binding generation must succeed")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("expected native lib.rs")
        .content
}

fn generated_public(api: &ApiSurface) -> String {
    RustlerBackend
        .generate_public_api(api, &test_config())
        .expect("public API generation must succeed")
        .into_iter()
        .find(|file| file.path.ends_with("my_lib.ex"))
        .expect("expected my_lib.ex wrapper")
        .content
}

#[test]
fn default_typed_dto_nif_param_is_a_term_not_a_json_string() {
    let content = generated_native(&extract_input_api_surface());

    assert!(
        content.contains("pub fn extract(input: rustler::Term) -> Result<(), AlefNifError>"),
        "the has_default DTO parameter must arrive as an Erlang term, not `Option<String>`:\n{content}"
    );
    assert!(
        content.contains("ExtractInput::from_term(input)"),
        "the NIF body must decode the native struct via the generated `from_term`:\n{content}"
    );
    // The `extract_input_from_json` escape hatch legitimately parses JSON; the *parameter* path
    // must not.
    assert!(
        !content.contains("serde_json::from_str::<my_lib::ExtractInput>(&input)"),
        "the has_default DTO parameter must not be JSON-decoded:\n{content}"
    );
    assert!(
        !content.contains("serde_json::from_str::<Vec<my_lib::ExtractInput>>(&input)"),
        "the has_default DTO parameter must not be JSON-decoded:\n{content}"
    );
}

#[test]
fn term_decoder_uses_alef_bytes_for_bytes_and_keeps_plain_vec_numeric() {
    let content = generated_native(&extract_input_api_surface());

    assert!(
        content.contains("pub fn from_term(term: rustler::Term<'_>) -> Result<Self, String>"),
        "a per-type native term decoder must be generated:\n{content}"
    );
    assert!(
        content.contains("value.decode::<AlefBytes>()"),
        "a required `bytes` field must decode through the binary-aware `AlefBytes` decoder:\n{content}"
    );
    assert!(
        content.contains("value.decode::<Option<AlefBytes>>()"),
        "an optional `bytes` field must decode through the binary-aware `AlefBytes` decoder:\n{content}"
    );
    assert!(
        content.contains("value.decode::<Vec<u8>>()"),
        "a plain `Vec<u8>` field must stay a numeric sequence, not `AlefBytes`:\n{content}"
    );
    assert!(
        !content.contains("value.decode::<Vec<AlefBytes>>()"),
        "a plain `Vec<u8>` field must not become a byte payload:\n{content}"
    );
}

#[test]
fn nested_default_dtos_decode_through_their_own_from_term() {
    let content = generated_native(&nested_config_api_surface());

    assert!(
        content.contains("primary: match alef_term_map_field(term, \"primary\")? {\n                Some(value) => InnerConfig::from_term(value)?,"),
        "a required nested DTO must decode through its own `from_term`:\n{content}"
    );
    assert!(
        content.contains("Some(value) => Some(InnerConfig::from_term(value)?),"),
        "an optional nested DTO must decode through its own `from_term`:\n{content}"
    );
    assert!(
        content.contains(
            "value.decode::<rustler::ListIterator>().map_err(|_| \"many: expected a list of InnerConfig\".to_string())?.map(InnerConfig::from_term).collect::<Result<Vec<InnerConfig>, String>>()?"
        ),
        "a `Vec<Named>` DTO field must decode element-wise through `from_term`:\n{content}"
    );
}

#[test]
fn public_wrapper_passes_the_dto_through_without_jason_encoding() {
    let body = generated_public(&extract_input_api_surface());

    assert!(
        body.contains("MyLib.Native.extract(input)"),
        "the facade must hand the struct/map straight to the NIF:\n{body}"
    );
    assert!(
        !body.contains("Jason.encode!(input)"),
        "the facade must not JSON-encode the DTO parameter:\n{body}"
    );
}

/// A top-level `Vec<has_default DTO>` (the batch entry point) must cross as a list term decoded
/// element-wise through `from_term`, not as one `Jason.encode!`d JSON string. Each element's
/// `bytes` field then stays an Erlang binary instead of becoming a decimal integer array.
#[test]
fn default_typed_dto_batch_nif_param_is_a_term_list_not_json() {
    let api = extract_batch_api_surface();
    let content = generated_native(&api);

    assert!(
        content.contains("pub fn extract_batch(inputs: rustler::Term) -> Result<(), AlefNifError>"),
        "the `Vec<has_default DTO>` parameter must arrive as an Erlang term, not `Option<String>`:\n{content}"
    );
    assert!(
        content.contains("pub fn extract_batch_async(inputs: rustler::Term) -> Result<(), AlefNifError>"),
        "the async batch NIF must arrive as an Erlang term too:\n{content}"
    );
    assert!(
        content.contains("rustler::ListIterator")
            && content.contains("ExtractInput::from_term")
            && content.contains("collect::<Result<Vec<my_lib::ExtractInput>, String>>()"),
        "the batch NIF must decode each element through the generated `from_term`:\n{content}"
    );
    // `rustler::Error` implements `Debug`, not `Display`, so formatting the list-decode failure
    // with `{error}` does not compile in a consumer crate.
    assert!(
        content.contains("expected a list of ExtractInput: {error:?}"),
        "the list decode error must format `rustler::Error` with Debug:\n{content}"
    );
    assert!(
        !content.contains("expected a list of ExtractInput: {error}"),
        "`rustler::Error` has no Display impl:\n{content}"
    );
    assert!(
        content.contains("let inputs_core: Vec<my_lib::ExtractInput> = inputs_core_option.unwrap_or_default();"),
        "the decoded element list must bind to the core vector the call site consumes:\n{content}"
    );
    assert!(
        !content.contains("serde_json::from_str::<Vec<my_lib::ExtractInput>>"),
        "the batch NIF must not JSON-decode the element list:\n{content}"
    );
    syn::parse_file(&content).expect("the generated Rustler batch NIF source must parse as Rust");

    let body = generated_public(&api);
    assert!(
        body.contains("MyLib.Native.extract_batch(inputs)")
            && body.contains("MyLib.Native.extract_batch_async(inputs)"),
        "the facade must hand the list straight to the NIFs:\n{body}"
    );
    assert!(
        !body.contains("Jason.encode!(inputs)"),
        "the facade must not JSON-encode the batch list:\n{body}"
    );
}

/// An absent field must take the core type's `Default`, not the mirror struct's derived one:
/// core defaults such as `allow_local_file_inputs = true` differ from `bool::default()`, and a
/// nested config absent from the map used to become `Default::default()` of the mirror struct.
/// Both the `from_term` decoder and the `new(opts)` constructor must seed absent fields from the
/// core default converted through `From`.
#[test]
fn absent_fields_take_the_core_default_converted_through_from() {
    let content = generated_native(&nested_config_api_surface());

    for (ty, core) in [
        ("OuterConfig", "my_lib::OuterConfig"),
        ("InnerConfig", "my_lib::InnerConfig"),
    ] {
        assert_eq!(
            content
                .matches(&format!("let alef_core_defaults = Self::from({core}::default());"))
                .count(),
            2,
            "`new` and `from_term` of {ty} must each seed from the core default:\n{content}"
        );
    }
    assert!(
        !content.contains("None => Default::default()"),
        "no field may fall back to the mirror struct's derived default:\n{content}"
    );
    assert!(
        content.contains("None => alef_core_defaults.primary,"),
        "an absent nested config must take the core default's value:\n{content}"
    );
    assert!(
        content.contains("None => alef_core_defaults.mode,"),
        "an absent scalar must take the core default's value:\n{content}"
    );
}

/// A JSON binary remains an accepted shape for a term-decoded DTO parameter: generated e2e
/// call configs declare `json_object`, and callers that predate the native-term contract
/// serialize the request. The native map/`%Struct{}` path stays first for `bytes` fidelity.
#[test]
fn a_json_binary_still_deserializes_a_term_decoded_dto() {
    let content = generated_native(&extract_input_api_surface());
    assert!(
        content.contains("input.decode::<String>()"),
        "the decoder must probe for a JSON binary first:\n{content}"
    );
    assert!(
        content.contains("serde_json::from_str::<my_lib::ExtractInput>"),
        "a binary must parse with serde_json into the core type:\n{content}"
    );
    assert!(
        content.contains("ExtractInput::from_term(input)"),
        "a map must keep the native term path:\n{content}"
    );
}

/// `:default` is the struct marker for a core-defaulted field. An absent key and the marker
/// select the core default; an explicit `nil` on an option field must decode to `None`.
fn optional_core_default_api_surface() -> ApiSurface {
    let mut api = test_api();
    let mut timeout = field(
        "timeout_secs",
        TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
    );
    timeout.optional = true;
    timeout.typed_default = Some(DefaultValue::FunctionCall(
        "my_lib::Config::default_timeout".to_string(),
    ));
    let mut maybe_name = field("maybe_name", TypeRef::Optional(Box::new(TypeRef::String)));
    maybe_name.optional = true;
    api.types.push(TypeDef {
        name: "Config".to_string(),
        rust_path: "my_lib::Config".to_string(),
        original_rust_path: "my_lib::Config".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![timeout, maybe_name],
        ..Default::default()
    });
    api.functions.push(FunctionDef {
        name: "configure".to_string(),
        rust_path: "my_lib::configure".to_string(),
        original_rust_path: "my_lib::configure".to_string(),
        params: vec![ParamDef {
            name: "config".to_string(),
            ty: TypeRef::Named("Config".to_string()),
            ..Default::default()
        }],
        return_type: TypeRef::Unit,
        is_async: false,
        error_type: Some("MyError".to_string()),
        ..Default::default()
    });
    api
}

fn generated_public_file(api: &ApiSurface, suffix: &str) -> String {
    RustlerBackend
        .generate_public_api(api, &test_config())
        .expect("public API generation must succeed")
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with(suffix))
        .unwrap_or_else(|| panic!("expected generated `{suffix}`"))
        .content
}

#[test]
fn explicit_nil_on_an_option_field_decodes_to_none_while_absent_uses_core_default() {
    let api = optional_core_default_api_surface();
    let content = generated_native(&api);

    assert!(
        content.contains("let default_marker = rustler::Atom::from_str(term.get_env(), \"default\")")
            && content.contains("if default_marker.eq(&value)"),
        "only the `:default` marker, not `nil`, may mean 'not supplied':\n{content}"
    );
    assert!(
        !content.contains("if rustler::types::atom::nil().eq(&value) {\n        Ok(None)"),
        "the term helper must return a present `nil` as a value, not an absent field:\n{content}"
    );
    assert!(
        content.contains(
            "timeout_secs: match alef_term_map_field(term, \"timeout_secs\")? {\n                \
             Some(value) if rustler::types::atom::nil().eq(&value) => None,\n                \
             Some(value) => value.decode::<Option<u64>>()"
        ),
        "an explicit `nil` on an option field must decode to `None`, not the core default:\n{content}"
    );
    assert!(
        content.contains("None => alef_core_defaults.timeout_secs,"),
        "an absent key or the `:default` marker must still take the core default:\n{content}"
    );
}

#[test]
fn core_defaulted_struct_fields_use_a_marker_that_the_decoder_maps_to_the_default() {
    let api = optional_core_default_api_surface();
    let module = generated_public_file(&api, "config.ex");

    assert!(
        module.contains("timeout_secs: :default") && module.contains("maybe_name: :default"),
        "struct defaults for unrenderable/core-defaulted fields must be the marker, not `nil`:\n{module}"
    );
    assert!(
        !module.contains("timeout_secs: nil") && !module.contains("maybe_name: nil"),
        "an option field's struct default must not be a literal `nil`:\n{module}"
    );
    assert!(
        module.contains("v == nil or v == :default"),
        "the Jason encoder must drop the marker like it drops an absent nil:\n{module}"
    );
}
