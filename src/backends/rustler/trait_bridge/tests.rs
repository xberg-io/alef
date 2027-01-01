use crate::core::config::{BridgeBinding, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, ParamDef, TypeRef};

#[test]
fn visitor_bridge_uses_configured_context_and_result_metadata() {
    let (api, trait_type, bridge) = crate::codegen::visitor_context::test_support::neutral_visitor_fixture();
    let output = crate::backends::rustler::trait_bridge::gen_trait_bridge(
        &trait_type,
        &bridge,
        "sample_core",
        "SampleError",
        "SampleError::Message { message: {msg} }",
        &api,
    )
    .expect("visitor bridge should generate");

    crate::codegen::visitor_context::test_support::assert_neutral_visitor_output(&output.code);
    assert!(output.code.contains("\"display_name\""));
}

/// `let mut pairs = Vec::new();` followed by a statically known run of `pairs.push(...)` is
/// `clippy::vec_init_then_push`, which a consumer building the generated rustler crate under
/// `-D warnings` rejects. The context pairs must be a `vec![]` literal instead. ~keep
#[test]
fn visitor_context_helper_builds_pairs_as_a_vec_literal_not_init_then_push() {
    let (api, trait_type, bridge) = crate::codegen::visitor_context::test_support::neutral_visitor_fixture();
    let output = crate::backends::rustler::trait_bridge::gen_trait_bridge(
        &trait_type,
        &bridge,
        "sample_core",
        "SampleError",
        "SampleError::Message { message: {msg} }",
        &api,
    )
    .expect("visitor bridge should generate");

    assert!(
        output
            .code
            .contains("let pairs: Vec<(rustler::Term<'a>, rustler::Term<'a>)> = vec!["),
        "context pairs must be built as a vec! literal:\n{}",
        output.code
    );
    assert!(
        output.code.contains(
            r#"        (rustler::types::atom::Atom::from_str(env, "display_name").map_or_else(|_| rustler::Encoder::encode("display_name", env), |atom| atom.to_term(env)), ctx.display_name.encode(env)),"#
        ),
        "each context field must render as a vec! element:\n{}",
        output.code
    );
    assert!(
        !output.code.contains("pairs.push("),
        "context pairs must not be built by push:\n{}",
        output.code
    );
    assert!(
        !output.code.contains("let mut pairs"),
        "context pairs must not need a mutable binding:\n{}",
        output.code
    );
}

fn render_visitor_api() -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        crate_name: "sample".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: vec![],
        unresolved_modules: Vec::new(),
    }
}

fn render_visitor_function() -> FunctionDef {
    FunctionDef {
        name: "render".to_string(),
        rust_path: "sample::render".to_string(),
        original_rust_path: String::new(),
        params: vec![
            ParamDef {
                name: "html".to_string(),
                ty: TypeRef::String,
                is_ref: true,
                ..ParamDef::default()
            },
            ParamDef {
                name: "options".to_string(),
                ty: TypeRef::Named("RenderOptions".to_string()),
                ..ParamDef::default()
            },
        ],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        error_type: Some("RenderError".to_string()),
        doc: String::new(),
        cfg: None,
        sanitized: false,
        return_sanitized: false,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

fn render_visitor_bridge_config() -> TraitBridgeConfig {
    TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "RenderVisitor".to_string(),
        super_trait: None,
        registry_getter: None,
        register_fn: None,
        unregister_fn: None,
        clear_fn: None,
        type_alias: Some("RenderVisitorHandle".to_string()),
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec![],
        ffi_skip_methods: vec![],
        bind_via: BridgeBinding::OptionsField,
        options_type: Some("RenderOptions".to_string()),
        options_field: Some("renderer".to_string()),
        context_type: None,
        result_type: None,
    }
}

#[test]
fn options_field_bridge_renders_visitor_setup_template() {
    let api = render_visitor_api();
    let func = render_visitor_function();
    let field = FieldDef {
        name: "renderer".to_string(),
        ty: TypeRef::Named("RenderVisitorHandle".to_string()),
        ..FieldDef::default()
    };
    let bridge = render_visitor_bridge_config();
    let bridge_match = crate::codegen::generators::trait_bridge::BridgeFieldMatch {
        param_index: 1,
        param_name: "options".to_string(),
        options_type: "RenderOptions".to_string(),
        param_is_optional: false,
        field_name: "renderer".to_string(),
        field: &field,
        bridge: &bridge,
    };
    let code = crate::backends::rustler::trait_bridge::gen_bridge_field_function(
        &api,
        &func,
        &bridge_match,
        &bridge,
        &crate::backends::rustler::type_map::RustlerMapper,
        &ahash::AHashSet::new(),
        &ahash::AHashSet::new(),
        "sample",
    );

    let expected_options_setup = concat!(
        "let mut options_core: sample::options::RenderOptions = options.map(|s| ",
        "serde_json::from_str::<sample::options::RenderOptions>(&s).unwrap_or_default())",
        ".unwrap_or_default();"
    );
    assert!(code.contains(expected_options_setup));
    assert!(code.contains("let bridge = ElixirRenderVisitorBridge::new(env, pid, visitor_term);"));
    assert!(code.contains(
            "options_core.renderer = Some(std::sync::Arc::new(std::sync::Mutex::new(bridge)) as sample::RenderVisitorHandle);"
        ));
}

/// Bytes used to reach the catch-all `format!("{:?}", name)` arm, so the Elixir host received
/// `"[137, 80, ...]"` text instead of a binary, and paths arrived with surrounding quotes. Both
/// must encode as the native Elixir types the host can use. ~keep
#[test]
fn bytes_and_path_callback_args_encode_as_binary_and_string() {
    let (api, mut trait_type, bridge) = crate::codegen::visitor_context::test_support::neutral_visitor_fixture();
    trait_type.methods[0].params.push(ParamDef {
        name: "image_bytes".to_string(),
        ty: TypeRef::Bytes,
        is_ref: true,
        ..ParamDef::default()
    });
    trait_type.methods[0].params.push(ParamDef {
        name: "source_path".to_string(),
        ty: TypeRef::Path,
        is_ref: true,
        ..ParamDef::default()
    });

    let output = crate::backends::rustler::trait_bridge::gen_trait_bridge(
        &trait_type,
        &bridge,
        "sample_core",
        "SampleError",
        "SampleError::Message { message: {msg} }",
        &api,
    )
    .expect("visitor bridge should generate");

    assert!(
        output.code.contains(
            "rustler::Binary::from_owned(rustler::OwnedBinary::from_slice(&image_bytes_arg), env).encode(env)"
        ),
        "bytes must encode as a native binary, got:\n{}",
        output.code
    );
    assert!(
        output.code.contains("= source_path.to_string_lossy().into_owned()"),
        "a path must materialise as a plain string, got:\n{}",
        output.code
    );
    assert!(
        !output.code.contains("format!(\"{:?}\", image_bytes)"),
        "bytes must not fall through to the Debug arm, got:\n{}",
        output.code
    );
    assert!(
        !output.code.contains("map_put(\"image_bytes\".encode(env), )"),
        "every native arg needs an encode expression, got:\n{}",
        output.code
    );
}
