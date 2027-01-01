//! PHP (ext-php-rs) specific trait bridge code generation.
//!
//! A plugin bridge holds a `callbacks::HostRef`, never a PHP value, so it is `Send + Sync`
//! and calls its object through the callback runtime.

use super::marshal::Marshal;
use crate::codegen::generators::trait_bridge::{BridgeOutput, TraitBridgeGenerator, TraitBridgeSpec, gen_bridge_all};
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{ApiSurface, MethodDef, TypeDef};
use std::collections::{HashMap, HashSet};

/// PHP-specific trait bridge generator.
pub struct PhpBridgeGenerator {
    /// Core crate import path (e.g., `"sample_core"`).
    pub core_import: String,
    /// Map of type name → fully-qualified Rust path for type references.
    pub type_paths: HashMap<String, String>,
    /// Error type name (e.g., `"SampleCrateError"`).
    pub error_type: String,
    /// Callback parameter types handed to PHP as the binding's own `#[php_class]` objects.
    pub struct_param_types: HashSet<String>,
    /// Callback return types PHP may answer with the binding's own `#[php_class]` objects.
    pub struct_return_types: HashSet<String>,
    /// Rust-defaulted trait methods the bridge forwards when the PHP object defines them.
    pub forwardable_defaulted: HashSet<String>,
}

impl PhpBridgeGenerator {
    fn method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec, call: &str, awaited: bool) -> String {
        let marshal = Marshal {
            type_paths: &self.type_paths,
            struct_params: &self.struct_param_types,
            struct_returns: &self.struct_return_types,
            context_type: None,
        };
        let args: Vec<String> = method.params.iter().map(|param| marshal.arg(param)).collect();
        let name = &method.name;
        let error_expr = spec.make_error_with_source(
            &format!("format!(\"Plugin '{{}}' method '{name}' failed: {{}}\", self.cached_name, error)"),
            "Some(Box::new(error) as Box<dyn std::error::Error + Send + Sync>)",
        );
        crate::backends::php::template_env::render(
            "bridge_method_body.jinja",
            crate::alef_context! {
                wrapper => spec.wrapper_name(),
                method_name => name,
                call => call,
                awaited => awaited,
                args => args,
                decode => marshal.decode(method),
                is_result_type => method.error_type.is_some(),
                error_expr => error_expr,
            },
        )
    }
}

impl TraitBridgeGenerator for PhpBridgeGenerator {
    fn gen_lifecycle_presence_check(&self, method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        Some(format!("self.inner.has(\"{}\")", method.name))
    }

    fn gen_method_presence_check(&self, method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        self.forwardable_defaulted
            .contains(&method.name)
            .then(|| format!("self.inner.has(\"{}\")", method.name))
    }

    fn foreign_object_type(&self) -> &str {
        "crate::callbacks::HostRef"
    }

    fn bridge_imports(&self) -> Vec<String> {
        vec!["std::sync::Arc".to_string()]
    }

    fn gen_sync_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        self.method_body(method, spec, "call", false)
    }

    fn gen_async_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        self.method_body(method, spec, "call_async", true)
    }

    fn gen_constructor(&self, spec: &TraitBridgeSpec) -> String {
        let mut methods: Vec<&str> = spec
            .trait_def
            .methods
            .iter()
            .map(|method| method.name.as_str())
            .collect();
        if spec.bridge_config.super_trait.is_some() {
            methods.extend(["name", "version", "initialize", "shutdown"]);
        }
        methods.sort_unstable();
        methods.dedup();
        crate::backends::php::template_env::render(
            "bridge_constructor.jinja",
            crate::alef_context! {
                wrapper => spec.wrapper_name(),
                methods => methods,
            },
        )
    }

    fn gen_unregistration_fn(&self, spec: &TraitBridgeSpec) -> String {
        spec.bridge_config
            .unregister_fn
            .as_deref()
            .map(|name| teardown_fn(spec, "bridge_unregister_fn.jinja", name, true))
            .unwrap_or_default()
    }

    fn gen_clear_fn(&self, spec: &TraitBridgeSpec) -> String {
        spec.bridge_config
            .clear_fn
            .as_deref()
            .map(|name| teardown_fn(spec, "bridge_clear_fn.jinja", name, true))
            .unwrap_or_default()
    }

    fn gen_registration_fn(&self, spec: &TraitBridgeSpec) -> String {
        let (Some(register_fn), Some(registry_getter)) = (
            spec.bridge_config.register_fn.as_deref(),
            spec.bridge_config.registry_getter.as_deref(),
        ) else {
            return String::new();
        };
        let mut required_methods: Vec<&str> = spec.required_methods().iter().map(|m| m.name.as_str()).collect();
        if spec.bridge_config.super_trait.is_some() {
            required_methods.splice(0..0, ["name", "version"]);
        }
        let extra_args = spec
            .bridge_config
            .register_extra_args
            .as_deref()
            .map(|args| format!(", {args}"))
            .unwrap_or_default();
        let unregister_path = spec
            .bridge_config
            .unregister_fn
            .as_deref()
            .map(|name| crate::codegen::generators::trait_bridge::host_function_path(spec, name));

        crate::backends::php::template_env::render(
            "bridge_registration_fn.jinja",
            crate::alef_context! {
                register_fn => register_fn,
                required_methods => required_methods,
                wrapper => spec.wrapper_name(),
                trait_name => &spec.trait_def.name,
                trait_path => spec.trait_path(),
                registry_getter => registry_getter,
                extra_args => &extra_args,
                unregister_path => unregister_path,
            },
        )
    }
}

/// An `unregister_*` or `clear_*` function. `callbacks` routes it through the callback runtime,
/// since removing a plugin runs its `shutdown()`.
fn teardown_fn(spec: &TraitBridgeSpec, template: &str, function: &str, callbacks: bool) -> String {
    let host_path = crate::codegen::generators::trait_bridge::host_function_path(spec, function);
    crate::backends::php::template_env::render(
        template,
        crate::alef_context! {
            function => function,
            host_path => host_path,
            trait_name => &spec.trait_def.name,
            callbacks => callbacks,
        },
    )
}

fn type_paths(api: &ApiSurface) -> HashMap<String, String> {
    api.types
        .iter()
        .map(|t| (t.name.clone(), t.rust_path.replace('-', "_")))
        .chain(
            api.enums
                .iter()
                .map(|e| (e.name.clone(), e.rust_path.replace('-', "_"))),
        )
        .chain(
            api.excluded_type_paths
                .iter()
                .map(|(name, path)| (name.clone(), path.replace('-', "_"))),
        )
        .collect()
}

/// Whether `bridge` is a visitor: callbacks with a context and a result, attached per call.
pub(crate) fn is_visitor_bridge(trait_type: &TypeDef, bridge: &TraitBridgeConfig) -> bool {
    bridge.type_alias.is_some()
        && bridge.register_fn.is_none()
        && bridge.super_trait.is_none()
        && bridge.context_type.is_some()
        && bridge.result_type.is_some()
        && trait_type.methods.iter().all(|m| m.has_default_impl)
}

/// Generate all trait bridge code for a given trait type and bridge config.
///
/// `error_constructor` may hold `{source}`, which receives the callback's error so the PHP
/// exception it carries can be rethrown.
pub fn gen_trait_bridge(
    trait_type: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    core_import: &str,
    error_type: &str,
    error_constructor: &str,
    api: &ApiSurface,
) -> BridgeOutput {
    let type_paths = type_paths(api);
    let lifetime_type_names: HashSet<String> = api
        .types
        .iter()
        .filter(|t| t.has_lifetime_params)
        .map(|t| t.name.clone())
        .collect();
    let spec = TraitBridgeSpec {
        trait_def: trait_type,
        bridge_config: bridge_cfg,
        core_import,
        wrapper_prefix: "Php",
        type_paths: type_paths.clone(),
        lifetime_type_names,
        error_type: error_type.to_string(),
        error_constructor: error_constructor.to_string(),
    };
    if bridge_cfg.php_callbacks_unsupported() {
        return gen_unsupported_lifecycle(&spec);
    }
    if is_visitor_bridge(trait_type, bridge_cfg) {
        return BridgeOutput {
            imports: Vec::new(),
            code: super::visitor::gen_visitor_bridge(&spec, api),
        };
    }
    let core_from_binding = crate::codegen::conversions::convertible_types(api);
    let generator = PhpBridgeGenerator {
        core_import: core_import.to_string(),
        type_paths,
        error_type: error_type.to_string(),
        struct_param_types: crate::codegen::generators::trait_bridge::native_marshalled_struct_params(trait_type, api),
        struct_return_types: crate::codegen::generators::trait_bridge::native_marshalled_struct_returns(
            trait_type, api,
        )
        .into_iter()
        .filter(|name| core_from_binding.contains(name.as_str()))
        .collect(),
        forwardable_defaulted: crate::codegen::generators::trait_bridge::forwardable_defaulted_method_names(
            trait_type, api,
        ),
    };
    gen_bridge_all(&spec, &generator)
}

fn gen_unsupported_lifecycle(spec: &TraitBridgeSpec) -> BridgeOutput {
    let bridge = spec.bridge_config;
    let mut blocks = Vec::new();
    if let Some(register_fn) = bridge.register_fn.as_deref() {
        blocks.push(crate::backends::php::template_env::render(
            "bridge_unsupported_register_fn.jinja",
            crate::alef_context! {
                register_fn => register_fn,
                trait_name => &bridge.trait_name,
            },
        ));
    }
    if let Some(unregister_fn) = bridge.unregister_fn.as_deref() {
        blocks.push(teardown_fn(spec, "bridge_unregister_fn.jinja", unregister_fn, false));
    }
    if let Some(clear_fn) = bridge.clear_fn.as_deref() {
        blocks.push(teardown_fn(spec, "bridge_clear_fn.jinja", clear_fn, false));
    }
    BridgeOutput {
        imports: Vec::new(),
        code: blocks.join("\n\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_check_emitted_only_for_forwardable_defaulted_methods() {
        let mut generator = PhpBridgeGenerator {
            core_import: "sample_core".to_string(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_string(),
            struct_param_types: HashSet::new(),
            struct_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
        };
        let trait_def = TypeDef {
            name: "OcrBackend".to_string(),
            rust_path: "sample_core::OcrBackend".to_string(),
            is_trait: true,
            is_opaque: true,
            ..Default::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: "OcrBackend".to_string(),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge,
            core_import: "sample_core",
            wrapper_prefix: "Php",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_string(),
            error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        };
        let method = MethodDef {
            name: "supports_table_detection".to_string(),
            has_default_impl: true,
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            ..Default::default()
        };
        assert!(generator.gen_method_presence_check(&method, &spec).is_none());
        generator
            .forwardable_defaulted
            .insert("supports_table_detection".to_string());
        let check = generator.gen_method_presence_check(&method, &spec).unwrap();
        assert_eq!(check, "self.inner.has(\"supports_table_detection\")");
    }
}
