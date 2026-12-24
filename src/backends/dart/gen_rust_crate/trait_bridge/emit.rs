use crate::core::config::{BridgeBinding, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, MethodDef, TypeDef};
use heck::ToSnakeCase;

use super::analysis::return_type_references_trait;
use super::callbacks::{
    dart_fn_future_boxed_callback_type, dart_fn_future_callback_type, dart_fn_future_factory_param_type,
};
use super::defaults::{DefaultDelegateContext, emit_default_delegates};
use super::forwarders::{emit_clear_forwarder, emit_register_forwarder, emit_unregister_forwarder};
use super::methods::{emit_static_trait_method_stub, emit_trait_bridge_method};
use crate::backends::dart::gen_rust_crate::conversions::frb_rust_type_excluded_aware;
use crate::backends::dart::trait_methods::{
    is_bridged_method, is_optional_callback_method, is_static_trait_method, unbridged_reason,
};

/// Emit a FRB trait bridge for one configured trait.
///
/// Produces the following items in the lib.rs:
///
/// 1. `#[frb(opaque)] pub struct {Trait}DartImpl` — holds one `Arc<dyn Fn(...)
///    -> DartFnFuture<ret> + Send + Sync>` closure per own method. If the trait
///    has a `Plugin` super-trait, also holds `plugin_name: String` and
///    `plugin_version: String` fields.
/// 2. `impl SuperTrait for {Trait}DartImpl` — for each super-trait in `super_traits`,
///    emits a stub impl. The well-known `Plugin` super-trait is handled directly;
///    other super-traits emit an unsupported comment stub.
/// 3. `impl {Trait} for {Trait}DartImpl` — delegates each method to its closure.
/// 4. `pub fn create_{trait_snake}_dart_impl(...)` — factory function.
///
/// Dart-side wiring (`class MyOcrBackend extends OcrBackend { ... }`) is
/// post-FRB-codegen-runtime work and is NOT generated here.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_trait_bridge(
    out: &mut String,
    trait_def: &TypeDef,
    bridge_config: &TraitBridgeConfig,
    api: &ApiSurface,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    lifetime_type_names: &std::collections::HashSet<String>,
    error_constructor: &str,
) {
    let trait_name = &trait_def.name;
    let trait_snake = trait_name.to_snake_case();
    let struct_name = format!("{trait_name}DartImpl");
    let trait_path = if trait_def.rust_path.is_empty() {
        format!("{source_crate_name}::{trait_name}")
    } else {
        trait_def.rust_path.replace('-', "_")
    };

    let own_methods: Vec<&MethodDef> = trait_def
        .methods
        .iter()
        .filter(|m| m.trait_source.is_none() && !return_type_references_trait(&m.return_type, api))
        .collect();
    let bridged_methods: Vec<&MethodDef> = own_methods
        .iter()
        .copied()
        .filter(|method| is_bridged_method(method))
        .collect();
    warn_unbridged_methods(trait_def, api);

    let has_plugin_super = trait_def
        .super_traits
        .iter()
        .any(|s| s == "Plugin" || s.ends_with("::Plugin"));
    let plugin_path = has_plugin_super.then(|| {
        api.types
            .iter()
            .find(|t| t.is_trait && (t.name == "Plugin" || t.name.ends_with("::Plugin")))
            .map(|t| t.rust_path.replace('-', "_"))
            .unwrap_or_else(|| format!("{source_crate_name}::plugins::Plugin"))
    });
    let method_fields = bridged_methods
        .iter()
        .map(|method| callback_field_init(method, source_crate_name, &api.excluded_type_paths))
        .collect::<String>();

    //   - The impl struct is PRIVATE (no `pub`, no `#[frb(opaque)]`) so FRB never sees
    // factory shape: a `#[frb(opaque)] pub struct TraitDartImpl { Box<dyn Fn(...)> }`
    let uses_type_alias = bridge_config.type_alias.is_some();

    // The closure-bearing struct is ALWAYS private. FRB v2 walks `#[frb(opaque)]`
    // `#[frb(opaque)] pub struct {Trait}DartImpl(pub Arc<dyn Trait + Send + Sync>)`
    let callbacks_struct_name = if uses_type_alias {
        struct_name.clone()
    } else {
        format!("{trait_name}DartCallbacks")
    };

    if uses_type_alias {
        out.push_str("/// Internal Rust-side storage for Dart-provided visitor callbacks.\n");
        out.push_str("/// Not exposed via FRB (private to the bridge crate); the public factory\n");
        out.push_str("/// `create_{trait_snake}(...)` wraps this in the trait's configured `type_alias`\n");
        out.push_str("/// (e.g. `VisitorHandle`) which FRB does expose as opaque.\n");
    } else {
        out.push_str("/// Internal Rust-side storage for Dart-provided plugin callbacks.\n");
        out.push_str("/// Not exposed via FRB (private to the bridge crate). The public factory\n");
        out.push_str("/// `create_{trait_snake}_dart_impl(...)` wraps an `Arc<dyn Trait + Send + Sync>`\n");
        out.push_str("/// of this struct in the public opaque `{Trait}DartImpl` newtype. Hiding the\n");
        out.push_str("/// closure fields behind the wrapper keeps FRB from walking them and silently\n");
        out.push_str("/// dropping the factory (FRB v2 cannot generate callable Dart classes for\n");
        out.push_str("/// `Box<dyn Fn(...)>` opaque-struct fields).\n");
    }
    // Default delegates own a clone, so they satisfy any lifetime bound the trait declares. ~keep
    out.push_str("#[derive(Clone)]\n");
    out.push_str(&crate::backends::dart::template_env::render(
        "rust_mirror_struct_open.jinja",
        crate::alef_context! {
            name => callbacks_struct_name.as_str(),
            visibility => "",
        },
    ));
    if has_plugin_super {
        out.push_str("    /// Plugin name used by the Plugin super-trait impl.\n");
        out.push_str("    plugin_name: String,\n");
        out.push_str("    /// Plugin version used by the Plugin super-trait impl.\n");
        out.push_str("    plugin_version: String,\n");
    }
    for method in &bridged_methods {
        let field_name = &method.name;
        let callback_ty = dart_fn_future_callback_type(method, source_crate_name, type_paths, &api.excluded_type_paths);
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_struct_field.jinja",
            crate::alef_context! {
                field_name => field_name.as_str(),
                callback_ty => callback_ty,
            },
        ));
    }
    out.push_str(&crate::backends::dart::template_env::render(
        "rust_mirror_struct_close.jinja",
        crate::alef_context! {},
    ));
    out.push_str(&crate::backends::dart::template_env::render(
        "rust_callbacks_debug_impl.rs.jinja",
        crate::alef_context! {
            callbacks_struct_name => callbacks_struct_name.as_str(),
        },
    ));
    out.push('\n');

    if has_plugin_super {
        let plugin_path = plugin_path
            .as_deref()
            .expect("plugin_path is set with a Plugin super-trait");
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_plugin_impl_open.jinja",
            crate::alef_context! {
                plugin_path => plugin_path,
                struct_name => callbacks_struct_name.as_str(),
            },
        ));
        out.push_str("    fn name(&self) -> &str {\n");
        out.push_str("        &self.plugin_name\n");
        out.push_str("    }\n");
        out.push('\n');
        out.push_str("    fn version(&self) -> String {\n");
        out.push_str("        self.plugin_version.clone()\n");
        out.push_str("    }\n");
        out.push('\n');
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_plugin_initialize.jinja",
            crate::alef_context! {
                source_crate => source_crate_name,
            },
        ));
        out.push_str("        Ok(())\n");
        out.push_str("    }\n");
        out.push('\n');
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_plugin_shutdown.jinja",
            crate::alef_context! {
                source_crate => source_crate_name,
            },
        ));
        out.push_str("        Ok(())\n");
        out.push_str("    }\n");
        out.push_str("}\n");
        out.push('\n');
    }

    let has_async = own_methods
        .iter()
        .any(|m| (is_bridged_method(m) || (is_static_trait_method(m) && !m.has_default_impl)) && m.is_async);
    if has_async {
        out.push_str("#[async_trait::async_trait]\n");
    }
    out.push_str(&crate::backends::dart::template_env::render(
        "rust_trait_impl_open.jinja",
        crate::alef_context! {
            trait_path => trait_path.as_str(),
            struct_name => callbacks_struct_name.as_str(),
        },
    ));
    for method in &own_methods {
        if is_bridged_method(method) {
            emit_trait_bridge_method(
                out,
                method,
                callbacks_struct_name.as_str(),
                source_crate_name,
                type_paths,
                &api.excluded_type_paths,
                lifetime_type_names,
                error_constructor,
            );
            out.push('\n');
        } else if is_static_trait_method(method) && !method.has_default_impl {
            emit_static_trait_method_stub(out, method, source_crate_name, type_paths, lifetime_type_names);
            out.push('\n');
        }
    }
    out.push_str("}\n");
    out.push('\n');

    emit_default_delegates(
        out,
        &DefaultDelegateContext {
            own_methods: &own_methods,
            callbacks_struct_name: callbacks_struct_name.as_str(),
            trait_path: trait_path.as_str(),
            has_async_methods: has_async,
            super_trait_path: plugin_path.as_deref(),
            source_crate_name,
            type_paths,
            lifetime_type_names,
        },
    );

    if !uses_type_alias {
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_reexport_opaque_wrapper.rs.jinja",
            crate::alef_context! {
                trait_name => trait_name.as_str(),
                trait_path => trait_path.as_str(),
                trait_snake => trait_snake.as_str(),
                struct_name => struct_name.as_str(),
                callbacks_struct_name => callbacks_struct_name.as_str(),
            },
        ));
        out.push('\n');
    }

    if uses_type_alias {
        let type_alias = bridge_config.type_alias.as_deref().unwrap_or("");
        let alias_def = api.types.iter().find(|t| t.name == type_alias);
        let inner_path = match alias_def {
            Some(td) if !td.rust_path.is_empty() => td.rust_path.replace('-', "_"),
            _ => format!("{}::{}", source_crate_name.replace('-', "_"), type_alias),
        };

        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_type_alias_factory_doc.jinja",
            crate::alef_context! {
                type_alias => type_alias,
                has_plugin_super => has_plugin_super,
            },
        ));
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_type_alias_factory_open.jinja",
            crate::alef_context! {
                trait_snake => &trait_snake,
                has_plugin_super => has_plugin_super,
            },
        ));
        for method in &bridged_methods {
            let param_name = &method.name;
            let params: Vec<String> = method
                .params
                .iter()
                .map(|p| frb_rust_type_excluded_aware(&p.ty, p.optional, &api.excluded_type_paths))
                .collect();
            let ret = frb_rust_type_excluded_aware(&method.return_type, false, &api.excluded_type_paths);
            let params_str = params.join(", ");
            let optional = is_optional_callback_method(method);
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_type_alias_factory_param.jinja",
                crate::alef_context! {
                    param_name => param_name,
                    params_str => &params_str,
                    return_type => &ret,
                    optional => optional,
                },
            ));
        }
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_type_alias_factory_body.jinja",
            crate::alef_context! {
                type_alias => type_alias,
                struct_name => &struct_name,
                has_plugin_super => has_plugin_super,
                method_fields => &method_fields,
                inner_path => &inner_path,
            },
        ));

        if bridge_config.bind_via == BridgeBinding::OptionsField
            && let (Some(options_type), Some(field_raw)) = (
                bridge_config.options_type.as_deref(),
                bridge_config.resolved_options_field(),
            )
        {
            let field = field_raw.to_string();
            let options_snake = options_type.to_snake_case();
            let opts_def = api.types.iter().find(|t| t.name == options_type);
            let core_options_path = match opts_def {
                Some(td) if !td.rust_path.is_empty() => td.rust_path.replace('-', "_"),
                _ => format!("{}::{}", source_crate_name.replace('-', "_"), options_type),
            };
            out.push('\n');
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_options_from_json_with_field.jinja",
                crate::alef_context! {
                    options_type => options_type,
                    type_alias => type_alias,
                    field => &field,
                    options_snake => &options_snake,
                    core_options_path => &core_options_path,
                    inner_path => &inner_path,
                },
            ));
        }
    } else {
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_plugin_factory_doc.rs.jinja",
            crate::alef_context! {
                struct_name => struct_name.as_str(),
            },
        ));
        if has_plugin_super {
            out.push_str("/// `plugin_name` and `plugin_version` are required for the Plugin super-trait.\n");
        }
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_plugin_factory_open.rs.jinja",
            crate::alef_context! {
                trait_snake => trait_snake.as_str(),
            },
        ));
        if has_plugin_super {
            out.push_str("    plugin_name: String,\n");
            out.push_str("    plugin_version: String,\n");
        }
        for method in &bridged_methods {
            let param_name = &method.name;
            let callback_ty =
                dart_fn_future_factory_param_type(method, source_crate_name, type_paths, &api.excluded_type_paths);
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_factory_param.jinja",
                crate::alef_context! {
                    param_name => param_name.as_str(),
                    callback_ty => callback_ty.as_str(),
                },
            ));
        }
        let plugin_fields = if has_plugin_super {
            "        plugin_name,\n        plugin_version,\n".to_string()
        } else {
            String::new()
        };
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_plugin_factory_body.rs.jinja",
            crate::alef_context! {
                struct_name => struct_name.as_str(),
                callbacks_struct_name => callbacks_struct_name.as_str(),
                plugin_fields => plugin_fields.as_str(),
                method_fields => method_fields.as_str(),
            },
        ));
    }

    emit_register_forwarder(out, bridge_config, &struct_name, source_crate_name);
    emit_unregister_forwarder(out, bridge_config, source_crate_name);
    emit_clear_forwarder(out, bridge_config, source_crate_name);
}

/// Report every trait method the Dart host cannot implement, so none disappears silently.
fn warn_unbridged_methods(trait_def: &TypeDef, api: &ApiSurface) {
    for method in trait_def.methods.iter().filter(|m| m.trait_source.is_none()) {
        let reason = if return_type_references_trait(&method.return_type, api) {
            Some("its return type names a trait, which cannot cross the bridge")
        } else {
            unbridged_reason(method)
        };
        if let Some(reason) = reason {
            tracing::warn!(
                language = "dart",
                r#trait = %trait_def.name,
                method = %method.name,
                "trait method is not bridged to Dart: {reason}"
            );
        }
    }
}

fn callback_field_init(
    method: &MethodDef,
    source_crate_name: &str,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    let name = &method.name;
    if is_optional_callback_method(method) {
        let boxed = dart_fn_future_boxed_callback_type(method, source_crate_name, excluded_type_paths);
        format!("        {name}: {name}.map(|__cb| std::sync::Arc::new(__cb) as {boxed}),\n")
    } else {
        format!("        {name}: std::sync::Arc::new({name}),\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::ReceiverKind;
    use tracing_test::traced_test;

    #[traced_test]
    #[test]
    fn a_method_the_host_cannot_implement_is_reported_by_name() {
        let borrowed = MethodDef {
            name: "borrowed_names".to_string(),
            receiver: Some(ReceiverKind::Ref),
            has_default_impl: true,
            returns_ref: true,
            ..Default::default()
        };
        let mutating = MethodDef {
            name: "visit_text".to_string(),
            receiver: Some(ReceiverKind::RefMut),
            has_default_impl: true,
            ..Default::default()
        };
        let trait_def = TypeDef {
            name: "Visitor".to_string(),
            methods: vec![borrowed, mutating],
            is_trait: true,
            ..Default::default()
        };

        warn_unbridged_methods(&trait_def, &ApiSurface::default());

        assert!(logs_contain("trait method is not bridged to Dart"));
        assert!(logs_contain("borrowed_names"));
        assert!(!logs_contain("visit_text"));
    }
}
