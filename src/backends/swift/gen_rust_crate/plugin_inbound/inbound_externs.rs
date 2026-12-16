use crate::core::config::{BridgeBinding, TraitBridgeConfig};
use crate::core::ir::TypeDef;
use heck::ToSnakeCase;

use super::method_impls::inbound_return_type;
use super::{has_plugin_super, inbound_bridge_type};

/// Emit the `extern "Rust"` block declaring the `register_*`/`unregister_*` Swift-callable
/// entry points. swift-bridge generates Swift glue that converts `Swift{Trait}Box` instances
/// to retained ARC pointers and forwards them into Rust.
pub(crate) fn emit_extern_block_for_inbound_registration(
    trait_def: &TypeDef,
    bridge_config: &TraitBridgeConfig,
) -> String {
    let trait_name = &trait_def.name;
    let box_name = format!("Swift{trait_name}Box");

    let mut block = String::new();
    let mut has_any = false;
    block.push_str("    extern \"Rust\" {\n");
    if let Some(register_fn) = bridge_config.register_fn.as_deref() {
        let camel = heck::AsLowerCamelCase(register_fn).to_string();
        block.push_str(&crate::backends::swift::template_env::render(
            "inbound_registration_fn.rs.jinja",
            crate::alef_context! {
                camel => &camel,
                fn_name => register_fn,
                params => format!("swift_box: {box_name}"),
            },
        ));
        has_any = true;
    }
    if let Some(unregister_fn) = bridge_config.unregister_fn.as_deref() {
        let camel = heck::AsLowerCamelCase(unregister_fn).to_string();
        block.push_str(&crate::backends::swift::template_env::render(
            "inbound_registration_fn.rs.jinja",
            crate::alef_context! {
                camel => &camel,
                fn_name => unregister_fn,
                params => "name: String",
            },
        ));
        has_any = true;
    }
    if let Some(clear_fn) = bridge_config.clear_fn.as_deref() {
        let camel = heck::AsLowerCamelCase(clear_fn).to_string();
        block.push_str(&crate::backends::swift::template_env::render(
            "inbound_registration_fn.rs.jinja",
            crate::alef_context! {
                camel => &camel,
                fn_name => clear_fn,
                params => "",
            },
        ));
        has_any = true;
    }
    block.push_str("    }\n\n");
    if has_any { block } else { String::new() }
}

/// Emit the `extern "Swift"` block declaring `Swift{Trait}Box` and per-method FFI shims.
///
/// Each shim signature is the JSON-bridged form of the trait method: complex types become
/// `String` (JSON), primitives and `String`/`Vec<u8>` pass through directly. Methods that
/// can fail return `Result<RetBridge, String>` so the Swift side can surface errors.
///
/// Also emits a phantom `Vec<Swift{Trait}Box>` function inside an `extern "Rust"` block
/// to force swift-bridge-build to generate the Vec accessor symbols (`__swift_bridge__$Vec_*`)
/// that the auto-generated Swift Vec extension references.
pub(crate) fn emit_extern_block_for_inbound(
    trait_def: &TypeDef,
    bridge_config: &TraitBridgeConfig,
    opaque_type_names: &std::collections::HashSet<String>,
) -> String {
    let trait_name = &trait_def.name;
    let box_name = format!("Swift{trait_name}Box");
    let _trait_snake = heck::AsSnakeCase(trait_name.as_str()).to_string();
    let emit_plugin_shims = has_plugin_super(bridge_config);

    let mut block = String::new();

    block.push_str("    extern \"Swift\" {\n");
    block.push_str(&crate::backends::swift::template_env::render(
        "inbound_swift_type.rs.jinja",
        crate::alef_context! {
            box_name => &box_name,
        },
    ));

    if emit_plugin_shims {
        block.push_str("        fn alef_name(&self) -> String;\n");
        block.push_str("        fn alef_version(&self) -> String;\n");
        block.push_str("        fn alef_initialize(&self) -> String;\n");
        block.push_str("        fn alef_shutdown(&self) -> String;\n");
    }
    if bridge_config.bind_via == BridgeBinding::FunctionParam {
        block.push_str("        fn alef_bridge_last_call_was_default(&self) -> bool;\n");
    }

    for method in &trait_def.methods {
        let method_snake = method.name.to_snake_case();

        let mut params = vec!["&self".to_string()];
        for p in &method.params {
            let bridge_ty = if p.optional {
                format!("Option<{}>", inbound_bridge_type(&p.ty))
            } else {
                inbound_bridge_type(&p.ty)
            };
            let name = p.name.to_snake_case();
            params.push(format!("{name}: {bridge_ty}"));
        }

        let return_ty =
            if crate::codegen::generators::trait_bridge::writeback_param(method, opaque_type_names).is_some() {
                // The host returns the (optionally) updated DTO as JSON -- `"null"` means unchanged.
                "String".to_string()
            } else {
                inbound_return_type(method)
            };
        let params_str = params.join(", ");
        block.push_str(&crate::backends::swift::template_env::render(
            "inbound_swift_method.rs.jinja",
            crate::alef_context! {
                method_snake => &method_snake,
                params => &params_str,
                return_ty => &return_ty,
            },
        ));
        let _ = box_name;
    }

    block.push_str("    }\n\n");
    block
}

#[cfg(test)]
mod writeback_tests {
    use super::*;

    fn writeback_trait() -> TypeDef {
        TypeDef {
            name: "PostProcessor".to_string(),
            rust_path: "fixture_core::PostProcessor".to_string(),
            is_trait: true,
            methods: vec![crate::core::ir::MethodDef {
                name: "process".to_string(),
                params: vec![crate::core::ir::ParamDef {
                    name: "document".to_string(),
                    ty: crate::core::ir::TypeRef::Named("Document".to_string()),
                    is_ref: true,
                    is_mut: true,
                    ..Default::default()
                }],
                return_type: crate::core::ir::TypeRef::Unit,
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                error_type: Some("SinkError".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// #1049: the extern "Swift" shim for a `&mut` post-processor returns the updated document
    /// JSON, so the Rust side has something to write back.
    #[test]
    fn mut_dto_shim_returns_the_updated_document_json() {
        let trait_def = writeback_trait();
        let cfg = TraitBridgeConfig {
            trait_name: "PostProcessor".to_string(),
            ..Default::default()
        };
        let block = emit_extern_block_for_inbound(&trait_def, &cfg, &std::collections::HashSet::new());

        assert!(
            block.contains("fn alef_process(&self, document: String) -> String;"),
            "write-back shim must return the updated document JSON:\n{block}"
        );
    }
}
