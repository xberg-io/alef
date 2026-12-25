//! WebAssembly (wasm-bindgen) specific trait bridge code generation.
//!
//! Generates Rust wrapper structs that implement Rust traits by delegating
//! to JavaScript objects via `js_sys::Reflect` and `js_sys::Function`.

use crate::backends::wasm::gen_bindings::functions::ClassArgs;
use crate::backends::wasm::type_map::WasmMapper;
use crate::codegen::generators::trait_bridge::{
    BridgeOutput, TraitBridgeGenerator, TraitBridgeSpec, bridge_param_type as param_type, gen_bridge_all,
    to_camel_case, visitor_param_type,
};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{ApiSurface, MethodDef, PrimitiveType, TypeDef, TypeRef};
use std::collections::HashMap;

/// A JS host method returning a non-boolean primitive (e.g. `usize`, `u32`, `f64`) hands back
/// a real JS number, not a JSON-encoded string. The generic conversion path below reads the
/// result via `as_string()` + `serde_json::from_str`, which fails for a bare number and falls
/// through to the type's zero default — the same "degenerate zero" trap fixed for stub emission
/// elsewhere (`codegen::defaults`), but here it hits every host implementation, not just
/// generated stubs. `bool` already has its own `as_bool()` branch; this covers the rest. ~keep
fn is_numeric_primitive_return(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Primitive(p) if !matches!(p, PrimitiveType::Bool))
}

/// Find the first parameter index and bridge config where the parameter's named type
/// matches a trait bridge's `type_alias`.
///
/// Returns `None` when no bridge applies.
pub use crate::codegen::generators::trait_bridge::find_bridge_param;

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
        if let Some(options_type) = &bridge.options_type {
            for (idx, param) in func.params.iter().enumerate() {
                let matches = match &param.ty {
                    crate::core::ir::TypeRef::Named(n) => n == options_type,
                    crate::core::ir::TypeRef::Optional(inner) => {
                        if let crate::core::ir::TypeRef::Named(n) = inner.as_ref() {
                            n == options_type
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if matches {
                    return Some((idx, bridge));
                }
            }
        }
    }
    None
}

/// WASM-specific trait bridge generator.
/// Implements code generation for bridging JavaScript objects to Rust traits.
pub struct WasmBridgeGenerator {
    /// Core crate import path (e.g., `"sample_core"`).
    pub core_import: String,
    /// Map of type name → fully-qualified Rust path for type references.
    pub type_paths: HashMap<String, String>,
    /// Error type name (e.g., `"SampleCrateError"`).
    pub error_type: String,
    /// Set of type names that are enums (bare-string serialized).
    pub enum_names: std::collections::HashSet<String>,
    /// Rust-defaulted trait methods the bridge forwards to the host when the JS
    /// object defines them (per the shared `forwardable_defaulted_method_names`
    /// rule). Methods absent here keep the trait's Rust default unconditionally.
    pub forwardable_defaulted: std::collections::HashSet<String>,
    /// Opaque (handle) type names: a `&mut` opaque param is a handle, not a JSON write-back document.
    pub opaque_types: std::collections::HashSet<String>,
}

impl TraitBridgeGenerator for WasmBridgeGenerator {
    fn gen_lifecycle_presence_check(&self, method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        Some(format!(
            "js_sys::Reflect::get(&self.inner, &wasm_bindgen::JsValue::from_str(\"{}\")).map(|v| v.is_function()).unwrap_or(false)",
            method.name
        ))
    }

    fn gen_method_presence_check(&self, method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        self.forwardable_defaulted.contains(&method.name).then(|| {
            format!(
                "js_sys::Reflect::get(&self.inner, &wasm_bindgen::JsValue::from_str(\"{}\")).map(|v| v.is_function()).unwrap_or(false)",
                to_camel_case(&method.name)
            )
        })
    }

    fn foreign_object_type(&self) -> &str {
        "wasm_bindgen::JsValue"
    }

    /// WASM is single-threaded; trait futures must not require `Send`.
    fn async_trait_is_send(&self) -> bool {
        false
    }

    fn bridge_imports(&self) -> Vec<String> {
        vec![
            "wasm_bindgen::prelude::*".to_string(),
            "js_sys".to_string(),
            "std::sync::Arc".to_string(),
            "std::sync::Mutex".to_string(),
        ]
    }

    fn gen_sync_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        let name = &method.name;
        let js_name = to_camel_case(name);
        let has_error = method.error_type.is_some();
        let ret_ty = self.extract_ty(&method.return_type);

        let error_expr = spec.make_error(&format!(
            "format!(\"Method '{{}}' not found on JS object\", \"{name}\")"
        ));
        let error_get_method = spec.make_error(&format!("format!(\"Failed to get method '{{}}'\", \"{name}\")"));
        let error_dyn_into = spec.make_error(&format!("format!(\"Method '{{}}' is not a function\", \"{name}\")"));
        let error_apply = spec.make_error(&format!("format!(\"Failed to call method '{{}}'\", \"{name}\")"));
        let error_string_conv = spec.make_error("\"Expected string return\".to_string()");
        let error_result_conv = spec.make_error("\"Failed to convert result\".to_string()");
        let error_deser = spec.make_error("format!(\"Failed to deserialize result: {}\", e)");

        let params: Vec<String> = method
            .params
            .iter()
            .map(|p| build_wasm_arg(p, spec.bridge_config))
            .collect();

        let return_unit = matches!(method.return_type, TypeRef::Unit);
        let return_string = matches!(method.return_type, TypeRef::String);
        let return_bool = matches!(
            method.return_type,
            TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)
        );
        let return_enum = if let TypeRef::Named(type_name) = &method.return_type {
            self.enum_names.contains(type_name)
        } else {
            false
        };
        let return_number = is_numeric_primitive_return(&method.return_type);
        let writeback = crate::codegen::generators::trait_bridge::writeback_param(method, &self.opaque_types);
        let writeback_param = writeback.map(|p| p.name.clone());
        let writeback_ty = writeback.map(|p| self.extract_ty(&p.ty));
        let writeback_arg_index = writeback.and_then(|p| method.params.iter().position(|arg| arg.name == p.name));

        let ctx = crate::alef_context! {
            js_name => js_name,
            has_error => has_error,
            error_expr => error_expr,
            error_get_method => error_get_method,
            error_dyn_into => error_dyn_into,
            error_apply => error_apply,
            error_string_conv => error_string_conv,
            error_result_conv => error_result_conv,
            error_deser => error_deser,
            params => params,
            ret_ty => ret_ty,
            return_unit => return_unit,
            return_string => return_string,
            return_bool => return_bool,
            wrapper => spec.wrapper_name(),
            return_enum => return_enum,
            return_number => return_number,
            writeback_param => writeback_param,
            writeback_ty => writeback_ty,
            writeback_arg_index => writeback_arg_index,
            result_var => if writeback.is_some() { "__alef_js_result" } else { "result" },
        };
        crate::backends::wasm::template_env::render("gen_sync_method_body", ctx)
    }

    fn gen_async_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        // The #[async_trait] macro will wrap this body in a pinned future.
        let name = &method.name;
        let js_name = to_camel_case(name);
        let has_error = method.error_type.is_some();
        let ret_ty = self.extract_ty(&method.return_type);

        let error_expr = spec.make_error(&format!(
            "format!(\"Method '{{}}' not found on JS object\", \"{name}\")"
        ));
        let error_get_method = spec.make_error(&format!("format!(\"Failed to get method '{{}}'\", \"{name}\")"));
        let error_dyn_into = spec.make_error(&format!("format!(\"Method '{{}}' is not a function\", \"{name}\")"));
        let error_apply = spec.make_error(&format!("format!(\"Failed to call method '{{}}'\", \"{name}\")"));
        let error_promise = spec.make_error(&format!(
            "format!(\"Method '{{}}' did not return a Promise\", \"{name}\")"
        ));
        let error_promise_rejected = spec.make_error("format!(\"Promise rejected: {:?}\", e)");
        let error_string_conv = spec.make_error("\"Expected string return\".to_string()");
        let error_result_conv = spec.make_error("\"Failed to convert result\".to_string()");
        let error_deser = spec.make_error("format!(\"Failed to deserialize result: {}\", e)");

        let params: Vec<String> = method
            .params
            .iter()
            .map(|p| build_wasm_arg(p, spec.bridge_config))
            .collect();

        let return_unit = matches!(method.return_type, TypeRef::Unit);
        let return_string = matches!(method.return_type, TypeRef::String);
        let return_bool = matches!(
            method.return_type,
            TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)
        );
        let return_enum = if let TypeRef::Named(type_name) = &method.return_type {
            self.enum_names.contains(type_name)
        } else {
            false
        };
        let return_number = is_numeric_primitive_return(&method.return_type);
        let writeback = crate::codegen::generators::trait_bridge::writeback_param(method, &self.opaque_types);
        let writeback_param = writeback.map(|p| p.name.clone());
        let writeback_ty = writeback.map(|p| self.extract_ty(&p.ty));
        let writeback_arg_index = writeback.and_then(|p| method.params.iter().position(|arg| arg.name == p.name));

        let ctx = crate::alef_context! {
            js_name => js_name,
            has_error => has_error,
            error_expr => error_expr,
            error_get_method => error_get_method,
            error_dyn_into => error_dyn_into,
            error_apply => error_apply,
            error_promise => error_promise,
            error_promise_rejected => error_promise_rejected,
            error_string_conv => error_string_conv,
            error_result_conv => error_result_conv,
            error_deser => error_deser,
            params => params,
            ret_ty => ret_ty,
            return_unit => return_unit,
            return_string => return_string,
            return_bool => return_bool,
            return_enum => return_enum,
            return_number => return_number,
            writeback_param => writeback_param,
            writeback_ty => writeback_ty,
            writeback_arg_index => writeback_arg_index,
            result_var => if writeback.is_some() { "__alef_js_result" } else { "result" },
        };
        crate::backends::wasm::template_env::render("gen_async_method_body", ctx)
    }

    fn gen_constructor(&self, spec: &TraitBridgeSpec) -> String {
        let wrapper = spec.wrapper_name();
        let required_methods: Vec<_> = spec
            .required_methods()
            .iter()
            .map(|m| {
                crate::alef_context! {
                    name => m.name.clone(),
                    js_name => to_camel_case(&m.name),
                }
            })
            .collect();
        let ctx = crate::alef_context! {
            wrapper => wrapper,
            required_methods => required_methods,
        };
        crate::backends::wasm::template_env::render("gen_constructor", ctx)
    }

    fn gen_unregistration_fn(&self, spec: &TraitBridgeSpec) -> String {
        let Some(unregister_fn) = spec.bridge_config.unregister_fn.as_deref() else {
            return String::new();
        };
        let host_path = crate::codegen::generators::trait_bridge::host_function_path(spec, unregister_fn);
        let camel = to_camel_case(unregister_fn);
        let ctx = crate::alef_context! {
            camel => camel.clone(),
            unregister_fn => unregister_fn.to_string(),
            host_path => host_path,
        };
        crate::backends::wasm::template_env::render("gen_unregistration_fn", ctx)
    }

    fn gen_clear_fn(&self, spec: &TraitBridgeSpec) -> String {
        let Some(clear_fn) = spec.bridge_config.clear_fn.as_deref() else {
            return String::new();
        };
        let host_path = crate::codegen::generators::trait_bridge::host_function_path(spec, clear_fn);
        let camel = to_camel_case(clear_fn);
        let ctx = crate::alef_context! {
            camel => camel.clone(),
            clear_fn => clear_fn.to_string(),
            host_path => host_path,
        };
        crate::backends::wasm::template_env::render("gen_clear_fn", ctx)
    }

    fn gen_registration_fn(&self, spec: &TraitBridgeSpec) -> String {
        let Some(register_fn) = spec.bridge_config.register_fn.as_deref() else {
            return String::new();
        };
        let Some(registry_getter) = spec.bridge_config.registry_getter.as_deref() else {
            return String::new();
        };
        let wrapper = spec.wrapper_name();
        let trait_path = spec.trait_path();

        let camel = to_camel_case(register_fn);
        let required_methods: Vec<_> = spec
            .required_methods()
            .iter()
            .map(|m| {
                crate::alef_context! {
                    js_name => to_camel_case(&m.name),
                }
            })
            .collect();
        let extra = spec
            .bridge_config
            .register_extra_args
            .as_deref()
            .map(|a| format!(", {a}"))
            .unwrap_or_default();

        let ctx = crate::alef_context! {
            camel => camel,
            register_fn => register_fn.to_string(),
            required_methods => required_methods,
            wrapper => wrapper,
            trait_path => trait_path,
            registry_getter => registry_getter.to_string(),
            extra => extra,
        };
        crate::backends::wasm::template_env::render("gen_registration_fn", ctx)
    }
}

impl WasmBridgeGenerator {
    /// Extract the Rust type that corresponds to a TypeRef.
    fn extract_ty(&self, ty: &TypeRef) -> String {
        match ty {
            TypeRef::Primitive(p) => self.prim(p).to_string(),
            TypeRef::String => "String".into(),
            TypeRef::Path | TypeRef::Char => "String".into(),
            TypeRef::Bytes => "Vec<u8>".into(),
            TypeRef::Vec(inner) => format!("Vec<{}>", self.extract_ty(inner)),
            TypeRef::Optional(inner) => format!("Option<{}>", self.extract_ty(inner)),
            TypeRef::Named(name) => self
                .type_paths
                .get(name.as_str())
                .map(|p| p.replace('-', "_"))
                .unwrap_or_else(|| format!("{}::{}", self.core_import, name)),
            TypeRef::Unit => "()".into(),
            TypeRef::Map(k, v) => format!(
                "std::collections::HashMap<{}, {}>",
                self.extract_ty(k),
                self.extract_ty(v)
            ),
            TypeRef::Json => "String".into(),
            TypeRef::Duration => "u64".into(),
        }
    }

    /// Get the Rust string representation of a primitive type.
    fn prim(&self, p: &crate::core::ir::PrimitiveType) -> &'static str {
        use crate::core::ir::PrimitiveType::*;
        match p {
            Bool => "bool",
            U8 => "u8",
            U16 => "u16",
            U32 => "u32",
            U64 => "u64",
            I8 => "i8",
            I16 => "i16",
            I32 => "i32",
            I64 => "i64",
            F32 => "f32",
            F64 => "f64",
            Usize => "usize",
            Isize => "isize",
        }
    }
}

/// Generate all trait bridge code for a given trait type and bridge config.
/// The trait-bridge generator without a lazy visitor-context accessor.
///
/// Kept public for the integration tests that exercise one bridge in isolation; the backend
/// itself calls [`gen_trait_bridge_with_accessor`] so a configured accessor reaches the bridge.
pub fn gen_trait_bridge(
    trait_type: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    core_import: &str,
    error_type: &str,
    error_constructor: &str,
    api: &ApiSurface,
) -> anyhow::Result<BridgeOutput> {
    gen_trait_bridge_with_accessor(
        trait_type,
        bridge_cfg,
        core_import,
        error_type,
        error_constructor,
        api,
        None,
    )
}

pub(crate) fn gen_trait_bridge_with_accessor(
    trait_type: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    core_import: &str,
    error_type: &str,
    error_constructor: &str,
    api: &ApiSurface,
    accessor: Option<&crate::codegen::visitor_accessor::VisitorAccessorSpec>,
) -> anyhow::Result<BridgeOutput> {
    let type_paths: HashMap<String, String> = api
        .types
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
        .collect();

    let is_visitor_bridge = bridge_cfg.type_alias.is_some()
        && bridge_cfg.register_fn.is_none()
        && bridge_cfg.super_trait.is_none()
        && trait_type.methods.iter().all(|m| m.has_default_impl);

    let bridge = if is_visitor_bridge {
        let mut out = String::with_capacity(8192);
        let struct_name = crate::codegen::generators::trait_bridge::bridge_wrapper_name("Wasm", bridge_cfg);
        let trait_path = trait_type.rust_path.replace('-', "_");
        gen_visitor_bridge(
            &mut out,
            trait_type,
            bridge_cfg,
            &struct_name,
            &trait_path,
            core_import,
            &type_paths,
            api,
            accessor,
        )?;
        BridgeOutput {
            imports: vec![],
            code: out,
        }
    } else {
        let enum_names: std::collections::HashSet<String> = api.enums.iter().map(|e| e.name.clone()).collect();
        let forwardable_defaulted =
            crate::codegen::generators::trait_bridge::forwardable_defaulted_method_names(trait_type, api);
        let generator = WasmBridgeGenerator {
            core_import: core_import.to_string(),
            type_paths: type_paths.clone(),
            error_type: error_type.to_string(),
            enum_names,
            forwardable_defaulted,
            opaque_types: api
                .types
                .iter()
                .filter(|t| t.is_opaque)
                .map(|t| t.name.clone())
                .collect(),
        };
        let lifetime_type_names: std::collections::HashSet<String> = api
            .types
            .iter()
            .filter(|t| t.has_lifetime_params)
            .map(|t| t.name.clone())
            .collect();
        let spec = TraitBridgeSpec {
            trait_def: trait_type,
            bridge_config: bridge_cfg,
            core_import,
            wrapper_prefix: "Wasm",
            type_paths,
            lifetime_type_names,
            error_type: error_type.to_string(),
            error_constructor: error_constructor.to_string(),
        };
        gen_bridge_all(&spec, &generator)
    };

    // `#[cfg_attr(not(target_arch = "wasm32"), async_trait)]`, so on host targets the
    let mod_name = wasm_bridge_module_name(bridge_cfg);
    let gated = format!(
        "#[cfg(target_arch = \"wasm32\")]\nmod {mod_name} {{\n    use super::*;\n\n{body}\n}}\n#[cfg(target_arch = \"wasm32\")]\npub use {mod_name}::*;",
        mod_name = mod_name,
        body = bridge.code,
    );

    Ok(BridgeOutput {
        imports: bridge.imports,
        code: gated,
    })
}

/// Generate a visitor-style bridge wrapping a `wasm_bindgen::JsValue` object.
///
/// Every trait method checks if the JS object has a matching camelCase property,
/// then calls it via `js_sys::Reflect` and maps the return value to the configured result enum.
#[allow(clippy::too_many_arguments)]
fn gen_visitor_bridge(
    out: &mut String,
    trait_type: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    struct_name: &str,
    trait_path: &str,
    core_crate: &str,
    type_paths: &HashMap<String, String>,
    api: &ApiSurface,
    accessor: Option<&crate::codegen::visitor_accessor::VisitorAccessorSpec>,
) -> anyhow::Result<()> {
    let result_metadata = crate::codegen::visitor_result::required_visitor_result_metadata(api, bridge_cfg)?;
    let context_helper = crate::codegen::visitor_context::visitor_context_helper_excluding(
        api,
        bridge_cfg,
        core_crate,
        crate::codegen::visitor_context::VisitorContextBackend::Wasm,
        accessor.map(crate::codegen::visitor_accessor::VisitorAccessorSpec::method),
    )?;
    let (accessor_lines, scope_lines) = match accessor {
        Some(spec) => accessor_support(spec, &context_helper.type_path),
        None => (String::new(), String::new()),
    };
    let methods: Vec<_> = crate::codegen::generators::trait_bridge::visitor_callback_methods(trait_type, bridge_cfg)
        .into_iter()
        .map(|method| {
            let mut method_out = String::new();
            gen_visitor_method_wasm(
                &mut method_out,
                method,
                bridge_cfg,
                type_paths,
                &result_metadata,
                accessor,
            );
            crate::alef_context! {
                code => method_out,
            }
        })
        .collect();

    let ctx = crate::alef_context! {
        core_crate => core_crate.to_string(),
        context_type_path => context_helper.type_path,
        context_field_lines => context_helper.field_lines,
        accessor_lines => accessor_lines,
        scope_lines => scope_lines,
        struct_name => struct_name.to_string(),
        trait_path => trait_path.to_string(),
        methods => methods,
    };
    let rendered = crate::backends::wasm::template_env::render("gen_visitor_bridge", ctx);
    out.push_str(&rendered);
    out.push('\n');
    Ok(())
}

/// The generated getter and its callback-scoped reader (ADR 0019's WebAssembly port).
///
/// The JS accessor is a bound function: the base Rust closure takes the borrowed context's
/// address as its first argument, and binding it per context object supplies that argument when
/// the host reads `ctx.attributes`. That keeps `ctx.attributes` a property, avoids a closure per
/// object, and leaves a saved context reading `undefined` after its callback has returned.
fn accessor_support(spec: &crate::codegen::visitor_accessor::VisitorAccessorSpec, core_type: &str) -> (String, String) {
    let ident = spec.ident();
    let method = spec.method();
    let scope = format!("ALEF_VISITOR_SCOPE_{}", ident.to_ascii_uppercase());
    let getter = format!("ALEF_VISITOR_GETTER_{}", ident.to_ascii_uppercase());
    let runtime = crate::codegen::visitor_accessor::SCOPE_RUNTIME;
    let accessor_lines = format!(
        r#"    let __alef_accessor_id = ctx as *const {core_type} as usize;
    let __alef_getter: js_sys::Function = {getter}.with(|getter| {{
        let base: js_sys::Function = getter.as_ref().clone().unchecked_into();
        base.bind1(&wasm_bindgen::JsValue::UNDEFINED, &wasm_bindgen::JsValue::from_f64(__alef_accessor_id as f64))
            .unchecked_into()
    }});
    let __alef_descriptor = js_sys::Object::new();
    js_sys::Reflect::set(&__alef_descriptor, &wasm_bindgen::JsValue::from_str("get"), __alef_getter.as_ref()).ok();
    js_sys::Reflect::set(&__alef_descriptor, &wasm_bindgen::JsValue::from_str("enumerable"), &wasm_bindgen::JsValue::TRUE).ok();
    js_sys::Object::define_property(&obj, &wasm_bindgen::JsValue::from_str("{method}"), &__alef_descriptor);"#
    );
    let scope_lines = format!(
        r#"
mod alef_visitor_scope_{ident} {{
{runtime}
}}

std::thread_local! {{
    static {scope}: alef_visitor_scope_{ident}::CallbackAccessorScope<std::collections::HashMap<String, String>> =
        const {{ alef_visitor_scope_{ident}::CallbackAccessorScope::new() }};
    static {getter}: wasm_bindgen::closure::Closure<dyn Fn(f64) -> wasm_bindgen::JsValue> =
        wasm_bindgen::closure::Closure::wrap(Box::new(|id: f64| {{
            match {scope}.with(|scope| scope.read(id as usize)) {{
                Some(map) => serde_wasm_bindgen::to_value(&map).unwrap_or(wasm_bindgen::JsValue::NULL),
                None => wasm_bindgen::JsValue::UNDEFINED,
            }}
        }}) as Box<dyn Fn(f64) -> wasm_bindgen::JsValue>);
}}

fn alef_call_with_scope_{ident}<R>(ctx: &{core_type}, call: impl FnOnce() -> R) -> R {{
    alef_visitor_scope_{ident}::CallbackAccessorScope::with(
        &{scope},
        ctx as *const {core_type} as usize,
        || ctx.{method}().iter().map(|(key, value)| (key.clone(), value.clone())).collect(),
        call,
    )
}}"#
    );
    (accessor_lines, scope_lines)
}

/// Generate a single visitor method that checks for a camelCase JS property and calls it.
fn gen_visitor_method_wasm(
    out: &mut String,
    method: &MethodDef,
    bridge_cfg: &TraitBridgeConfig,
    type_paths: &HashMap<String, String>,
    result_metadata: &crate::codegen::visitor_result::VisitorResultMetadata,
    accessor: Option<&crate::codegen::visitor_accessor::VisitorAccessorSpec>,
) {
    let name = &method.name;
    let js_name = to_camel_case(name);

    let mut sig_parts = vec!["&mut self".to_string()];
    for p in &method.params {
        let ty_str = visitor_param_type(&p.ty, p.is_ref, p.optional, type_paths);
        sig_parts.push(format!("{}: {}", p.name, ty_str));
    }
    let sig = sig_parts.join(", ");

    let ret_ty = match &method.return_type {
        TypeRef::Named(n) => type_paths
            .get(n.as_str())
            .map(|p| p.replace('-', "_"))
            .unwrap_or_else(|| n.clone()),
        other => param_type(other, "", false, type_paths),
    };

    let params: Vec<String> = method.params.iter().map(|p| build_wasm_arg(p, bridge_cfg)).collect();
    let (scope_call_prefix, scope_call_suffix) = match accessor {
        Some(spec) => match method
            .params
            .iter()
            .find(|p| matches!(&p.ty, TypeRef::Named(n) if Some(n.as_str()) == bridge_cfg.context_type.as_deref()))
        {
            Some(param) => {
                let borrow = if param.is_ref {
                    param.name.clone()
                } else {
                    format!("&{}", param.name)
                };
                (
                    format!("alef_call_with_scope_{}({borrow}, || ", spec.ident()),
                    ")".to_string(),
                )
            }
            None => (String::new(), String::new()),
        },
        None => (String::new(), String::new()),
    };

    let ctx = crate::alef_context! {
        name => name.clone(),
        sig => sig,
        ret_ty => ret_ty.clone(),
        default_result_expr => crate::codegen::visitor_result::default_result_expr(&ret_ty, result_metadata),
        unknown_string_result_expr => crate::codegen::visitor_result::unknown_string_result_expr(
            &ret_ty,
            result_metadata,
            "s",
        ),
        unit_result_variants => crate::codegen::visitor_result::variant_contexts(&result_metadata.unit_variants),
        payload_result_variants => crate::codegen::visitor_result::variant_contexts(
            &result_metadata.string_payload_variants,
        ),
        js_name => js_name,
        params => params,
        scope_call_prefix => scope_call_prefix,
        scope_call_suffix => scope_call_suffix,
    };
    let rendered = crate::backends::wasm::template_env::render("gen_visitor_method_wasm", ctx);
    let indented = rendered
        .lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("    {}", line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    out.push_str(&indented);
    out.push('\n');
}

/// Build a single wasm arg expression for a visitor method parameter.
fn build_wasm_arg(p: &crate::core::ir::ParamDef, bridge_cfg: &TraitBridgeConfig) -> String {
    if let TypeRef::Named(n) = &p.ty
        && Some(n.as_str()) == bridge_cfg.context_type.as_deref()
    {
        return format!("nodecontext_to_js_value({}{})", if p.is_ref { "" } else { "&" }, p.name);
    }
    if p.optional && matches!(&p.ty, TypeRef::String) && p.is_ref {
        return format!(
            "match {} {{ Some(s) => wasm_bindgen::JsValue::from_str(s), None => wasm_bindgen::JsValue::null() }}",
            p.name
        );
    }
    if matches!(&p.ty, TypeRef::String) && p.is_ref {
        return format!("wasm_bindgen::JsValue::from_str({})", p.name);
    }
    if matches!(&p.ty, TypeRef::String) {
        return format!("wasm_bindgen::JsValue::from_str({}.as_str())", p.name);
    }
    if matches!(&p.ty, TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)) {
        return format!("wasm_bindgen::JsValue::from_bool({})", p.name);
    }
    if matches!(&p.ty, TypeRef::Bytes) {
        let deref = if p.is_ref { "" } else { ".as_slice()" };
        return format!("js_sys::Uint8Array::from({}{}).into()", p.name, deref);
    }
    let borrow = if p.is_ref { "" } else { "&" };
    format!(
        "serde_wasm_bindgen::to_value({}{}).unwrap_or(wasm_bindgen::JsValue::NULL)",
        borrow, p.name
    )
}

/// Generate a WASM free function that has one parameter replaced by
/// `wasm_bindgen::JsValue` (a trait bridge).
#[allow(clippy::too_many_arguments)]
pub fn gen_bridge_function(
    api: &ApiSurface,
    func: &crate::core::ir::FunctionDef,
    bridge_param_idx: usize,
    bridge_cfg: &TraitBridgeConfig,
    mapper: &WasmMapper,
    opaque_types: &ahash::AHashSet<String>,
    core_import: &str,
    prefix: &str,
) -> String {
    use crate::core::ir::TypeRef;

    let struct_name = crate::codegen::generators::trait_bridge::bridge_wrapper_name("Wasm", bridge_cfg);
    let handle_path = crate::codegen::generators::trait_bridge::bridge_handle_path(api, bridge_cfg, core_import);
    let param_name = &func.params[bridge_param_idx].name;
    let bridge_param = &func.params[bridge_param_idx];
    let is_optional = bridge_param.optional || matches!(&bridge_param.ty, TypeRef::Optional(_));

    let mut class_args = ClassArgs::new(opaque_types, mapper);
    let mut sig_parts = Vec::new();
    for (idx, p) in func.params.iter().enumerate() {
        if idx == bridge_param_idx {
            if is_optional {
                sig_parts.push(format!("{}: Option<wasm_bindgen::JsValue>", p.name));
            } else {
                sig_parts.push(format!("{}: wasm_bindgen::JsValue", p.name));
            }
        } else {
            let promoted = idx > bridge_param_idx || func.params[..idx].iter().any(|pp| pp.optional);
            let ty = class_args.signature_type(p, p.optional || promoted, true);
            sig_parts.push(format!("{}: {}", p.name, ty));
        }
    }

    let params_str = sig_parts.join(", ");
    let return_type = mapper.map_type(&func.return_type);
    let ret = mapper.wrap_return(&return_type, func.error_type.is_some());

    let err_conv = ".map_err(alef_wasm_err)";

    let bridge_wrap = if is_optional {
        format!(
            "let {param_name} = {param_name}.map(|v| {{\n        \
             let bridge = {struct_name}::new(v);\n        \
             std::sync::Arc::new(std::sync::Mutex::new(bridge)) as {handle_path}\n    \
             }});"
        )
    } else {
        format!(
            "let {param_name} = {{\n        \
             let bridge = {struct_name}::new({param_name});\n        \
             std::sync::Arc::new(std::sync::Mutex::new(bridge)) as {handle_path}\n    \
             }};"
        )
    };

    let serde_bindings: String = func
        .params
        .iter()
        .enumerate()
        .filter(|(idx, p)| {
            if *idx == bridge_param_idx {
                return false;
            }
            let named = match &p.ty {
                TypeRef::Named(n) => Some(n.as_str()),
                TypeRef::Optional(inner) => {
                    if let TypeRef::Named(n) = inner.as_ref() {
                        Some(n.as_str())
                    } else {
                        None
                    }
                }
                _ => None,
            };
            named.is_some_and(|n| !opaque_types.contains(n))
        })
        .map(|(_, p)| {
            let name = &p.name;
            let core_path = format!(
                "{core_import}::{}",
                match &p.ty {
                    TypeRef::Named(n) => n.clone(),
                    TypeRef::Optional(inner) =>
                        if let TypeRef::Named(n) = inner.as_ref() {
                            n.clone()
                        } else {
                            String::new()
                        },
                    _ => String::new(),
                }
            );
            // `{core}::from({name})` is only valid when the mapper gave `{name}` a binding
            // wrapper that converts into the core type. A `type_overrides` entry can map the
            // same `TypeRef::Named` to the opaque `JsValue`, which no core type implements
            // `From` for, making the conversion an E0277 — serde is the bridge there. ~keep
            let mapped_inner = match &p.ty {
                TypeRef::Optional(inner) => mapper.map_type(inner),
                other => mapper.map_type(other),
            };
            if crate::codegen::shared::maps_to_js_value(&mapped_inner) {
                if p.optional || matches!(&p.ty, TypeRef::Optional(_)) {
                    format!(
                        "let {name}_core: Option<{core_path}> = {name}.and_then(|v| serde_wasm_bindgen::from_value(v).ok());\n    "
                    )
                } else {
                    format!(
                        "let {name}_core: {core_path} = serde_wasm_bindgen::from_value({name}).unwrap_or_default();\n    "
                    )
                }
            } else if p.optional || matches!(&p.ty, TypeRef::Optional(_)) {
                format!("let {name}_core: Option<{core_path}> = {name}.map({core_path}::from);\n    ")
            } else {
                format!("let {name}_core: {core_path} = {core_path}::from({name});\n    ")
            }
        })
        .collect();

    let call_args: Vec<String> = func
        .params
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            if idx == bridge_param_idx {
                return p.name.clone();
            }
            match &p.ty {
                TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                    if p.optional {
                        crate::codegen::generators::binding_helpers::opaque_optional_arg(&p.name, p)
                    } else {
                        format!("&{}.inner", p.name)
                    }
                }
                TypeRef::Named(_) => format!("{}_core", p.name),
                TypeRef::Optional(inner) => {
                    if let TypeRef::Named(n) = inner.as_ref() {
                        if opaque_types.contains(n.as_str()) {
                            crate::codegen::generators::binding_helpers::opaque_optional_arg(&p.name, p)
                        } else {
                            format!("{}_core", p.name)
                        }
                    } else {
                        p.name.clone()
                    }
                }
                TypeRef::String | TypeRef::Char => {
                    if p.is_ref {
                        format!("&{}", p.name)
                    } else {
                        p.name.clone()
                    }
                }
                _ => p.name.clone(),
            }
        })
        .collect();
    let call_args_str = call_args.join(", ");

    let core_fn_path = {
        let path = func.rust_path.replace('-', "_");
        if path.starts_with(core_import) {
            path
        } else {
            format!("{core_import}::{}", func.name)
        }
    };
    let core_call = format!("{core_fn_path}({call_args_str})");

    let return_wrap = match &func.return_type {
        TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
            format!("{prefix}{name} {{ inner: std::sync::Arc::new(val) }}")
        }
        // The declared return type is `return_type` — whatever the mapper rendered — so the
        // conversion has to match that, not the `TypeRef`. `JsValue` has no `From<CoreType>`,
        // so `.into()` would be an E0277 against the very signature emitted above. ~keep
        TypeRef::Named(_) if crate::codegen::shared::maps_to_js_value(&return_type) => {
            "serde_wasm_bindgen::to_value(&val).unwrap_or(wasm_bindgen::JsValue::NULL)".to_string()
        }
        TypeRef::Named(_) => "val.into()".to_string(),
        TypeRef::String | TypeRef::Bytes => "val.into()".to_string(),
        _ => "val".to_string(),
    };

    let js_name = to_camel_case(&func.name);
    let js_name_attr = if js_name != func.name {
        format!("(js_name = \"{}\")", js_name)
    } else {
        String::new()
    };

    let body = if func.error_type.is_some() {
        if return_wrap == "val" {
            format!("{bridge_wrap}\n    {serde_bindings}{core_call}{err_conv}")
        } else {
            format!("{bridge_wrap}\n    {serde_bindings}{core_call}.map(|val| {return_wrap}){err_conv}")
        }
    } else {
        format!("{bridge_wrap}\n    {serde_bindings}{core_call}")
    };

    let func_name = &func.name;
    let has_error = func.error_type.is_some();
    let (body, ret) = class_args.apply(body, ret);

    let ctx = crate::alef_context! {
        func_name => func_name.clone(),
        params_str => params_str,
        ret => ret,
        body => body,
        has_error => has_error,
        js_name_attr => js_name_attr,
    };
    crate::backends::wasm::template_env::render("gen_bridge_function", ctx)
}

/// Generate a wrapper function for options-field binding (bridge visitor injection).
/// This function accepts the bridge object as a separate parameter, wraps it as the configured handle,
/// injects it into the options struct, and calls the core function.
#[allow(clippy::too_many_arguments)]
pub fn gen_options_field_bridge_function(
    api: &ApiSurface,
    func: &crate::core::ir::FunctionDef,
    options_param_idx: usize,
    bridge_cfg: &TraitBridgeConfig,
    mapper: &WasmMapper,
    opaque_types: &ahash::AHashSet<String>,
    exclude_types: &[String],
    core_import: &str,
    prefix: &str,
) -> String {
    use crate::core::ir::TypeRef;

    let struct_name = crate::codegen::generators::trait_bridge::bridge_wrapper_name("Wasm", bridge_cfg);
    let handle_path = crate::codegen::generators::trait_bridge::bridge_handle_path(api, bridge_cfg, core_import);
    let options_param = &func.params[options_param_idx];
    let options_name = &options_param.name;

    let ir_param_optional = matches!(&options_param.ty, TypeRef::Optional(_));

    let visitor_kwarg = bridge_cfg.param_name.as_deref().unwrap_or("visitor");
    let field_name = bridge_cfg.resolved_options_field().unwrap_or(visitor_kwarg);
    let options_type = bridge_cfg
        .options_type
        .as_deref()
        .unwrap_or_else(|| match &options_param.ty {
            TypeRef::Named(name) => name.as_str(),
            TypeRef::Optional(inner) => match inner.as_ref() {
                TypeRef::Named(name) => name.as_str(),
                _ => "Options",
            },
            _ => "Options",
        });
    let options_path = format!("{core_import}::{options_type}");

    let mut class_args = ClassArgs::new(opaque_types, mapper);
    let params_str = {
        let mut sig_parts = vec![];
        for (i, p) in func.params.iter().enumerate() {
            let optional = i == options_param_idx && !ir_param_optional;
            let ty = class_args.signature_type(p, optional, true);
            sig_parts.push(format!("{}: {ty}", p.name));
        }
        sig_parts.push(format!("{visitor_kwarg}: Option<wasm_bindgen::JsValue>"));
        sig_parts.join(", ")
    };

    let return_type = mapper.map_type(&func.return_type);
    let ret = mapper.wrap_return(&return_type, func.error_type.is_some());

    let err_conv = func.error_type.as_deref().map_or_else(String::new, |error_type| {
        let normalized = error_type.replace('-', "_");
        api.errors
            .iter()
            .find(|error| {
                !error.binding_excluded
                    && !exclude_types.contains(&error.name)
                    && (error.name == normalized
                        || error.rust_path.replace('-', "_") == normalized
                        || (!error.original_rust_path.is_empty()
                            && error.original_rust_path.replace('-', "_") == normalized))
            })
            .map_or_else(
                || ".map_err(|e| wasm_bindgen::JsError::new(&e.to_string()).into())".to_string(),
                |error| format!(".map_err({})", crate::codegen::error_gen::wasm_converter_fn_name(error)),
            )
    });

    let call_args: String = func
        .params
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            if idx == options_param_idx {
                format!("{options_name}_core")
            } else {
                match &p.ty {
                    TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                        if p.optional {
                            crate::codegen::generators::binding_helpers::opaque_optional_arg(&p.name, p)
                        } else {
                            format!("&{}.inner", p.name)
                        }
                    }
                    // `.into()` reaches the core type only from a binding wrapper. When the
                    // mapper rendered this parameter as the opaque `JsValue` no such impl
                    // exists (E0277), so the value crosses back through serde. ~keep
                    TypeRef::Named(_) if crate::codegen::shared::maps_to_js_value(&mapper.map_type(&p.ty)) => {
                        format!("serde_wasm_bindgen::from_value({}).unwrap_or_default()", p.name)
                    }
                    TypeRef::Named(_) => format!("{}.into()", p.name),
                    TypeRef::Optional(inner) => {
                        if let TypeRef::Named(n) = inner.as_ref() {
                            if opaque_types.contains(n.as_str()) {
                                crate::codegen::generators::binding_helpers::opaque_optional_arg(&p.name, p)
                            } else if crate::codegen::shared::maps_to_js_value(&mapper.map_type(inner)) {
                                format!("{}.and_then(|v| serde_wasm_bindgen::from_value(v).ok())", p.name)
                            } else {
                                format!("{}.map(Into::into)", p.name)
                            }
                        } else {
                            p.name.clone()
                        }
                    }
                    TypeRef::String | TypeRef::Char => {
                        if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.clone()
                        }
                    }
                    _ => p.name.clone(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let core_fn_path = {
        let path = func.rust_path.replace('-', "_");
        if path.starts_with(core_import) {
            path
        } else {
            format!("{core_import}::{}", func.name)
        }
    };
    let core_call = format!("{core_fn_path}({call_args})");

    let return_wrap = match &func.return_type {
        TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
            format!("{prefix}{name} {{ inner: std::sync::Arc::new(val) }}")
        }
        // Same rule as `gen_bridge_function`: the mapper's rendering of the return type, not the
        // `TypeRef`, decides whether `.into()` exists. ~keep
        TypeRef::Named(_) if crate::codegen::shared::maps_to_js_value(&return_type) => {
            "serde_wasm_bindgen::to_value(&val).unwrap_or(wasm_bindgen::JsValue::NULL)".to_string()
        }
        TypeRef::Named(_) => "val.into()".to_string(),
        TypeRef::String | TypeRef::Bytes => "val.into()".to_string(),
        _ => "val".to_string(),
    };

    let body = crate::backends::wasm::template_env::render(
        "gen_options_field_bridge_body",
        crate::alef_context! {
            visitor_kwarg => visitor_kwarg,
            handle_path => handle_path,
            struct_name => struct_name,
            options_name => options_name,
            options_path => options_path,
            field_name => field_name,
            core_call => core_call,
            err_conv => err_conv,
            return_wrap => return_wrap,
            has_error => func.error_type.is_some(),
        },
    );

    let func_name = &func.name;
    let has_error = func.error_type.is_some();
    let js_name = to_camel_case(&func.name);
    let js_name_attr = if js_name != func.name {
        format!("(js_name = \"{}\")", js_name)
    } else {
        String::new()
    };

    let (body, ret) = class_args.apply(body, ret);
    let ctx = crate::alef_context! {
        func_name => func_name.clone(),
        params_str => params_str,
        ret => ret,
        body => body,
        has_error => has_error,
        js_name_attr => js_name_attr,
    };
    crate::backends::wasm::template_env::render("gen_bridge_function", ctx)
}

pub(crate) fn wasm_bridge_module_name(bridge_cfg: &TraitBridgeConfig) -> String {
    format!("__alef_wasm_bridge_{}", bridge_cfg.trait_name.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn visitor_handle_constructor_uses_configured_bridge_names() {
        let bridge = TraitBridgeConfig {
            trait_name: "XmlWalker".to_string(),
            type_alias: Some("WalkerHandle".to_string()),
            ..TraitBridgeConfig::default()
        };
        let code = crate::backends::wasm::template_env::render(
            "gen_visitor_handle_constructor",
            crate::alef_context! {
                struct_name => "WasmWalkerHandle",
                module_name => wasm_bridge_module_name(&bridge),
                bridge_struct_name => crate::codegen::generators::trait_bridge::bridge_wrapper_name("Wasm", &bridge),
            },
        );

        assert!(code.contains("__alef_wasm_bridge_xmlwalker::WasmXmlWalkerBridge::new(visitor)"));
        assert!(!code.contains("__alef_wasm_bridge_htmlvisitor"));
        assert!(!code.contains("WasmHtmlVisitorBridge"));
    }
    #[test]
    fn presence_check_emitted_only_for_forwardable_defaulted_methods() {
        let mut generator = WasmBridgeGenerator {
            core_import: "sample_core".to_string(),
            type_paths: std::collections::HashMap::new(),
            error_type: "SampleError".to_string(),
            enum_names: std::collections::HashSet::new(),
            forwardable_defaulted: std::collections::HashSet::new(),
            opaque_types: std::collections::HashSet::new(),
        };
        let trait_def = crate::core::ir::TypeDef {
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
        let spec = crate::codegen::generators::trait_bridge::TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge,
            core_import: "sample_core",
            wrapper_prefix: "Wasm",
            type_paths: std::collections::HashMap::new(),
            lifetime_type_names: std::collections::HashSet::new(),
            error_type: "SampleError".to_string(),
            error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        };
        let method = crate::core::ir::MethodDef {
            name: "supports_table_detection".to_string(),
            has_default_impl: true,
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        };
        assert!(generator.gen_method_presence_check(&method, &spec).is_none());
        generator
            .forwardable_defaulted
            .insert("supports_table_detection".to_string());
        let check = generator.gen_method_presence_check(&method, &spec).unwrap();
        assert!(
            check.contains("js_sys::Reflect::get"),
            "wasm presence check must use Reflect: {check}"
        );
        assert!(
            check.contains("\"supportsTableDetection\""),
            "optional method presence check must use the camelCase js_name: {check}"
        );
    }

    fn numeric_return_fixture() -> (
        WasmBridgeGenerator,
        crate::core::ir::TypeDef,
        TraitBridgeConfig,
        crate::core::ir::MethodDef,
    ) {
        let generator = WasmBridgeGenerator {
            core_import: "sample_core".to_string(),
            type_paths: std::collections::HashMap::new(),
            error_type: "SampleError".to_string(),
            enum_names: std::collections::HashSet::new(),
            forwardable_defaulted: std::collections::HashSet::new(),
            opaque_types: std::collections::HashSet::new(),
        };
        let trait_def = crate::core::ir::TypeDef {
            name: "EmbeddingBackend".to_string(),
            rust_path: "sample_core::EmbeddingBackend".to_string(),
            is_trait: true,
            is_opaque: true,
            ..Default::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: "EmbeddingBackend".to_string(),
            ..TraitBridgeConfig::default()
        };
        let method = crate::core::ir::MethodDef {
            name: "dimensions".to_string(),
            return_type: TypeRef::Primitive(PrimitiveType::Usize),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            ..Default::default()
        };
        (generator, trait_def, bridge, method)
    }

    /// A host returning a non-boolean primitive (e.g. `usize` from `dimensions()`) hands the
    /// bridge a real JS number, not a JSON-encoded string. Before this fix the generic
    /// conversion path read the result via `as_string()`, which is `None` for a bare number,
    /// so a host that correctly returned `768` still collapsed to the type's zero default —
    /// tripping registries that reject a zero-valued count (e.g.
    /// `EmbeddingBackend::dimensions() > 0`).
    #[test]
    fn sync_numeric_primitive_return_uses_as_f64() {
        let (generator, trait_def, bridge, method) = numeric_return_fixture();
        let spec = crate::codegen::generators::trait_bridge::TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge,
            core_import: "sample_core",
            wrapper_prefix: "Wasm",
            type_paths: std::collections::HashMap::new(),
            lifetime_type_names: std::collections::HashSet::new(),
            error_type: "SampleError".to_string(),
            error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        };

        let body = generator.gen_sync_method_body(&method, &spec);

        assert!(
            body.contains("result.as_f64()"),
            "numeric primitive return must read the JS number via as_f64: {body}"
        );
        assert!(
            !body.contains("result.as_string()"),
            "numeric primitive return must not go through the string/JSON path: {body}"
        );
    }

    /// Same conversion bug, async trait method path.
    #[test]
    fn async_numeric_primitive_return_uses_as_f64() {
        let (generator, trait_def, bridge, method) = numeric_return_fixture();
        let spec = crate::codegen::generators::trait_bridge::TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge,
            core_import: "sample_core",
            wrapper_prefix: "Wasm",
            type_paths: std::collections::HashMap::new(),
            lifetime_type_names: std::collections::HashSet::new(),
            error_type: "SampleError".to_string(),
            error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        };

        let body = generator.gen_async_method_body(&method, &spec);

        assert!(
            body.contains("result.as_f64()"),
            "numeric primitive return must read the JS number via as_f64: {body}"
        );
        assert!(
            !body.contains("result.as_string()"),
            "numeric primitive return must not go through the string/JSON path: {body}"
        );
    }

    /// Positive control: `bool` returns keep their existing `as_bool()` path, unaffected by
    /// the numeric-primitive fix above.
    #[test]
    fn sync_bool_return_still_uses_as_bool() {
        let (generator, trait_def, bridge, mut method) = numeric_return_fixture();
        method.name = "supports_table_detection".to_string();
        method.return_type = TypeRef::Primitive(PrimitiveType::Bool);
        let spec = crate::codegen::generators::trait_bridge::TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge,
            core_import: "sample_core",
            wrapper_prefix: "Wasm",
            type_paths: std::collections::HashMap::new(),
            lifetime_type_names: std::collections::HashSet::new(),
            error_type: "SampleError".to_string(),
            error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        };

        let body = generator.gen_sync_method_body(&method, &spec);

        assert!(
            body.contains("result.as_bool()"),
            "bool return must use as_bool: {body}"
        );
        assert!(
            !body.contains("result.as_f64()"),
            "bool return must not use as_f64: {body}"
        );
    }

    /// A `type_overrides` entry can redirect a bridge function's `Named` parameter and return
    /// type to the opaque `JsValue`. The signature is written from the mapper, so the body has to
    /// be too: `sample_core::RenderOptions::from(options)` wants `From<JsValue>` and
    /// `val.into()` wants `JsValue: From<RenderOutput>` — neither exists, both are E0277. serde
    /// is the bridge across an opaque passthrough.
    #[test]
    fn bridge_function_uses_serde_when_mapper_degrades_named_types() {
        let func = crate::core::ir::FunctionDef {
            name: "render".to_string(),
            rust_path: "sample_core::render".to_string(),
            params: vec![
                crate::core::ir::ParamDef {
                    name: "options".to_string(),
                    ty: TypeRef::Named("RenderOptions".to_string()),
                    ..Default::default()
                },
                crate::core::ir::ParamDef {
                    name: "renderer".to_string(),
                    ty: TypeRef::Named("Renderer".to_string()),
                    ..Default::default()
                },
            ],
            return_type: TypeRef::Named("RenderOutput".to_string()),
            error_type: Some("RenderError".to_string()),
            ..Default::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: "Renderer".to_string(),
            ..TraitBridgeConfig::default()
        };
        let mut overrides = HashMap::new();
        overrides.insert("RenderOptions".to_string(), "JsValue".to_string());
        overrides.insert("RenderOutput".to_string(), "JsValue".to_string());
        let mapper = crate::backends::wasm::type_map::WasmMapper::new(overrides, "Wasm".to_string());

        let out = gen_bridge_function(
            &ApiSurface::default(),
            &func,
            1,
            &bridge,
            &mapper,
            &Default::default(),
            "sample_core",
            "Wasm",
        );

        assert!(
            out.contains("let options_core: sample_core::RenderOptions = serde_wasm_bindgen::from_value(options)"),
            "a JsValue-mapped param must be deserialized, not `::from`:\n{out}"
        );
        assert!(
            !out.contains("sample_core::RenderOptions::from(options)"),
            "no core type implements From<JsValue>:\n{out}"
        );
        assert!(
            out.contains("serde_wasm_bindgen::to_value(&val)"),
            "a JsValue-mapped return must be serialized:\n{out}"
        );
        assert!(
            !out.contains(".map(|val| val.into())"),
            "JsValue implements no From<RenderOutput>:\n{out}"
        );
    }

    /// Positive control: with no override the mapper renders the generated wrappers, whose
    /// `From` impls alef emits itself — the direct conversions must be unchanged.
    #[test]
    fn bridge_function_keeps_direct_conversions_for_wrapper_mapped_types() {
        let func = crate::core::ir::FunctionDef {
            name: "render".to_string(),
            rust_path: "sample_core::render".to_string(),
            params: vec![
                crate::core::ir::ParamDef {
                    name: "options".to_string(),
                    ty: TypeRef::Named("RenderOptions".to_string()),
                    ..Default::default()
                },
                crate::core::ir::ParamDef {
                    name: "renderer".to_string(),
                    ty: TypeRef::Named("Renderer".to_string()),
                    ..Default::default()
                },
            ],
            return_type: TypeRef::Named("RenderOutput".to_string()),
            error_type: Some("RenderError".to_string()),
            ..Default::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: "Renderer".to_string(),
            ..TraitBridgeConfig::default()
        };
        let mapper = crate::backends::wasm::type_map::WasmMapper::new(HashMap::new(), "Wasm".to_string());

        let out = gen_bridge_function(
            &ApiSurface::default(),
            &func,
            1,
            &bridge,
            &mapper,
            &Default::default(),
            "sample_core",
            "Wasm",
        );

        assert!(
            out.contains("let options_core: sample_core::RenderOptions = sample_core::RenderOptions::from(options)"),
            "wrapper-mapped param must keep the direct From conversion:\n{out}"
        );
        assert!(
            out.contains(".map(|val| val.into())"),
            "wrapper-mapped return must keep .into():\n{out}"
        );
        assert!(
            !out.contains("serde_wasm_bindgen::from_value(options)")
                && !out.contains("serde_wasm_bindgen::to_value(&val)"),
            "no serde detour for wrapper-mapped types:\n{out}"
        );
    }
    #[test]
    fn writeback_method_assigns_returned_document_to_mut_param() {
        let generator = WasmBridgeGenerator {
            core_import: "sample_core".to_string(),
            type_paths: std::collections::HashMap::new(),
            error_type: "SampleError".to_string(),
            enum_names: std::collections::HashSet::new(),
            forwardable_defaulted: std::collections::HashSet::new(),
            opaque_types: std::collections::HashSet::new(),
        };
        let trait_def = crate::core::ir::TypeDef {
            name: "PostProcessor".to_string(),
            rust_path: "sample_core::PostProcessor".to_string(),
            is_trait: true,
            is_opaque: true,
            ..Default::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: "PostProcessor".to_string(),
            ..TraitBridgeConfig::default()
        };
        let method = crate::core::ir::MethodDef {
            name: "process".to_string(),
            params: vec![crate::core::ir::ParamDef {
                name: "result".to_string(),
                ty: TypeRef::Named("Document".into()),
                is_ref: true,
                is_mut: true,
                ..Default::default()
            }],
            return_type: TypeRef::Unit,
            error_type: Some("Error".to_string()),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            ..Default::default()
        };
        let spec = crate::codegen::generators::trait_bridge::TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge,
            core_import: "sample_core",
            wrapper_prefix: "Wasm",
            type_paths: std::collections::HashMap::new(),
            lifetime_type_names: std::collections::HashSet::new(),
            error_type: "SampleError".to_string(),
            error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        };

        let sync_body = generator.gen_sync_method_body(&method, &spec);
        let async_body = generator.gen_async_method_body(&method, &spec);
        for body in [&sync_body, &async_body] {
            assert!(
                body.contains("let __alef_js_result ="),
                "writeback path must not shadow the &mut parameter:\n{body}"
            );
            assert!(
                body.contains("*result = __alef_writeback_value;"),
                "writeback path must assign the returned document:\n{body}"
            );
            assert!(
                body.contains("serde_wasm_bindgen::from_value::<sample_core::Document>(args.get(0))"),
                "undefined return must read a mutated first argument:\n{body}"
            );
        }
    }

    #[test]
    fn writeback_skipped_for_mut_opaque_handle_param() {
        let mut generator = WasmBridgeGenerator {
            core_import: "sample_core".to_string(),
            type_paths: std::collections::HashMap::new(),
            error_type: "SampleError".to_string(),
            enum_names: std::collections::HashSet::new(),
            forwardable_defaulted: std::collections::HashSet::new(),
            opaque_types: std::collections::HashSet::new(),
        };
        generator.opaque_types.insert("Handle".to_string());
        let trait_def = crate::core::ir::TypeDef {
            name: "PostProcessor".to_string(),
            rust_path: "sample_core::PostProcessor".to_string(),
            is_trait: true,
            is_opaque: true,
            ..Default::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: "PostProcessor".to_string(),
            ..TraitBridgeConfig::default()
        };
        let method = crate::core::ir::MethodDef {
            name: "process".to_string(),
            params: vec![crate::core::ir::ParamDef {
                name: "handle".to_string(),
                ty: TypeRef::Named("Handle".into()),
                is_ref: true,
                is_mut: true,
                ..Default::default()
            }],
            return_type: TypeRef::Unit,
            error_type: Some("Error".to_string()),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            ..Default::default()
        };
        let spec = crate::codegen::generators::trait_bridge::TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge,
            core_import: "sample_core",
            wrapper_prefix: "Wasm",
            type_paths: std::collections::HashMap::new(),
            lifetime_type_names: std::collections::HashSet::new(),
            error_type: "SampleError".to_string(),
            error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        };
        for body in [
            generator.gen_sync_method_body(&method, &spec),
            generator.gen_async_method_body(&method, &spec),
        ] {
            assert!(
                !body.contains("__alef_writeback_value"),
                "opaque handle must not be written back:\n{body}"
            );
        }
    }
}
