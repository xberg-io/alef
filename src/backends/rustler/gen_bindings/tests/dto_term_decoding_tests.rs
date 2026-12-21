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
        content.contains("primary: match alef_term_map_field(term, \"primary\")? {\n                Some(value) if alef_default_marker.eq(&value) => alef_core_defaults.primary,\n                Some(value) => InnerConfig::from_term(value)?,"),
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

/// The private sentinel marks a struct field whose Elixir `defstruct` default cannot be spelled
/// and must fall back to the core `Default`. An absent key and that sentinel select the core
/// default; an explicit `nil` on an option field must decode to `None`, and a legitimate enum
/// variant `:default` must decode as a value rather than being mistaken for a marker.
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

fn enum_default_core_config_api_surface() -> ApiSurface {
    let mut api = optional_core_default_api_surface();
    api.enums.push(crate::core::ir::EnumDef {
        name: "Mode".to_string(),
        rust_path: "my_lib::Mode".to_string(),
        original_rust_path: "my_lib::Mode".to_string(),
        variants: vec![
            crate::core::ir::EnumVariant {
                name: "Default".to_string(),
                ..Default::default()
            },
            crate::core::ir::EnumVariant {
                name: "Fallback".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    let mut mode = field("mode", TypeRef::Named("Mode".to_string()));
    mode.typed_default = Some(DefaultValue::EnumVariant("Default".to_string()));
    let mut optional_mode = field(
        "optional_mode",
        TypeRef::Optional(Box::new(TypeRef::Named("Mode".to_string()))),
    );
    optional_mode.optional = true;
    api.types[0].fields.push(mode);
    api.types[0].fields.push(optional_mode);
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
fn carried_skipped_field_travels_through_hidden_term_key_and_is_stripped_from_json() {
    let mut api = optional_core_default_api_surface();
    let mut internal = field("internal", TypeRef::Optional(Box::new(TypeRef::String)));
    internal.optional = true;
    internal.binding_excluded = true;
    internal.binding_exclusion_reason = Some("alef(skip)".to_string());
    internal.carried_core_eligible = Some(true);
    internal.core_field_wrapper_modeled = true;
    api.types[0].fields.push(internal);

    let native = generated_native(&api);
    assert!(
        native.contains("alef_term_map_field(term, \"__alef_carried_state\")?")
            && native.contains("__alef_carried_internal: __alef_carried.0,")
            && native.contains("::rustler::atoms! {")
            && native.contains("atom_alef_carried_state = \"__alef_carried_state\""),
        "the from_term decoder must restore carried state from the hidden key:\n{native}"
    );

    let module = generated_public_file(&api, "config.ex");
    assert!(
        module.contains("|> Map.delete(:__alef_carried_state)"),
        "the Elixir Jason encoder must strip the hidden carry key:\n{module}"
    );
    assert!(
        !module.contains("defstruct")
            || !module
                .lines()
                .any(|line| line.trim_start().starts_with("defstruct") && line.contains("__alef_carried")),
        "carried storage must not become a public struct field:\n{module}"
    );
}

#[test]
fn generated_decoder_marks_only_core_defaulted_fields_and_preserves_explicit_nil() {
    let api = optional_core_default_api_surface();
    let content = generated_native(&api);

    assert!(
        content.contains("let alef_default_marker = rustler::Atom::from_str(term.get_env(), \"$alef_default\")"),
        "the decoder must intern the private marker atom only for marker fields:\n{content}"
    );
    assert!(
        !content.contains("if default_marker.eq(&value)"),
        "the shared map field helper must return present values untouched:\n{content}"
    );
    assert!(
        content.contains(
            "timeout_secs: match alef_term_map_field(term, \"timeout_secs\")? {\n                \
             Some(value) if rustler::types::atom::nil().eq(&value) => None,\n                \
             Some(value) if alef_default_marker.eq(&value) => alef_core_defaults.timeout_secs,\n                \
             Some(value) => value.decode::<Option<u64>>()"
        ),
        "an explicit `nil` on an option field must decode to `None` while the marker takes the core default:\n{content}"
    );
}

#[test]
fn core_defaulted_struct_fields_use_a_scoped_marker_that_the_decoder_maps_to_the_default() {
    let api = optional_core_default_api_surface();
    let module = generated_public_file(&api, "config.ex");

    assert!(
        module.contains("timeout_secs: :\"$alef_default\"") && module.contains("maybe_name: :\"$alef_default\""),
        "struct defaults for unrenderable/core-defaulted fields must use the private marker:\n{module}"
    );
    assert!(
        !module.contains("timeout_secs: nil") && !module.contains("maybe_name: nil"),
        "an option field's struct default must not be a literal `nil`:\n{module}"
    );
    let reject_line = module
        .lines()
        .find(|line| line.contains("Enum.reject"))
        .expect("Jason encoder must reject absent values");
    assert!(
        reject_line.contains("k in [:timeout_secs, :maybe_name]") && reject_line.contains("v == :\"$alef_default\""),
        "the Jason encoder must drop only marker fields carrying the private marker:\n{module}"
    );
    assert!(
        !reject_line.contains("v == nil"),
        "an explicit nil is a real None and must stay as a null-valued key:\n{module}"
    );
    assert!(
        !reject_line.contains("v == :default"),
        "the Jason encoder must never drop a legitimate `:default` value:\n{module}"
    );
}

#[test]
fn struct_typespec_declares_the_default_marker_for_marker_fields() {
    let api = optional_core_default_api_surface();
    let module = generated_public_file(&api, "config.ex");

    assert!(
        module.contains("timeout_secs: non_neg_integer() | nil | :\"$alef_default\","),
        "an optional marker field's typespec must include the marker atom:\n{module}"
    );
    assert!(
        module.contains("maybe_name: String.t() | nil | :\"$alef_default\""),
        "a String marker field's typespec must include the marker atom:\n{module}"
    );
    assert!(
        module.contains("selects the core Rust default") && module.contains("`timeout_secs`, `maybe_name`"),
        "the struct typedoc must explain the marker and name the marker fields:\n{module}"
    );
}

#[test]
fn struct_typespec_leaves_non_marker_optional_fields_unchanged() {
    let mut api = test_api();
    api.types.push(TypeDef {
        name: "Plain".to_string(),
        rust_path: "my_lib::Plain".to_string(),
        original_rust_path: "my_lib::Plain".to_string(),
        has_default: false,
        has_serde: true,
        fields: vec![
            field(
                "optional_count",
                TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
            ),
            field("label", TypeRef::String),
        ],
        ..Default::default()
    });
    let module = generated_public_file(&api, "plain.ex");

    assert!(
        module.contains("optional_count: non_neg_integer() | nil,"),
        "a struct without a core default must keep the plain optional field typespec:\n{module}"
    );
    assert!(
        module.contains("label: String.t() | nil"),
        "a plain String field must keep its existing typespec:\n{module}"
    );
    assert!(
        !module.contains("$alef_default"),
        "no marker may appear when the struct has no core default:\n{module}"
    );
}

fn nested_derived_default_api_surface() -> ApiSurface {
    let mut api = test_api();
    let derived_option = |name: &str, ty: TypeRef| {
        let mut field = field(name, ty);
        field.optional = true;
        field.typed_default = Some(DefaultValue::Empty);
        field
    };
    let mut model = field("model", TypeRef::String);
    model.typed_default = Some(DefaultValue::Empty);
    api.types.push(TypeDef {
        name: "LlmConfig".to_string(),
        rust_path: "my_lib::LlmConfig".to_string(),
        original_rust_path: "my_lib::LlmConfig".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![
            model,
            derived_option("api_key", TypeRef::Optional(Box::new(TypeRef::String))),
            derived_option(
                "timeout_secs",
                TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
            ),
        ],
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "CaptioningConfig".to_string(),
        rust_path: "my_lib::CaptioningConfig".to_string(),
        original_rust_path: "my_lib::CaptioningConfig".to_string(),
        has_default: false,
        has_serde: true,
        fields: vec![
            field("llm", TypeRef::Named("LlmConfig".to_string())),
            derived_option("prompt", TypeRef::Optional(Box::new(TypeRef::String))),
        ],
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "Config".to_string(),
        rust_path: "my_lib::Config".to_string(),
        original_rust_path: "my_lib::Config".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![
            derived_option(
                "captioning",
                TypeRef::Optional(Box::new(TypeRef::Named("CaptioningConfig".to_string()))),
            ),
            field("name", TypeRef::String),
        ],
        ..Default::default()
    });
    api.functions.push(FunctionDef {
        name: "config_needs_images".to_string(),
        rust_path: "my_lib::config_needs_images".to_string(),
        original_rust_path: "my_lib::config_needs_images".to_string(),
        params: vec![ParamDef {
            name: "config".to_string(),
            ty: TypeRef::Named("Config".to_string()),
            ..Default::default()
        }],
        return_type: TypeRef::Primitive(PrimitiveType::Bool),
        is_async: false,
        error_type: None,
        ..Default::default()
    });
    api
}

#[test]
fn derived_default_option_fields_keep_nil_and_defaulted_types_decode_markers_through_rustler() {
    let api = nested_derived_default_api_surface();
    let llm_module = generated_public_file(&api, "llm_config.ex");
    assert!(
        llm_module.contains("model: :\"$alef_default\"")
            && llm_module.contains("api_key: nil")
            && llm_module.contains("timeout_secs: nil"),
        "derived-Default option fields must keep nil; only non-None defaults need the marker:\n{llm_module}"
    );
    assert!(
        !llm_module.contains("api_key: :\"$alef_default\"") && !llm_module.contains("timeout_secs: :\"$alef_default\""),
        "option fields whose core default is known None must not carry markers:\n{llm_module}"
    );

    let native = generated_native(&api);
    assert!(
        native.contains("impl ::rustler::Encoder for LlmConfig")
            && native.contains(
                "impl<'__rustler_decode_lifetime> ::rustler::Decoder<'__rustler_decode_lifetime> for LlmConfig"
            )
            && native.contains("Self::from_term(term).map_err(|error| ::rustler::Error::Term(Box::new(error)))"),
        "defaulted types need a marker-aware Decoder so nested and by-value decode handles $alef_default:\n{native}"
    );
    assert!(
        !native
            .lines()
            .any(|line| line.contains("#[derive(") && line.contains("rustler::NifMap")),
        "a defaulted type with the custom Decoder must not also derive NifMap:\n{native}"
    );
    assert!(
        native.contains("impl std::fmt::Debug for LlmConfig") || native.contains("Debug, Clone"),
        "the manual codec must keep normal struct derives:\n{native}"
    );
    assert!(
        native.contains("impl<'__rustler_decode_lifetime> ::rustler::Decoder<'__rustler_decode_lifetime> for Config"),
        "a by-value defaulted value must decode through its marker-aware Decoder:\n{native}"
    );
    syn::parse_file(&native).expect("generated Rustler native module must parse");
}

#[test]
fn generated_struct_and_jason_encoder_keep_legitimate_enum_default_values() {
    let api = enum_default_core_config_api_surface();
    let module = generated_public_file(&api, "config.ex");

    assert!(
        module.contains("mode: :default"),
        "a required enum field whose default is the `Default` variant keeps the real `:default` atom:\n{module}"
    );
    assert!(
        module.contains("optional_mode: :\"$alef_default\""),
        "an optional enum field's unrenderable default uses the private sentinel, not a legitimate atom:\n{module}"
    );
    let reject_line = module
        .lines()
        .find(|line| line.contains("Enum.reject"))
        .expect("Jason encoder must reject absent values");
    assert!(
        reject_line.contains("k in [:timeout_secs, :maybe_name, :optional_mode]"),
        "only fields whose defstruct emitted the marker may be rejected by key:\n{module}"
    );
    assert!(
        !reject_line.contains(":mode"),
        "the legitimate enum field key must not be marker-scoped:\n{module}"
    );
    assert!(
        !reject_line.contains("v == nil"),
        "an explicit nil is a real None and must stay as a null-valued key:\n{module}"
    );
    assert!(
        !reject_line.contains("v == :default"),
        "a legitimate enum field valued `:default` must survive JSON encoding:\n{module}"
    );
}

#[test]
fn generated_jason_encoder_rejects_only_marker_sentinels_and_keeps_explicit_nil() {
    let mut api = optional_core_default_api_surface();
    let mut required_count = field("required_count", TypeRef::Primitive(PrimitiveType::U64));
    required_count.typed_default = Some(DefaultValue::IntLiteral(7));
    api.types[0].fields.push(required_count);
    let module = generated_public_file(&api, "config.ex");

    let reject_line = module
        .lines()
        .find(|line| line.contains("Enum.reject"))
        .expect("Jason encoder must reject marker sentinels");
    assert_eq!(
        reject_line.trim(),
        "|> Enum.reject(fn {k, v} -> k in [:timeout_secs, :maybe_name] and v == :\"$alef_default\" end)",
        "the encoder must reject only the sentinel on marker keys:\n{module}"
    );
    assert!(
        !module.contains("v == nil"),
        "an explicit nil on any field must stay in the encoded map as null:\n{module}"
    );
    assert!(
        !reject_line.contains(":required_count"),
        "a non-marker required field must not be dropped by the encoder:\n{module}"
    );
}

#[test]
fn generated_term_decoder_behaves_for_markers_enum_defaults_nil_and_absent_keys() {
    use crate::backends::rustler::gen_bindings::helpers::elixir_default_marker_field_names;
    use crate::backends::rustler::gen_bindings::native::ALEF_TERM_MAP_FIELD_HELPER;
    use ahash::AHashSet;
    use std::collections::{HashMap, HashSet};

    fn term_type(ty: &TypeRef) -> String {
        match ty {
            TypeRef::Primitive(PrimitiveType::U64) => "u64".to_string(),
            TypeRef::String => "String".to_string(),
            TypeRef::Optional(inner) => format!("Option<{}>", term_type(inner)),
            TypeRef::Named(name) => name.clone(),
            _ => "()".to_string(),
        }
    }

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
    let mut mode = field("mode", TypeRef::Named("Mode".to_string()));
    mode.typed_default = Some(DefaultValue::EnumVariant("Default".to_string()));
    let required_count = field("required_count", TypeRef::Primitive(PrimitiveType::U64));
    let mut nested = field(
        "nested",
        TypeRef::Optional(Box::new(TypeRef::Named("Inner".to_string()))),
    );
    nested.optional = true;

    let config_typ = TypeDef {
        name: "Config".to_string(),
        rust_path: "my_lib::Config".to_string(),
        original_rust_path: "my_lib::Config".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![timeout, maybe_name, mode, required_count, nested],
        ..Default::default()
    };
    let marker_fields = elixir_default_marker_field_names(&config_typ, "MyLib", &HashMap::new(), &AHashSet::new());
    assert_eq!(
        marker_fields,
        AHashSet::from_iter([
            "timeout_secs".to_string(),
            "maybe_name".to_string(),
            "nested".to_string(),
        ]),
        "the marker set must include only fields whose defstruct default is the sentinel"
    );
    let decoder = crate::codegen::config_gen::gen_rustler_term_decoder_with_markers(
        &config_typ,
        &term_type,
        &HashSet::new(),
        &AHashSet::from_iter(["Config".to_string(), "Inner".to_string()]),
        Some("core_cfg::Config"),
        &marker_fields,
        &AHashSet::new(),
    );

    let mut lib_rs = String::new();
    lib_rs.push_str(
        r#"#![allow(dead_code, unused_imports, unused_variables)]

mod rustler {
    #[derive(Clone, Copy)]
    pub struct Env;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Value {
        Atom(String),
        U64(u64),
        Text(String),
        Map(Vec<(String, Value)>),
    }

    #[derive(Clone, Copy)]
    pub struct Term<'a> {
        env: Env,
        pub value: &'a Value,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TermType {
        Map,
        Other,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Error;

    pub trait MapKey {
        fn key(self) -> String;
    }

    impl MapKey for Atom {
        fn key(self) -> String {
            self.name
        }
    }

    impl MapKey for &str {
        fn key(self) -> String {
            self.to_string()
        }
    }

    impl<'a> Term<'a> {
        pub fn new(env: Env, value: &'a Value) -> Self {
            Self { env, value }
        }

        pub fn get_env(&self) -> Env {
            self.env
        }

        pub fn get_type(&self) -> TermType {
            match self.value {
                Value::Map(_) => TermType::Map,
                _ => TermType::Other,
            }
        }

        pub fn map_get<K: MapKey>(&self, key: K) -> Result<Term<'a>, ()> {
            let key = key.key();
            match self.value {
                Value::Map(entries) => entries
                    .iter()
                    .find(|entry| entry.0.as_str() == key.as_str())
                    .map(|(_, value)| Term { env: self.env, value })
                    .ok_or(()),
                _ => Err(()),
            }
        }

        pub fn decode<T: Decoder<'a>>(self) -> Result<T, Error> {
            T::decode(self)
        }
    }

    pub trait Decoder<'a>: Sized {
        fn decode(term: Term<'a>) -> Result<Self, Error>;
    }

    pub mod types {
        pub mod atom {
            use super::super::{Env, Term, Value};

            #[derive(Debug, Clone)]
            pub struct Atom {
                pub(crate) name: String,
            }

            impl Atom {
                pub fn from_str(_env: Env, name: &str) -> Result<Self, String> {
                    Ok(Self {
                        name: name.to_string(),
                    })
                }

                pub fn eq(&self, value: &Term<'_>) -> bool {
                    match value.value {
                        Value::Atom(name) => name.as_str() == self.name.as_str(),
                        _ => false,
                    }
                }
            }

            pub fn nil() -> Atom {
                Atom {
                    name: "nil".to_string(),
                }
            }
        }
    }

    pub use types::atom::Atom;
}

"#,
    );
    lib_rs.push_str(ALEF_TERM_MAP_FIELD_HELPER);
    lib_rs.push_str(
        r#"

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Default,
    Fallback,
}

impl<'a> rustler::Decoder<'a> for u64 {
    fn decode(term: rustler::Term<'a>) -> Result<Self, rustler::Error> {
        match term.value {
            rustler::Value::U64(value) => Ok(*value),
            _ => Err(rustler::Error),
        }
    }
}

impl<'a> rustler::Decoder<'a> for String {
    fn decode(term: rustler::Term<'a>) -> Result<Self, rustler::Error> {
        match term.value {
            rustler::Value::Text(value) => Ok(value.clone()),
            _ => Err(rustler::Error),
        }
    }
}

impl<'a, T: rustler::Decoder<'a>> rustler::Decoder<'a> for Option<T> {
    fn decode(term: rustler::Term<'a>) -> Result<Self, rustler::Error> {
        match term.value {
            rustler::Value::Atom(name) if name.as_str() == "nil" => Ok(None),
            _ => T::decode(term).map(Some),
        }
    }
}

impl<'a> rustler::Decoder<'a> for Mode {
    fn decode(term: rustler::Term<'a>) -> Result<Self, rustler::Error> {
        match term.value {
            rustler::Value::Atom(name) if name.as_str() == "default" => Ok(Mode::Default),
            rustler::Value::Atom(name) if name.as_str() == "fallback" => Ok(Mode::Fallback),
            _ => Err(rustler::Error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inner {
    pub value: u64,
}

impl Inner {
    pub fn from_term(term: rustler::Term<'_>) -> Result<Self, String> {
        match term.get_type() {
            rustler::TermType::Map => Ok(Self { value: 1 }),
            _ => Err("Inner: expected a map".to_string()),
        }
    }
}

mod core_cfg {
    use super::{Inner, Mode};

    pub struct Config {
        pub timeout_secs: Option<u64>,
        pub maybe_name: Option<String>,
        pub mode: Mode,
        pub required_count: u64,
        pub nested: Option<Inner>,
    }

    impl Default for Config {
        fn default() -> Self {
            Self {
                timeout_secs: Some(99),
                maybe_name: Some("core".to_string()),
                mode: Mode::Fallback,
                required_count: 7,
                nested: Some(Inner { value: 5 }),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub timeout_secs: Option<u64>,
    pub maybe_name: Option<String>,
    pub mode: Mode,
    pub required_count: u64,
    pub nested: Option<Inner>,
}

impl From<core_cfg::Config> for Config {
    fn from(value: core_cfg::Config) -> Self {
        Self {
            timeout_secs: value.timeout_secs,
            maybe_name: value.maybe_name,
            mode: value.mode,
            required_count: value.required_count,
            nested: value.nested,
        }
    }
}

impl Config {
"#,
    );
    lib_rs.push_str(&decoder);
    lib_rs.push_str(
        r#"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(entries: Vec<(&str, rustler::Value)>) -> Result<Config, String> {
        let map = rustler::Value::Map(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        );
        let env = rustler::Env;
        Config::from_term(rustler::Term::new(env, &map))
    }

    #[test]
    fn legitimate_enum_default_decodes_as_the_variant() {
        let config = decode(vec![("mode", rustler::Value::Atom("default".to_string()))])
            .expect("a legitimate :default enum value must decode");
        assert_eq!(
            config.mode,
            Mode::Default,
            "a present :default enum value must decode as Mode::Default, not the core default Mode::Fallback"
        );
    }

    #[test]
    fn sentinel_maps_to_core_default_only_on_marker_fields() {
        let config = decode(vec![
            ("timeout_secs", rustler::Value::Atom("$alef_default".to_string())),
            ("maybe_name", rustler::Value::Atom("$alef_default".to_string())),
            ("nested", rustler::Value::Atom("$alef_default".to_string())),
        ])
        .expect("marker values on marker fields must decode");
        assert_eq!(config.timeout_secs, Some(99));
        assert_eq!(config.maybe_name, Some("core".to_string()));
        assert_eq!(config.nested, Some(Inner { value: 5 }));

        let mode_error = decode(vec![(
            "mode",
            rustler::Value::Atom("$alef_default".to_string()),
        )])
        .expect_err("a non-marker field must reject the sentinel");
        assert!(mode_error.contains("mode"), "{mode_error}");

        let count_error = decode(vec![(
            "required_count",
            rustler::Value::Atom("$alef_default".to_string()),
        )])
        .expect_err("a required non-marker field must reject the sentinel");
        assert!(count_error.contains("required_count"), "{count_error}");
    }

    #[test]
    fn required_field_default_atom_is_rejected_unless_it_is_a_marker_field() {
        let error = decode(vec![(
            "required_count",
            rustler::Value::Atom("default".to_string()),
        )])
        .expect_err("a required field must not treat :default as an absent marker");
        assert!(error.contains("required_count"), "{error}");
    }

    #[test]
    fn explicit_nil_on_option_fields_decodes_to_none_including_nested_dtos() {
        let nil = || rustler::Value::Atom("nil".to_string());
        let config = decode(vec![
            ("timeout_secs", nil()),
            ("maybe_name", nil()),
            ("nested", nil()),
        ])
        .expect("explicit nil on option fields must decode");
        assert_eq!(config.timeout_secs, None);
        assert_eq!(config.maybe_name, None);
        assert_eq!(config.nested, None);
    }

    #[test]
    fn absent_keys_take_core_defaults() {
        let config = decode(Vec::new()).expect("an empty map must decode from core defaults");
        assert_eq!(config.timeout_secs, Some(99));
        assert_eq!(config.maybe_name, Some("core".to_string()));
        assert_eq!(config.mode, Mode::Fallback);
        assert_eq!(config.required_count, 7);
        assert_eq!(config.nested, Some(Inner { value: 5 }));
    }

    #[test]
    fn present_values_still_decode() {
        let config = decode(vec![
            ("timeout_secs", rustler::Value::U64(5)),
            ("maybe_name", rustler::Value::Text("custom".to_string())),
        ])
        .expect("present values must decode");
        assert_eq!(config.timeout_secs, Some(5));
        assert_eq!(config.maybe_name, Some("custom".to_string()));
    }
}
"#,
    );

    let dir = tempfile::tempdir().expect("tempdir must succeed");
    std::fs::create_dir_all(dir.path().join("src")).expect("src dir");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "alef_term_decoder_fixture"
version = "0.1.0"
edition = "2024"
"#,
    )
    .expect("Cargo.toml");
    std::fs::write(dir.path().join("src/lib.rs"), lib_rs).expect("src/lib.rs");

    let output = std::process::Command::new("cargo")
        .args(["test", "--offline", "--quiet"])
        .current_dir(dir.path())
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("cargo test must run");
    assert!(
        output.status.success(),
        "generated term decoder behavior fixture failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn unit_enum_wire_names_are_emitted_as_escaped_rust_literals() {
    let mut api = test_api();
    api.enums.push(crate::core::ir::EnumDef {
        name: "Brace".to_string(),
        rust_path: "my_lib::Brace".to_string(),
        original_rust_path: "my_lib::Brace".to_string(),
        has_serde: true,
        variants: vec![crate::core::ir::EnumVariant {
            name: "Open".to_string(),
            serde_rename: Some("{\"\\".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    });

    let content: String = RustlerBackend
        .generate_bindings(&api, &test_config())
        .expect("generate bindings")
        .into_iter()
        .map(|file| file.content)
        .collect();

    assert!(content.contains(r#""{\"\\" => Ok(Self::Open),"#), "{content}");
    assert!(
        content.contains(r#"expected one of: {}", "{\"\\"))"#),
        "the accepted names must be an argument, not part of the format string:\n{content}"
    );
}
