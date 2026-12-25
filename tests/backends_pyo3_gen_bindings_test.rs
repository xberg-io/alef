use alef::backends::pyo3::Pyo3Backend;
use alef::backends::pyo3::trait_bridge::{Pyo3BridgeGenerator, gen_trait_bridge};
use alef::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, PythonConfig, ResolvedCrateConfig, StubsConfig, TraitBridgeConfig};
use alef::core::ir::*;
use std::collections::HashMap;

fn make_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
        optional,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: None,
        core_wrapper: CoreWrapper::None,
        vec_inner_core_wrapper: CoreWrapper::None,
        newtype_wrapper: None,
        is_set: false,
        serde_rename: None,
        serde_flatten: false,
        serde_with: None,
        serde_skip_serializing_if: false,
        serde_skip: false,
        sensitive: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        ..Default::default()
    }
}

fn make_config() -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "_test_lib"
"#,
    )
    .unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn make_trait_def(name: &str, rust_path: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: rust_path.to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods,
        is_opaque: false,
        is_clone: false,
        is_copy: false,
        is_trait: true,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        doc: String::new(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

fn make_method_def(
    name: &str,
    params: Vec<ParamDef>,
    return_type: TypeRef,
    is_async: bool,
    has_error: bool,
    has_default_impl: bool,
) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        original_return_type: None,
        is_async,
        is_static: false,
        error_type: if has_error {
            Some("Box<dyn std::error::Error + Send + Sync>".to_string())
        } else {
            None
        },
        doc: format!("Documentation for {name}."),
        receiver: Some(ReceiverKind::Ref),
        cfg: None,
        sanitized: false,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl,
        trait_source: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

fn make_param_def(name: &str, ty: TypeRef, is_ref: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional: false,
        default: None,
        sanitized: false,
        typed_default: None,
        is_ref,
        is_mut: false,
        newtype_wrapper: None,
        original_type: None,
        map_is_ahash: false,
        map_key_is_cow: false,
        vec_inner_is_ref: false,
        map_is_btree: false,
        core_wrapper: alef::core::ir::CoreWrapper::None,
    }
}

fn make_bridge_generator(core_import: &str) -> Pyo3BridgeGenerator {
    Pyo3BridgeGenerator {
        core_import: core_import.to_string(),
        type_paths: HashMap::new(),
        error_type: "Error".to_string(),
        struct_param_types: std::collections::HashSet::new(),
        opaque_param_types: std::collections::HashSet::new(),
        struct_return_types: std::collections::HashSet::new(),
        wire_schema_return_types: std::collections::HashSet::new(),
        forwardable_defaulted: std::collections::HashSet::new(),
        options_dataclass_types: std::collections::HashSet::new(),
        unit_enum_return_types: std::collections::HashSet::new(),
        host_param_helpers: Default::default(),
        swap_writeback_types: Default::default(),
    }
}

fn make_bridge_cfg(trait_name: &str) -> TraitBridgeConfig {
    TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: trait_name.to_string(),
        super_trait: None,
        registry_getter: None,
        register_fn: None,

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    }
}

fn make_api_surface() -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    }
}

#[test]
fn sync_trait_callbacks_and_plugin_hooks_run_off_the_async_worker() {
    let mut api = make_api_surface();
    api.types.push(make_trait_def(
        "OcrBackend",
        "my_lib::OcrBackend",
        vec![
            make_method_def("process", vec![], TypeRef::Unit, false, true, false),
            make_method_def(
                "should_process",
                vec![],
                TypeRef::Primitive(PrimitiveType::Bool),
                false,
                false,
                true,
            ),
        ],
    ));
    let mut bridge = make_bridge_cfg("OcrBackend");
    bridge.register_fn = Some("register_ocr".to_string());
    bridge.super_trait = Some("Plugin".to_string());
    let mut config = make_config();
    config.replace_trait_bridges(vec![bridge]);

    let lib = Pyo3Backend
        .generate_bindings(&api, &config)
        .expect("generate pyo3 bindings")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated pyo3 lib.rs")
        .content;

    assert!(
        lib.contains("fn alef_run_off_worker<F, R>"),
        "a crate with trait bridges must emit the shared off-worker helper:\n{lib}"
    );
    let offloaded: Vec<&str> = lib
        .match_indices("crate::alef_run_off_worker(|| Python::attach(")
        .map(|(start, _)| &lib[start..(start + 120).min(lib.len())])
        .collect();
    assert!(
        offloaded.len() >= 5,
        "sync bodies, presence guards and both plugin lifecycle hooks must attach off the worker, got {}:\n{lib}",
        offloaded.len()
    );
}

#[test]
fn excluded_python_function_param_bridge_emits_no_wrapper_reference() {
    let mut api = make_api_surface();
    api.types.push(make_trait_def(
        "Listener",
        "my_lib::Listener",
        vec![make_method_def("on_event", vec![], TypeRef::Unit, false, false, false)],
    ));
    api.functions.push(FunctionDef {
        name: "run".to_string(),
        rust_path: "my_lib::run".to_string(),
        params: vec![make_param_def(
            "listener",
            TypeRef::Named("ListenerHandle".to_string()),
            false,
        )],
        return_type: TypeRef::Unit,
        ..Default::default()
    });
    let mut bridge = make_bridge_cfg("Listener");
    bridge.type_alias = Some("ListenerHandle".to_string());
    bridge.param_name = Some("listener".to_string());

    let generate = |bridge: TraitBridgeConfig| {
        let mut config = make_config();
        config.replace_trait_bridges(vec![bridge]);
        Pyo3Backend
            .generate_bindings(&api, &config)
            .expect("generate pyo3 bindings")
            .into_iter()
            .find(|file| file.path.ends_with("lib.rs"))
            .expect("generated pyo3 lib.rs")
            .content
    };

    let active = generate(bridge.clone());
    assert!(
        active.contains("PyListenerBridge") && active.contains("pub fn run"),
        "the control must exercise the function-param wrapper emitter:\n{active}"
    );

    bridge.exclude_languages = vec!["pyo3".to_string()];
    let excluded = generate(bridge);
    assert!(
        !excluded.contains("PyListenerBridge"),
        "an excluded bridge must leave no Python wrapper reference behind:\n{excluded}"
    );
}
#[path = "backends_pyo3_gen_bindings/adapters_and_serde.rs"]
mod adapters_and_serde;
#[path = "backends_pyo3_gen_bindings/alef44_api.rs"]
mod alef44_api;
#[path = "backends_pyo3_gen_bindings/capsule_types.rs"]
mod capsule_types;
#[path = "backends_pyo3_gen_bindings/enum_options_regressions.rs"]
mod enum_options_regressions;
#[path = "backends_pyo3_gen_bindings/generation.rs"]
mod generation;
#[path = "backends_pyo3_gen_bindings/json_field_type_hints.rs"]
mod json_field_type_hints;
#[path = "backends_pyo3_gen_bindings/module_api.rs"]
mod module_api;
#[path = "backends_pyo3_gen_bindings/option_fields.rs"]
mod option_fields;
#[path = "backends_pyo3_gen_bindings/options_exports.rs"]
mod options_exports;
#[path = "backends_pyo3_gen_bindings/static_return_wrappers.rs"]
mod static_return_wrappers;
#[path = "backends_pyo3_gen_bindings/trait_bridge_generation.rs"]
mod trait_bridge_generation;
#[path = "backends_pyo3_gen_bindings/trait_bridge_methods.rs"]
mod trait_bridge_methods;
#[path = "backends_pyo3_gen_bindings/trait_bridge_optional_params.rs"]
mod trait_bridge_optional_params;
#[path = "backends_pyo3_gen_bindings/trait_bridge_registry.rs"]
mod trait_bridge_registry;

/// #1040 / #1052: the backend must wire the zero-copy byte wrapper and the borrowed config
/// parameter through the real generation entry point, not only through the field/function
/// helpers.
#[test]
fn bytes_and_config_params_are_borrowed_at_the_python_boundary() {
    let mut api = make_api_surface();
    api.types.push(TypeDef {
        name: "ExtractInput".to_string(),
        rust_path: "my_lib::ExtractInput".to_string(),
        fields: vec![make_field("bytes", TypeRef::Optional(Box::new(TypeRef::Bytes)), false)],
        has_default: true,
        ..TypeDef::default()
    });
    api.types.push(TypeDef {
        name: "ExtractionConfig".to_string(),
        rust_path: "my_lib::ExtractionConfig".to_string(),
        fields: vec![make_field("force_ocr", TypeRef::Primitive(PrimitiveType::Bool), false)],
        has_default: true,
        ..TypeDef::default()
    });
    api.functions.push(FunctionDef {
        name: "pdf_page_count".to_string(),
        rust_path: "my_lib::pdf_page_count".to_string(),
        params: vec![make_param_def("pdf_bytes", TypeRef::Bytes, true)],
        return_type: TypeRef::Primitive(PrimitiveType::Usize),
        ..FunctionDef::default()
    });
    api.functions.push(FunctionDef {
        name: "extract".to_string(),
        rust_path: "my_lib::extract".to_string(),
        params: vec![
            make_param_def("input", TypeRef::Named("ExtractInput".to_string()), false),
            make_param_def("config", TypeRef::Named("ExtractionConfig".to_string()), true),
        ],
        return_type: TypeRef::Unit,
        error_type: Some("my_lib::Error".to_string()),
        ..FunctionDef::default()
    });

    let lib = Pyo3Backend
        .generate_bindings(&api, &make_config())
        .expect("generate pyo3 bindings")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated pyo3 lib.rs")
        .content;

    assert!(lib.contains("pub enum AlefPyBytes"), "{lib}");
    assert!(lib.contains("bytes: Option<AlefPyBytes>"), "{lib}");
    assert!(
        lib.contains("pdf_bytes: AlefPyBytes"),
        "the borrowed bytes parameter must not be a Vec:\n{lib}"
    );
    assert!(
        lib.contains("test_lib::pdf_page_count(&pdf_bytes)"),
        "a borrowed core signature must receive the wrapper by reference:\n{lib}"
    );
    assert!(!lib.contains("pdf_bytes.to_vec()"), "{lib}");
    assert!(
        lib.contains("config: pyo3::PyRef<'_, ExtractionConfig>"),
        "a borrowed config parameter must be accepted as PyRef:\n{lib}"
    );
    assert!(
        lib.contains("impl From<&ExtractionConfig> for my_lib::ExtractionConfig"),
        "the PyRef config needs the borrowed conversion:\n{lib}"
    );
    assert!(
        !lib.contains("impl From<&ExtractInput> for my_lib::ExtractInput"),
        "an owned input parameter keeps the by-value path:\n{lib}"
    );
}

/// Regression (#1124): trait callbacks receive the generated native pyclass for a data or unit
/// enum (e.g. `ConfidenceSemantics.legibility(scale_max=100.0)`). The bridge's recursive JSON
/// helper recognizes that object by `to_json`, so every PyO3 enum pyclass must expose one that
/// serializes its inner serde representation in wire form.
#[test]
fn pyo3_enums_expose_to_json_wire_serializer() {
    let mut api = make_api_surface();
    api.enums.push(EnumDef {
        name: "ConfidenceSemantics".to_string(),
        rust_path: "my_lib::ConfidenceSemantics".to_string(),
        has_serde: true,
        is_clone: true,
        serde_tag: Some("type".to_string()),
        variants: vec![
            EnumVariant {
                name: "Legibility".to_string(),
                fields: vec![make_field("scale_max", TypeRef::Primitive(PrimitiveType::F64), false)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "None".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    });
    api.enums.push(EnumDef {
        name: "ProcessingStage".to_string(),
        rust_path: "my_lib::ProcessingStage".to_string(),
        has_serde: true,
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![EnumVariant {
            name: "Early".to_string(),
            ..EnumVariant::default()
        }],
        ..EnumDef::default()
    });

    let lib = Pyo3Backend
        .generate_bindings(&api, &make_config())
        .expect("generate pyo3 bindings")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated pyo3 lib.rs")
        .content;

    assert!(
        lib.contains("fn to_json(&self) -> PyResult<String>"),
        "generated enum pyclasses must expose to_json for trait-bridge conversion:\n{lib}"
    );
    assert!(
        lib.contains("serde_json::to_string(&self.inner)"),
        "data-enum to_json must serialize the inner serde value:\n{lib}"
    );
    assert!(
        lib.contains("serde_json::to_string(self)"),
        "unit-enum to_json must serialize the enum in wire form:\n{lib}"
    );
}
