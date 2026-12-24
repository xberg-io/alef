//! NAPI-RS-specific trait bridge code generation.
//!
//! Generates Rust wrapper structs that implement Rust traits by delegating
//! to JavaScript objects via NAPI-RS.

mod bridge;
mod bridge_functions;
mod bridge_generator;
mod options_field_bridge;
mod typescript_bridge;
mod visitor_bridge;

use crate::core::config::{Language, TraitBridgeConfig};

pub(crate) use bridge::gen_trait_bridge_with_accessor;
pub use bridge::{gen_trait_bridge, is_visitor_bridge};
pub use bridge_functions::gen_bridge_function;
pub use bridge_generator::NapiBridgeGenerator;
pub use options_field_bridge::gen_options_field_bridge_function;
pub use typescript_bridge::gen_typescript_trait_bridge_files;

/// The configured lazy visitor-context accessors, resolved against the active bridges.
pub(crate) fn visitor_accessors(
    config: &crate::core::config::ResolvedCrateConfig,
    api: &crate::core::ir::ApiSurface,
    bridges: &[TraitBridgeConfig],
) -> anyhow::Result<std::collections::BTreeMap<String, crate::codegen::visitor_accessor::VisitorAccessorSpec>> {
    let lazy_readers = config
        .node
        .as_ref()
        .map(|node| node.visitor_context_accessors.clone())
        .unwrap_or_default();
    crate::codegen::visitor_accessor::VisitorAccessorSpec::resolve(api, bridges, &lazy_readers)
}

/// Find the first parameter index and bridge config where the parameter's named type
/// matches a trait bridge's `type_alias`.
///
/// Returns `None` when no bridge applies.
pub use crate::codegen::generators::trait_bridge::find_bridge_param;

/// The `exclude_languages` spellings that name this target: the language (`"node"`) and the
/// backend (`"napi"`). Both are honoured so a consumer who names either one gets the same
/// answer from every site that asks. ~keep
pub const TARGET_SPELLINGS: [&str; 2] = ["node", "napi"];

/// Whether `bridge` is emitted for the NAPI target at all.
///
/// Every NAPI site that decides whether a bridge exists — the `#[napi]` items, the options-field
/// wiring, and `NapiBackend::trait_bridge_registration_surface` — asks this, so they cannot
/// disagree and leave one pass referring to a struct another pass never wrote. ~keep
pub fn targets_napi(bridge: &TraitBridgeConfig) -> bool {
    crate::codegen::generators::trait_bridge::bridge_targets_language(bridge, &TARGET_SPELLINGS)
}

/// Whether `config` has at least one active, NON-visitor (plugin-flavor) trait bridge for napi —
/// the ones that need `ThreadsafeFunction` fields, `AlefJsReply` decoding, and the runtime
/// scaffolding that go with them (the `AlefJsReply` preamble; the napi `serde-json` feature).
/// A crate whose only configured bridge is visitor-flavored (e.g. an HTML-node-visitor-style
/// callback) needs none of it — see [`is_visitor_bridge`]'s doc for why.
pub fn has_non_visitor_trait_bridges(
    config: &crate::core::config::ResolvedCrateConfig,
    api: &crate::core::ir::ApiSurface,
) -> bool {
    config.trait_bridges_for(Language::Node).any(|bridge_cfg| {
        active_bridge_trait(bridge_cfg, api)
            .map(|trait_type| !is_visitor_bridge(trait_type, bridge_cfg))
            .unwrap_or(false)
    })
}

/// The trait a bridge wraps, when NAPI emits that bridge at all.
pub fn active_bridge_trait<'a>(
    bridge: &TraitBridgeConfig,
    api: &'a crate::core::ir::ApiSurface,
) -> Option<&'a crate::core::ir::TypeDef> {
    crate::codegen::generators::trait_bridge::active_bridge_trait_def(bridge, api, &TARGET_SPELLINGS)
}

/// Whether a parameter type is, or optionally wraps, the named options type.
fn param_is_options_type(ty: &crate::core::ir::TypeRef, options_type: &str) -> bool {
    match ty {
        crate::core::ir::TypeRef::Named(n) => n == options_type,
        crate::core::ir::TypeRef::Optional(inner) => {
            matches!(inner.as_ref(), crate::core::ir::TypeRef::Named(n) if n == options_type)
        }
        _ => false,
    }
}

/// Find a bridge config that uses options_field binding and a parameter of the options_type.
/// This complements find_bridge_param which only handles FunctionParam bindings.
pub fn find_options_field_binding<'a>(
    func: &crate::core::ir::FunctionDef,
    bridges: &'a [TraitBridgeConfig],
) -> Option<(usize, &'a TraitBridgeConfig)> {
    for bridge in bridges {
        if bridge.bind_via != crate::core::config::BridgeBinding::OptionsField {
            continue;
        }
        let Some(options_type) = &bridge.options_type else {
            continue;
        };
        let position = func
            .params
            .iter()
            .position(|param| param_is_options_type(&param.ty, options_type));
        if let Some(idx) = position {
            return Some((idx, bridge));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn visitor_bridge_uses_configured_context_and_result_metadata() {
        let (api, trait_type, bridge) = crate::codegen::visitor_context::test_support::neutral_visitor_fixture();
        let output = super::gen_trait_bridge(
            &trait_type,
            &bridge,
            "sample_core",
            "SampleError",
            "SampleError::Message { message: {msg} }",
            &api,
        )
        .expect("visitor bridge should generate");

        crate::codegen::visitor_context::test_support::assert_neutral_visitor_output(&output.code);
        assert!(output.code.contains("displayName"));
    }

    #[test]
    fn visitor_bridge_decodes_tagged_units_and_payloads_alongside_legacy_objects() {
        use crate::core::ir::{EnumVariant, FieldDef, TypeRef};

        let (mut api, trait_type, bridge) = crate::codegen::visitor_context::test_support::neutral_visitor_fixture();
        let result = api.enums.iter_mut().find(|item| item.name == "WalkOutcome").unwrap();
        result.serde_tag = Some("action".into());
        result.serde_content = Some("replacement".into());
        result.serde_rename_all = Some("snake_case".into());
        result.variants.push(EnumVariant {
            name: "Replace".into(),
            is_tuple: true,
            fields: vec![FieldDef {
                ty: TypeRef::String,
                ..FieldDef::default()
            }],
            ..EnumVariant::default()
        });

        let code = super::gen_trait_bridge(
            &trait_type,
            &bridge,
            "sample_core",
            "SampleError",
            "SampleError::Message { message: {msg} }",
            &api,
        )
        .unwrap()
        .code;
        assert!(code.contains("get_named_property::<String>(\"action\")"));
        assert!(code.contains("get_named_property::<String>(\"replacement\")"));
        assert!(code.contains("=> sample_core::walk::WalkOutcome::StopHere"));
        assert!(code.contains(".map(sample_core::walk::WalkOutcome::Replace)"));
        assert!(code.contains("let prop_name = \"replace\""));
    }

    /// The object branch of a visitor result guarded `coerce_to_object` inside a second `if`
    /// whose outer block held nothing else — `clippy::collapsible_if` in edition 2024, which the
    /// generated napi crate is built with under `-D warnings`. It must be one let-chain. ~keep
    #[test]
    fn visitor_result_object_branch_uses_a_let_chain_not_a_nested_if() {
        let (api, trait_type, bridge) = crate::codegen::visitor_context::test_support::neutral_visitor_fixture();
        let output = super::gen_trait_bridge(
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
                "if val.get_type().ok() == Some(napi::bindgen_prelude::ValueType::Object)\n                    && let Ok(obj) = val.coerce_to_object()\n                {"
            ),
            "object branch must be a let-chain:\n{}",
            output.code
        );
        assert!(
            !output
                .code
                .contains("{\n                    if let Ok(obj) = val.coerce_to_object() {"),
            "clippy::collapsible_if: the object branch must not stay a nested if:\n{}",
            output.code
        );
    }

    fn text_processor_trait() -> crate::core::ir::TypeDef {
        use crate::core::ir::{MethodDef, TypeRef};

        let process_method = MethodDef {
            name: "process".to_string(),
            return_type: TypeRef::Named("String".to_string()),
            ..Default::default()
        };

        crate::core::ir::TypeDef {
            name: "TextProcessor".to_string(),
            rust_path: "sample_core::TextProcessor".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![process_method],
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

    fn text_processor_bridge_config() -> crate::core::config::TraitBridgeConfig {
        use crate::core::config::{BridgeBinding, TraitBridgeConfig};

        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: "TextProcessor".to_string(),
            super_trait: Some("Plugin".to_string()),
            registry_getter: Some("sample_core::get_text_processor_registry".to_string()),
            register_fn: Some("register_text_processor".to_string()),
            unregister_fn: None,
            clear_fn: None,
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: vec![],
            ffi_skip_methods: vec![],
            bind_via: BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
        }
    }

    fn text_processor_api(trait_def: &crate::core::ir::TypeDef) -> crate::core::ir::ApiSurface {
        use crate::core::ir::ApiSurface;

        ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "sample-core".to_string(),
            version: "0.1.0".to_string(),
            types: vec![trait_def.clone()],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: Default::default(),
            excluded_trait_names: Default::default(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: vec![],
        }
    }

    #[test]
    fn plugin_trait_bridge_emits_dispose_method_on_rust_struct() {
        let trait_def = text_processor_trait();
        let bridge_cfg = text_processor_bridge_config();
        let api = text_processor_api(&trait_def);

        let output = super::gen_trait_bridge(
            &trait_def,
            &bridge_cfg,
            "sample_core",
            "SampleCoreError",
            "SampleCoreError::from({msg})",
            &api,
        )
        .expect("gen_trait_bridge must succeed for TextProcessor");

        let code = &output.code;

        assert!(
            code.contains("pub async fn dispose"),
            "bridge struct must expose `dispose()` to release TSFN and allow vitest workers to exit;\nactual code:\n{code}"
        );

        assert!(
            code.contains("ObjectRef<false>"),
            "bridge must hold an unref'able ObjectRef<false>, not a borrowed Object;\nactual code:\n{code}"
        );
        assert!(
            !code.contains("inner: napi::bindgen_prelude::Object<'static>"),
            "bridge must NOT store a borrowed Object transmuted to 'static (event-loop pin);\nactual code:\n{code}"
        );

        assert!(
            code.contains("fn release_ref") && code.contains(".unref(") && code.contains("self.release_ref()"),
            "bridge must release the napi reference via unref() in dispose()/Drop;\nactual code:\n{code}"
        );
        assert!(
            code.contains(&format!("impl Drop for {}", "JsTextProcessorBridge")),
            "bridge must impl Drop to defensively release the reference;\nactual code:\n{code}"
        );

        assert!(
            code.contains("self.obj(&__env)") && !code.contains("self.inner"),
            "method bodies must fetch the object via the disposable self.obj helper, not self.inner;\nactual code:\n{code}"
        );
    }
}
