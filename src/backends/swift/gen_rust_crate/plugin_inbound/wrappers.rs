use crate::backends::swift::gen_rust_crate::trait_bridge::SwiftBridgeGenerator;
use crate::backends::swift::is_forwardable_defaulted_method;
use crate::codegen::generators::trait_bridge::{
    TraitBridgeGenerator as _, TraitBridgeSpec, forwarded_defaulted_methods, gen_bridge_default_delegates_for_wrapper,
};
use crate::core::config::{BridgeBinding, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, ReceiverKind, TypeDef};
use std::collections::HashSet;

use super::has_plugin_super;
use super::method_impls::{emit_inbound_method_impl, error_type_path, result_type};

/// Emit the wrapper struct and trait impls for an inbound plugin trait.
///
/// Generates the Send/Sync wrapper newtype, the `Plugin` super-trait impl, the
/// trait impl itself with JSON marshalling, and the `register_*`/`unregister_*` fns.
pub(crate) fn emit_inbound_wrapper(
    trait_def: &TypeDef,
    bridge_config: &TraitBridgeConfig,
    api: &ApiSurface,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
    error_type: &str,
    error_constructor: &str,
) -> String {
    let trait_name = &trait_def.name;
    let trait_argument = if error_constructor.contains("{trait}") {
        format!(", {:?}", bridge_config.trait_name)
    } else {
        String::new()
    };
    let trait_snake = heck::AsSnakeCase(trait_name.as_str()).to_string();
    let box_name = format!("Swift{trait_name}Box");
    let wrapper_name = format!("Swift{trait_name}Wrapper");

    let trait_path = if trait_def.rust_path.is_empty() {
        format!("{source_crate}::{trait_name}")
    } else {
        trait_def.rust_path.replace('-', "_")
    };

    let emit_plugin = has_plugin_super(bridge_config);
    let plugin_path = if emit_plugin {
        resolve_plugin_supertrait_path(api, bridge_config)
    } else {
        None
    };
    let is_function_param = bridge_config.bind_via == BridgeBinding::FunctionParam;

    // Shared default delegates expect the trait path and receiver to match the
    // emitted wrapper; fill fallbacks the raw IR may omit in tests/partial IR.
    let inputs = InboundBridgeInputs::new(
        trait_def,
        bridge_config,
        api,
        &trait_path,
        emit_plugin,
        plugin_path.as_deref(),
        is_function_param,
    );
    let generator = SwiftBridgeGenerator {
        forwardable_defaulted: &inputs.forwardable_defaulted,
    };
    let spec = build_bridge_spec(
        &inputs.bridge_config,
        &inputs.trait_def,
        source_crate,
        type_paths,
        &inputs.lifetime_type_names,
        error_type,
        error_constructor,
    );
    let forwarded_defaulted = forwarded_defaulted_names(is_function_param, &spec, &generator);

    let mut out = String::new();

    if emit_plugin {
        out.push_str(&crate::backends::swift::template_env::render(
            "inbound_wrapper_struct.rs.jinja",
            crate::alef_context! {
                trait_name => trait_name,
                wrapper_name => &wrapper_name,
                box_name => &box_name,
            },
        ));
    } else {
        out.push_str(&crate::backends::swift::template_env::render(
            "inbound_plain_wrapper_struct.rs.jinja",
            crate::alef_context! {
                trait_name => trait_name,
                wrapper_name => &wrapper_name,
                box_name => &box_name,
            },
        ));
        if trait_def
            .super_traits
            .iter()
            .any(|s| s == "Debug" || s.ends_with("::Debug"))
        {
            out.push_str(&crate::backends::swift::template_env::render(
                "inbound_plain_wrapper_debug.rs.jinja",
                crate::alef_context! {
                    wrapper_name => &wrapper_name,
                },
            ));
        }
    }

    if emit_plugin {
        if let Some(plugin_path) = plugin_path.as_deref() {
            out.push_str(&crate::backends::swift::template_env::render(
                "inbound_plugin_impl.rs.jinja",
                crate::alef_context! {
                    plugin_path => plugin_path,
                    wrapper_name => &wrapper_name,
                    result_type => result_type(source_crate, error_type, "()"),
                    trait_argument => &trait_argument,
                },
            ));
        } else {
            out.push_str(&crate::backends::swift::template_env::render(
                "inbound_plugin_path_compile_error.rs.jinja",
                crate::alef_context! {
                    trait_name => trait_name,
                },
            ));
        }
    }
    let _ = trait_snake;

    let has_async = trait_def.methods.iter().any(|m| m.is_async);
    out.push_str(&crate::backends::swift::template_env::render(
        "inbound_trait_impl_open.rs.jinja",
        crate::alef_context! {
            has_async => has_async,
            trait_path => &trait_path,
            wrapper_name => &wrapper_name,
        },
    ));
    // Compatibility gap: non-forwardable defaulted methods (e.g. `&mut self` or borrowed
    // returns) stay required on the Swift protocol and keep dispatching through their Swift
    // shim here, so previously valid host overrides are not silently dropped.
    for method in &trait_def.methods {
        emit_inbound_method_impl(
            &mut out,
            method,
            &trait_snake,
            &trait_argument,
            trait_name,
            source_crate,
            type_paths,
            error_type,
            emit_plugin,
            &inputs.lifetime_type_names,
            api,
            &forwarded_defaulted,
            &wrapper_name,
        );
    }
    out.push_str("}\n\n");

    let delegates = gen_bridge_default_delegates_for_wrapper(&spec, &generator, &wrapper_name);
    if !delegates.is_empty() {
        out.push_str(&delegates);
        out.push('\n');
    }

    if let Some(register_fn) = bridge_config.register_fn.as_deref()
        && let Some(registry_getter) = bridge_config.registry_getter.as_deref()
    {
        let extra_args = bridge_config
            .register_extra_args
            .as_deref()
            .map(|a| format!(", {a}"))
            .unwrap_or_default();
        out.push_str(&crate::backends::swift::template_env::render(
            "inbound_register_fn.rs.jinja",
            crate::alef_context! {
                trait_name => trait_name,
                register_fn => register_fn,
                box_name => &box_name,
                trait_path => &trait_path,
                wrapper_name => &wrapper_name,
                registry_getter => registry_getter,
                extra_args => &extra_args,
            },
        ));
    }

    let unregister_code = generator.gen_unregistration_fn(&spec);
    if !unregister_code.is_empty() {
        out.push_str(&unregister_code);
        out.push('\n');
    }

    let clear_code = generator.gen_clear_fn(&spec);
    if !clear_code.is_empty() {
        out.push_str(&clear_code);
        out.push('\n');
    }

    out
}

#[cfg(test)]
mod tests;

/// Normalized inputs for the shared spec/default-delegate builders: the raw IR may
/// omit a trait path or receiver in partial fixtures, so fill the same fallbacks the
/// emitted wrapper uses before computing forwarded defaulted methods.
struct InboundBridgeInputs {
    trait_def: TypeDef,
    bridge_config: TraitBridgeConfig,
    lifetime_type_names: HashSet<String>,
    forwardable_defaulted: HashSet<String>,
}

impl InboundBridgeInputs {
    #[allow(clippy::too_many_arguments)]
    fn new(
        trait_def: &TypeDef,
        bridge_config: &TraitBridgeConfig,
        api: &ApiSurface,
        trait_path: &str,
        emit_plugin: bool,
        plugin_path: Option<&str>,
        is_function_param: bool,
    ) -> Self {
        let mut normalized_trait_def = trait_def.clone();
        if normalized_trait_def.rust_path.is_empty() {
            normalized_trait_def.rust_path = trait_path.to_string();
        }
        for method in &mut normalized_trait_def.methods {
            if method.receiver.is_none() {
                method.receiver = Some(ReceiverKind::Ref);
            }
        }
        let lifetime_type_names: HashSet<String> = api
            .types
            .iter()
            .filter(|t| t.has_lifetime_params)
            .map(|t| t.name.clone())
            .collect();
        let mut normalized_config = bridge_config.clone();
        normalized_config.super_trait = if emit_plugin {
            plugin_path.map(str::to_string)
        } else {
            None
        };
        let forwardable_defaulted: HashSet<String> = if is_function_param {
            normalized_trait_def
                .methods
                .iter()
                .filter(|m| is_forwardable_defaulted_method(m))
                .map(|m| m.name.clone())
                .collect()
        } else {
            HashSet::new()
        };
        Self {
            trait_def: normalized_trait_def,
            bridge_config: normalized_config,
            lifetime_type_names,
            forwardable_defaulted,
        }
    }
}

fn forwarded_defaulted_names(
    is_function_param: bool,
    spec: &TraitBridgeSpec,
    generator: &SwiftBridgeGenerator<'_>,
) -> HashSet<String> {
    if !is_function_param {
        return HashSet::new();
    }
    forwarded_defaulted_methods(spec, generator)
        .into_iter()
        .map(|m| m.name.clone())
        .collect()
}

/// Resolve the Plugin super-trait path from explicit config or extracted IR.
///
/// A fully-qualified `super_trait` config value is authoritative. A simple `Plugin`
/// value is resolved from the IR so generated code follows the source crate's actual
/// module layout. Missing IR is intentionally left unresolved instead of assuming a
/// `{source_crate}::plugins::Plugin` convention.
fn resolve_plugin_supertrait_path(api: &ApiSurface, bridge_config: &TraitBridgeConfig) -> Option<String> {
    let super_trait = bridge_config.super_trait.as_deref()?;
    if super_trait.contains("::") {
        return Some(super_trait.replace('-', "_"));
    }

    api.types
        .iter()
        .find(|t| t.is_trait && t.name == super_trait && !t.rust_path.is_empty())
        .map(|t| t.rust_path.replace('-', "_"))
}

/// Build a [`TraitBridgeSpec`] from inbound-wrapper context so the
/// [`SwiftBridgeGenerator`] can be called without duplicating field extraction.
fn build_bridge_spec<'a>(
    bridge_config: &'a TraitBridgeConfig,
    trait_def: &'a TypeDef,
    source_crate: &'a str,
    type_paths: &std::collections::HashMap<String, String>,
    lifetime_type_names: &HashSet<String>,
    error_type: &str,
    error_constructor: &str,
) -> TraitBridgeSpec<'a> {
    TraitBridgeSpec {
        trait_def,
        bridge_config,
        core_import: source_crate,
        wrapper_prefix: "Swift",
        type_paths: type_paths.clone(),
        lifetime_type_names: lifetime_type_names.clone(),
        error_type: error_type.to_string(),
        error_constructor: error_constructor.to_string(),
    }
}

/// Emit the shared helper functions used by every inbound wrapper:
///
/// - `plugin_error_from_string` — converts a stringified Swift error into the source crate's
///   configured error type.
/// - `decode_inbound_envelope` — deserialises a JSON envelope (`{"ok": <value>}` /
///   `{"err": "<message>"}`) returned from a fallible Swift trait method into a Rust `Result`.
///
/// We carry fallible results across the FFI as a JSON envelope rather than swift-bridge's
/// native `Result<T, E>` because swift-bridge 0.1.59's `Result<RustString, RustString>`
/// codegen has a bug (`error[E0609]: no field 'ok_or_err' on type '*mut RustString'`).
/// JSON envelopes also gives us a uniform way to ferry typed Ok values without per-method
/// FFI plumbing.
pub(crate) fn emit_plugin_error_helper(source_crate: &str, error_type: &str, error_constructor: &str) -> String {
    let error_type_path = error_type_path(source_crate, error_type);
    let plugin_error_constructor = error_constructor
        .replace("{trait}", "alef_trait_name")
        .replace("{msg}", "message");
    crate::backends::swift::template_env::render(
        "plugin_error_helper.rs.jinja",
        crate::alef_context! {
            error_type_path => &error_type_path,
            plugin_error_constructor => &plugin_error_constructor,
            uses_trait_name => error_constructor.contains("{trait}"),
            redact_envelope => crate::codegen::secret_errors::has_secret_bearing_types(),
        },
    )
}
