use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{BridgeBinding, NewAlefConfig, TraitBridgeConfig};
use alef::core::ir::{
    ApiSurface, ErrorDef, FieldDef, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef,
};

fn resolved_wasm_config() -> alef::core::config::ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["wasm"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.wasm]
"#,
    )
    .expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn param(name: &str, ty: TypeRef, optional: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn trait_type() -> TypeDef {
    TypeDef {
        name: "Renderer".to_string(),
        rust_path: "test_lib::Renderer".to_string(),
        methods: vec![MethodDef {
            name: "render_text".to_string(),
            return_type: TypeRef::String,
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            error_type: Some("Error".to_string()),
            ..Default::default()
        }],
        is_trait: true,
        ..Default::default()
    }
}

fn handle_type() -> TypeDef {
    TypeDef {
        name: "RendererHandle".to_string(),
        rust_path: "test_lib::RendererHandle".to_string(),
        is_opaque: true,
        ..Default::default()
    }
}

fn palette_type() -> TypeDef {
    TypeDef {
        name: "Palette".to_string(),
        rust_path: "test_lib::Palette".to_string(),
        fields: vec![field("label", TypeRef::String, false)],
        is_clone: true,
        has_default: true,
        ..Default::default()
    }
}

fn options_type() -> TypeDef {
    TypeDef {
        name: "RenderOptions".to_string(),
        rust_path: "test_lib::RenderOptions".to_string(),
        fields: vec![
            field("renderer", TypeRef::Named("RendererHandle".to_string()), true),
            field("palette", TypeRef::Named("Palette".to_string()), false),
            field("fallback_palette", TypeRef::Named("Palette".to_string()), true),
            field(
                "alt_palette",
                TypeRef::Optional(Box::new(TypeRef::Named("Palette".to_string()))),
                false,
            ),
        ],
        is_clone: true,
        ..Default::default()
    }
}

fn render_function() -> FunctionDef {
    FunctionDef {
        name: "render_document".to_string(),
        rust_path: "test_lib::render_document".to_string(),
        params: vec![param("options", TypeRef::Named("RenderOptions".to_string()), true)],
        return_type: TypeRef::String,
        error_type: Some("ConversionError".to_string()),
        ..Default::default()
    }
}

fn conversion_error() -> ErrorDef {
    ErrorDef {
        exception_base: None,
        name: "ConversionError".to_string(),
        rust_path: "test_lib::ConversionError".to_string(),
        original_rust_path: String::new(),
        variants: vec![],
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

fn options_field_bridge() -> TraitBridgeConfig {
    TraitBridgeConfig {
        trait_name: "Renderer".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("test_lib::renderer_registry".to_string()),
        register_fn: Some("register_renderer".to_string()),
        type_alias: Some("RendererHandle".to_string()),
        param_name: Some("renderer".to_string()),
        bind_via: BridgeBinding::OptionsField,
        options_type: Some("RenderOptions".to_string()),
        options_field: Some("renderer".to_string()),
        ..Default::default()
    }
}

#[test]
fn options_field_bridge_injects_visitor_handle() {
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![trait_type(), handle_type(), palette_type(), options_type()],
        functions: vec![render_function()],
        errors: vec![conversion_error()],
        ..Default::default()
    };
    let mut config = resolved_wasm_config();
    config.replace_trait_bridges(vec![options_field_bridge()]);

    let files = WasmBackend
        .generate_bindings(&api, &config)
        .expect("options-field trait bridge generation should succeed");
    let content = &files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be generated")
        .content;

    assert!(
        content.contains(
            "pub fn render_document(options: Option<AlefOptionalWasmRenderOptions>, renderer: Option<wasm_bindgen::JsValue>)"
        ),
        "options-field bridge wrapper must append the JS visitor parameter;\n{content}"
    );
    assert!(
        content.contains("let renderer_handle: Option<test_lib::RendererHandle> = renderer.map(|v|"),
        "options-field bridge body must wrap the JS value in the configured handle;\n{content}"
    );
    assert!(
        content.contains("result.renderer = renderer_handle.clone();"),
        "options-field bridge body must inject the visitor handle into converted options;\n{content}"
    );
    assert!(
        content.contains(concat!(
            "test_lib::render_document(options_core).map(|val| val.into())",
            ".map_err(conversion_error_to_js_value)"
        )),
        "options-field bridge body must preserve typed core errors;\n{content}"
    );
    assert!(
        !content.contains("wasm_bindgen::JsError::new(&e.to_string())"),
        "options-field bridge body must not erase typed core errors;\n{content}"
    );
}

fn generated_error_mapping(error_type: &str, error: ErrorDef, exclude_error: bool) -> String {
    let mut function = render_function();
    function.error_type = Some(error_type.to_string());
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![trait_type(), handle_type(), palette_type(), options_type()],
        functions: vec![function],
        errors: vec![error],
        ..Default::default()
    };
    let mut config = resolved_wasm_config();
    if exclude_error {
        config
            .wasm
            .as_mut()
            .expect("wasm config")
            .exclude_types
            .push("ConversionError".to_string());
    }
    config.replace_trait_bridges(vec![options_field_bridge()]);

    WasmBackend
        .generate_bindings(&api, &config)
        .expect("options-field trait bridge generation should succeed")
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be generated")
        .content
}

#[test]
fn options_field_bridge_only_uses_a_converter_for_an_exact_visible_error() {
    let qualified = generated_error_mapping("test_lib::ConversionError", conversion_error(), false);
    assert!(
        qualified.contains(".map_err(conversion_error_to_js_value)"),
        "{qualified}"
    );

    let string_error = generated_error_mapping("String", conversion_error(), false);
    assert!(
        string_error.contains(".map_err(|e| wasm_bindgen::JsError::new(&e.to_string()).into())"),
        "a source error without an emitted converter must use the generic fallback:\n{string_error}"
    );
    assert!(!string_error.contains(".map_err(string_to_js_value)"), "{string_error}");

    let mut excluded = conversion_error();
    excluded.binding_excluded = true;
    let excluded_error = generated_error_mapping("ConversionError", excluded, false);
    assert!(
        excluded_error.contains(".map_err(|e| wasm_bindgen::JsError::new(&e.to_string()).into())"),
        "an excluded error has no emitted converter and must use the generic fallback:\n{excluded_error}"
    );
    assert!(
        !excluded_error.contains(".map_err(conversion_error_to_js_value)"),
        "{excluded_error}"
    );

    let config_excluded = generated_error_mapping("ConversionError", conversion_error(), true);
    assert!(
        config_excluded.contains(".map_err(|e| wasm_bindgen::JsError::new(&e.to_string()).into())"),
        "a config-excluded error has no emitted converter and must use the generic fallback:\n{config_excluded}"
    );
    assert!(
        !config_excluded.contains(".map_err(conversion_error_to_js_value)"),
        "{config_excluded}"
    );
}

fn generated_lib_rs() -> String {
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![trait_type(), handle_type(), palette_type(), options_type()],
        functions: vec![render_function()],
        errors: vec![conversion_error()],
        ..Default::default()
    };
    let mut config = resolved_wasm_config();
    config.replace_trait_bridges(vec![options_field_bridge()]);

    WasmBackend
        .generate_bindings(&api, &config)
        .expect("options-field trait bridge generation should succeed")
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be generated")
        .content
        .clone()
}

/// alef#470: the bridge wrapper used to blank the options struct's own bridge field
/// (`o.renderer = None;`) before converting, so assigning the property had no effect on the
/// call. The explicit argument still wins; the field is now the fallback rather than discarded.
/// Blanking it was also a latent `E0609` whenever the field's type has no generated wasm
/// representation and `gen_struct` therefore drops it from the binding struct entirely. ~keep
#[test]
fn options_field_bridge_falls_back_to_the_options_field() {
    let content = generated_lib_rs();
    assert!(
        !content.contains("o.renderer = None;"),
        "the bridge body must not discard the options struct's own handle;\n{content}"
    );
    assert!(
        content.contains("if renderer_handle.is_some() {"),
        "the explicit argument must only override the field when it was supplied;\n{content}"
    );
}
