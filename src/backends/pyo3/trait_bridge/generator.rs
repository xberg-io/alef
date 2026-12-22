use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec, host_function_path};
use crate::core::ir::{MethodDef, TypeRef};
use std::collections::HashMap;

use super::writeback;

fn exported_pyfunction_symbol(fn_name: &str) -> String {
    fn_name.to_string()
}

/// PyO3-specific trait bridge generator.
/// Implements code generation for bridging Python objects to Rust traits.
pub struct Pyo3BridgeGenerator {
    /// Core crate import path (e.g., `"sample_core"`).
    pub core_import: String,
    /// Map of type name → fully-qualified Rust path for type references.
    pub type_paths: HashMap<String, String>,
    /// Error type name (e.g., `"SampleCrateError"`).
    pub error_type: String,
    /// Callback-param type names that get NATIVE-object marshalling — known serde structs per
    /// the shared [`crate::codegen::generators::trait_bridge::is_native_marshalled_struct`] rule.
    /// For such a param the bridge constructs the binding's native Python object (the `#[pyclass]`
    /// wrapper, via the same `From<core::T>` conversion used for return values) and hands THAT to
    /// the host method, instead of serializing the param to a JSON string. Enums, opaque/handle
    /// types, and excluded/unknown `Named` params are absent and keep their prior representation.
    pub struct_param_types: std::collections::HashSet<String>,
    /// Clone, read-only opaque wrappers eligible for owned synchronous callback arguments.
    pub opaque_param_types: std::collections::HashSet<String>,
    /// Callback-RETURN type names that get NATIVE-object marshalling — known serde structs returned
    /// directly by a method (per the shared `native_marshalled_struct_returns` rule). For such a
    /// return the bridge first tries to extract the host's native Python object and convert it via
    /// `From<Binding>` for the core type, falling back to the JSON/mapping path otherwise.
    pub struct_return_types: std::collections::HashSet<String>,
    /// Names of DTO types whose Python dataclass/dict uses attribute names that must be remapped
    /// to serde wire names via the module's `__ALEF_WIRE_*` schema before deserialization — bare
    /// `Named` callback returns and the `&mut` parameter of an async writeback method. Empty keeps
    /// the plain JSON round-trip.
    pub wire_schema_return_types: std::collections::HashSet<String>,
    /// Rust-defaulted trait methods the bridge forwards to the host when the Python
    /// object defines them (per the shared `forwardable_defaulted_method_names` rule).
    /// Methods absent here keep the trait's Rust default unconditionally.
    pub forwardable_defaulted: std::collections::HashSet<String>,
    /// Struct types the package exports as options dataclasses. Callback params of
    /// these types are lifted from the native pyclass into the public dataclass via
    /// the generated `options._from_native_*` converter before invoking the host, so
    /// the type the host receives is the type the package exports under that name.
    pub options_dataclass_types: std::collections::HashSet<String>,
    /// Names of enums whose variants are ALL unit variants (no fields) — e.g.
    /// `ProcessingStage`, `OcrBackendType`. A callback returning one of these types is only
    /// ever choosing among a fixed set of bare names, so the bridge accepts the bare variant
    /// name (`"Early"`) in addition to the JSON-quoted form (`"\"Early\""`) required by the
    /// generic mapping path. Structs and data-carrying enums are NOT in this set and keep the
    /// strict JSON/mapping deserialization, since a bare string can't represent their fields.
    pub unit_enum_return_types: std::collections::HashSet<String>,
    /// Native-marshalled structs whose binding DTO round-trips EVERY core field (nothing is
    /// binding-excluded, serde-skipped or sanitized away) and which have a `Default`. An async
    /// method taking one of these by `&mut` can `mem::take` the caller's value and swap the
    /// host's answer back for it, instead of deep-cloning the value into the callback and
    /// field-merging the answer afterwards.
    pub swap_writeback_types: std::collections::HashSet<String>,
    /// Read-only native-struct params whose core value carries payload a host cannot use
    /// (`#[serde(skip)]` byte blobs): param type name → the helper that builds the host-facing
    /// core value without copying that payload. Types absent here keep the plain conversion.
    pub host_param_helpers: std::collections::HashMap<String, String>,
}

fn callback_error(spec: &TraitBridgeSpec, message: &str) -> String {
    spec.make_error_with_source(message, "Some(Box::new(e) as Box<dyn std::error::Error + Send + Sync>)")
}

/// The `bound_method` argument list and the Python call expression for an async method.
fn run_args_and_call(name: &str, py_args: &str) -> (String, String) {
    if py_args.is_empty() {
        ("bound_method,".to_string(), format!("obj.call_method0(\"{name}\")"))
    } else {
        (
            format!("bound_method, {py_args}"),
            format!("obj.call_method1(\"{name}\", ({py_args}))"),
        )
    }
}

/// Error expression for a returned value that cannot be converted to the declared return type.
fn plain_deserialize_error(spec: &TraitBridgeSpec, name: &str, return_type_name: &str, is_unit_enum: bool) -> String {
    if is_unit_enum {
        spec.make_error(&format!(
            "format!(\"Plugin '{{}}' method '{name}' returned a value that does not match the expected return type `{return_type_name}`: {{}}. The returned value must be one of `{return_type_name}`'s variant names (e.g. \\\"Early\\\") or its JSON-quoted form.\", cached_name, e)"
        ))
    } else {
        spec.make_error(&format!(
            "format!(\"Plugin '{{}}' method '{name}' returned a value that does not match the expected return type `{return_type_name}`: {{}}. The returned value must be the native object, a dataclass or mapping matching the fields of `{return_type_name}`, or a JSON string.\", cached_name, e)"
        ))
    }
}

impl Pyo3BridgeGenerator {
    pub(super) fn sync_body(&self, method: &MethodDef, spec: &TraitBridgeSpec, host_alias: Option<&str>) -> String {
        let name = &method.name;
        let has_error = method.error_type.is_some();

        let py_args = self.sync_py_args(method);
        let run_args = if py_args.is_empty() {
            "bound_method,".to_string()
        } else {
            format!("bound_method, {py_args}")
        };
        let call = if py_args.is_empty() {
            format!("self.inner.bind(py).call_method0(\"{name}\")")
        } else {
            format!("self.inner.bind(py).call_method1(\"{name}\", ({py_args}))")
        };
        let error_expr = callback_error(
            spec,
            &format!("format!(\"Plugin '{{}}' method '{name}' failed: {{}}\", self.cached_name, e)"),
        );

        if matches!(method.return_type, TypeRef::Unit) {
            crate::backends::pyo3::template_env::render(
                "trait_bridge/sync_method_unit_return.jinja",
                crate::alef_context! {
                    method_name => name,
                    host_alias => host_alias,
                    call => call,
                    run_args => run_args,
                    has_error => has_error,
                    error_expr => error_expr,
                    wrapper => spec.wrapper_name(),
                },
            )
        } else {
            let ext = self.extract_ty(&method.return_type);
            let is_named = matches!(method.return_type, TypeRef::Named(_));
            let is_unit_enum = self.is_unit_enum_return(&method.return_type);
            let return_type_name = self.return_type_display_name(&method.return_type);
            let wire_schema_const = self.wire_schema_return_const(&method.return_type);
            let deserialize_error_expr = if is_unit_enum {
                format!(
                    "pyo3::exceptions::PyRuntimeError::new_err(format!(\"method '{name}' returned a value that does not match the expected return type `{return_type_name}`: {{}}. The returned value must be one of `{return_type_name}`'s variant names (e.g. \\\"Early\\\") or its JSON-quoted form.\", e))"
                )
            } else {
                format!(
                    "pyo3::exceptions::PyRuntimeError::new_err(format!(\"method '{name}' returned a value that does not match the expected return type `{return_type_name}`: {{}}. The returned value must be the native object, a dataclass or mapping matching the fields of `{return_type_name}`, or a JSON string.\", e))"
                )
            };
            crate::backends::pyo3::template_env::render(
                "trait_bridge/sync_method_non_unit_return.jinja",
                crate::alef_context! {
                    method_name => name,
                    host_alias => host_alias,
                    call => call,
                    run_args => run_args,
                    is_named => is_named,
                    is_unit_enum => is_unit_enum,
                    extract_ty => ext,
                    native_return_binding => self.native_struct_return(&method.return_type),
                    has_wire_schema => wire_schema_const.is_some(),
                    wire_schema_const => wire_schema_const.unwrap_or_default(),
                    has_error => has_error,
                    error_expr => error_expr,
                    deserialize_error_expr => deserialize_error_expr,
                    wrapper => spec.wrapper_name(),
                },
            )
        }
    }
}

impl TraitBridgeGenerator for Pyo3BridgeGenerator {
    fn foreign_object_type(&self) -> &str {
        // Shared so an async method can move the handle into `spawn_blocking` and take the GIL
        // there, instead of attaching on the async runtime's worker just to bump the refcount. ~keep
        "std::sync::Arc<Py<PyAny>>"
    }

    fn gen_lifecycle_presence_check(&self, method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        Some(format!(
            "crate::alef_run_off_worker(|| Python::attach(|py| self.inner.bind(py).hasattr(\"{}\").unwrap_or(false)))",
            method.name
        ))
    }

    fn gen_method_presence_check(&self, method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        self.forwardable_defaulted.contains(&method.name).then(|| {
            format!(
                "crate::alef_run_off_worker(|| Python::attach(|py| self.inner.bind(py).hasattr(\"{}\").unwrap_or(false)))",
                method.name
            )
        })
    }

    fn bridge_imports(&self) -> Vec<String> {
        vec!["pyo3::prelude::*".to_string(), "std::sync::Arc".to_string()]
    }

    fn gen_sync_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        self.sync_body(method, spec, None)
    }

    fn gen_async_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        let name = &method.name;

        if let Some(writeback) = writeback::method_shape(method, spec, &self.struct_param_types) {
            return self.async_writeback_body(method, spec, &writeback);
        }

        let params: Vec<minijinja::Value> = method.params.iter().map(|p| self.param_cloning_value(p)).collect();

        let param_cloning = crate::backends::pyo3::template_env::render(
            "trait_bridge/async_param_cloning.jinja",
            crate::alef_context! {
                params => params,
            },
        );

        let py_args = self.async_py_args(method);
        let (run_args, call) = run_args_and_call(name, &py_args);
        let error_expr = callback_error(
            spec,
            &format!("format!(\"Plugin '{{}}' method '{name}' failed: {{}}\", cached_name, e)"),
        );
        let json_error_expr =
            spec.make_error("format!(\"Plugin '{}': JSON serialization failed: {}\", cached_name, e)");
        let return_type_name = self.return_type_display_name(&method.return_type);
        let is_unit_enum = self.is_unit_enum_return(&method.return_type);
        let deserialize_error_expr = plain_deserialize_error(spec, name, &return_type_name, is_unit_enum);
        let spawn_error_expr = spec.make_error("format!(\"spawn_blocking failed: {}\", e)");

        if self.is_named(&method.return_type) {
            let return_type =
                crate::codegen::generators::trait_bridge::format_type_ref(&method.return_type, &spec.type_paths);
            let wire_schema_const = self.wire_schema_return_const(&method.return_type);
            crate::backends::pyo3::template_env::render(
                "trait_bridge/async_method_named_return.jinja",
                crate::alef_context! {
                    method_name => name,
                    call => call,
                    run_args => run_args,
                    param_cloning => param_cloning,
                    return_type => return_type,
                    native_return_binding => self.native_struct_return(&method.return_type),
                    is_unit_enum => is_unit_enum,
                    has_wire_schema => wire_schema_const.is_some(),
                    wire_schema_const => wire_schema_const.unwrap_or_default(),
                    error_expr => error_expr,
                    json_error_expr => json_error_expr,
                    deserialize_error_expr => deserialize_error_expr,
                    spawn_error_expr => spawn_error_expr,
                },
            )
        } else if matches!(method.return_type, TypeRef::Unit) {
            crate::backends::pyo3::template_env::render(
                "trait_bridge/async_method_unit_return.jinja",
                crate::alef_context! {
                    method_name => name,
                    call => call,
                    run_args => run_args,
                    param_cloning => param_cloning,
                    error_expr => error_expr,
                    spawn_error_expr => spawn_error_expr,
                },
            )
        } else {
            let ext = self.extract_ty(&method.return_type);
            crate::backends::pyo3::template_env::render(
                "trait_bridge/async_method_non_unit_return.jinja",
                crate::alef_context! {
                    method_name => name,
                    call => call,
                    run_args => run_args,
                    extract_ty => ext,
                    param_cloning => param_cloning,
                    error_expr => error_expr,
                    spawn_error_expr => spawn_error_expr,
                },
            )
        }
    }

    fn gen_constructor(&self, spec: &TraitBridgeSpec) -> String {
        let wrapper = spec.wrapper_name();
        let required_methods = spec.required_methods();
        crate::backends::pyo3::template_env::render(
            "trait_bridge/constructor.jinja",
            crate::alef_context! {
                wrapper => wrapper,
                required_methods => required_methods,
            },
        )
    }

    fn gen_unregistration_fn(&self, spec: &TraitBridgeSpec) -> String {
        let Some(unregister_fn) = spec.bridge_config.unregister_fn.as_deref() else {
            return String::new();
        };
        let host_path = host_function_path(spec, unregister_fn);
        let host_symbol = exported_pyfunction_symbol(unregister_fn);
        crate::backends::pyo3::template_env::render(
            "trait_bridge/unregistration_fn.jinja",
            crate::alef_context! {
                unregister_fn => unregister_fn,
                host_symbol => host_symbol,
                host_path => host_path,
                preserve_host_error => spec.error_constructor.contains("{source}"),
            },
        )
    }

    fn gen_clear_fn(&self, spec: &TraitBridgeSpec) -> String {
        let Some(clear_fn) = spec.bridge_config.clear_fn.as_deref() else {
            return String::new();
        };
        let host_path = host_function_path(spec, clear_fn);
        let host_symbol = exported_pyfunction_symbol(clear_fn);
        crate::backends::pyo3::template_env::render(
            "trait_bridge/clear_fn.jinja",
            crate::alef_context! {
                clear_fn => clear_fn,
                host_symbol => host_symbol,
                host_path => host_path,
                preserve_host_error => spec.error_constructor.contains("{source}"),
            },
        )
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

        let req_methods: Vec<&MethodDef> = spec.required_methods();
        let required_methods_str = req_methods
            .iter()
            .map(|m| format!("\"{}\"", m.name))
            .collect::<Vec<_>>()
            .join(", ");

        let register_extra_args = spec
            .bridge_config
            .register_extra_args
            .as_deref()
            .map(|a| format!(", {a}"))
            .unwrap_or_default();

        crate::backends::pyo3::template_env::render(
            "trait_bridge/registration_fn.jinja",
            crate::alef_context! {
                register_fn => register_fn,
                wrapper => wrapper,
                trait_path => trait_path,
                registry_getter => registry_getter,
                register_extra_args => register_extra_args,
                has_required_methods => !req_methods.is_empty(),
                preserve_host_error => spec.error_constructor.contains("{source}"),
                required_methods_str => required_methods_str,
            },
        )
    }
}

impl Pyo3BridgeGenerator {
    /// Render the pre-`spawn_blocking` preamble that moves every borrowed param into an owned
    /// local the closure can capture, optionally skipping one param (the swap-writeback document,
    /// which is taken from its `&mut` instead).
    /// Async method body for a `&mut` DTO parameter whose updated value is written back.
    fn async_writeback_body(
        &self,
        method: &MethodDef,
        spec: &TraitBridgeSpec,
        writeback: &writeback::MethodWriteback,
    ) -> String {
        let name = &method.name;
        // A writeback type whose DTO keeps every core field can be taken out of the caller and
        // swapped back, instead of cloned in and field-merged out (see the swap template). An
        // options-dataclass lift is excluded: it needs the native object, which the swap path
        // already owns.
        let swap = self.swap_writeback_types.contains(&writeback.binding_type)
            && !self.options_dataclass_types.contains(&writeback.binding_type);
        let mut_arg = swap.then_some((writeback.param_name.as_str(), "__alef_native.clone_ref(py)"));
        let py_args = self.async_py_args_with(method, mut_arg);
        let (run_args, call) = run_args_and_call(name, &py_args);
        let param_cloning = self.param_cloning(method, swap.then_some(writeback.param_name.as_str()));
        let error_expr = callback_error(
            spec,
            &format!("format!(\"Plugin '{{}}' method '{name}' failed: {{}}\", cached_name, e)"),
        );
        let json_error_expr =
            spec.make_error("format!(\"Plugin '{}': JSON serialization failed: {}\", cached_name, e)");
        let deserialize_error_expr = spec.make_error(&format!(
            "format!(\"Plugin '{{}}' method '{name}' returned a value that does not match the expected type `{}`: {{}}. The returned value must be the (optionally modified) `{}`, or None to leave it unchanged.\", cached_name, e)",
            writeback.binding_type,
            writeback.binding_type,
        ));
        let spawn_error_expr = spec.make_error("format!(\"spawn_blocking failed: {}\", e)");
        let wire_schema_const = self.wire_schema_return_const(&TypeRef::Named(writeback.binding_type.clone()));
        let template = if swap {
            "trait_bridge/async_method_mut_writeback_swap.jinja"
        } else {
            "trait_bridge/async_method_mut_writeback.jinja"
        };
        crate::backends::pyo3::template_env::render(
            template,
            crate::alef_context! {
                method_name => name,
                call => call,
                run_args => run_args,
                param_cloning => param_cloning,
                mut_param_name => writeback.param_name.clone(),
                mut_native_ty => writeback.binding_type.clone(),
                mut_core_ty => writeback.core_type.clone(),
                merge_fn => writeback.merge_fn.clone(),
                error_type => spec.error_type,
                error_expr => error_expr,
                json_error_expr => json_error_expr,
                deserialize_error_expr => deserialize_error_expr,
                spawn_error_expr => spawn_error_expr,
                has_wire_schema => wire_schema_const.is_some(),
                wire_schema_const => wire_schema_const.unwrap_or_default(),
            },
        )
    }

    fn param_cloning(&self, method: &MethodDef, skip: Option<&str>) -> String {
        let params: Vec<minijinja::Value> = method
            .params
            .iter()
            .filter(|p| skip != Some(p.name.as_str()))
            .map(|p| self.param_cloning_value(p))
            .collect();
        crate::backends::pyo3::template_env::render(
            "trait_bridge/async_param_cloning.jinja",
            crate::alef_context! { params => params },
        )
    }

    fn param_cloning_value(&self, p: &crate::core::ir::ParamDef) -> minijinja::Value {
        let host_helper = match &p.ty {
            TypeRef::Named(n) if !p.is_mut => self.host_param_helpers.get(n).cloned().unwrap_or_default(),
            _ => String::new(),
        };
        crate::alef_context! {
            name => &p.name,
            ty => match &p.ty {
                TypeRef::Bytes => "Bytes",
                TypeRef::Path => "Path",
                TypeRef::Named(n) => n.as_str(),
                _ => "",
            }.to_string(),
            ty_is_named => matches!(&p.ty, TypeRef::Named(_)),
            is_native_struct => matches!(&p.ty, TypeRef::Named(n) if self.is_native_struct_param(n)),
            is_ref => p.is_ref,
            is_mut => p.is_mut,
            optional => p.optional,
            host_helper => host_helper,
        }
    }

    /// Human-facing name of a return type for callback deserialization error messages.
    /// For a `Named` type this is the bare type name (e.g. `Doc`), not the fully-qualified
    /// Rust path, so the message reads the way a host implementer thinks about their return
    /// value. Other shapes fall back to their Rust rendering.
    fn return_type_display_name(&self, ty: &TypeRef) -> String {
        match ty {
            TypeRef::Named(name) => name.clone(),
            other => self.extract_ty(other),
        }
    }

    /// Extract the Python type that corresponds to a Rust TypeRef.
    fn extract_ty(&self, ty: &TypeRef) -> String {
        match ty {
            TypeRef::Primitive(p) => self.prim(p).to_string(),
            TypeRef::String | TypeRef::Path | TypeRef::Char => "String".into(),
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

    /// True when `ty` is a `Named` type registered in `unit_enum_return_types` — an enum whose
    /// variants are all unit (fieldless), like `ProcessingStage` or `OcrBackendType`.
    fn is_unit_enum_return(&self, ty: &TypeRef) -> bool {
        matches!(ty, TypeRef::Named(name) if self.unit_enum_return_types.contains(name))
    }

    /// True when a `Named(name)` param should be handed to the host as the binding's native
    /// Python object rather than a JSON string — i.e. it is a known serde struct per the shared
    /// allowlist. The native object is the `#[pyclass]` wrapper, constructed from the core value
    /// via the same `From<core::T>` conversion the binding uses for function return values.
    fn is_native_struct_param(&self, name: &str) -> bool {
        self.struct_param_types.contains(name)
    }

    /// Build Python call argument expressions for a sync method.
    fn sync_py_args(&self, method: &MethodDef) -> String {
        let args: Vec<String> = method
            .params
            .iter()
            .map(|p| match (&p.ty, p.is_ref) {
                (TypeRef::Bytes, true) if p.optional => {
                    format!("{}.as_deref().map(|v| pyo3::types::PyBytes::new(py, v))", p.name)
                }
                (TypeRef::Bytes, true) => format!("pyo3::types::PyBytes::new(py, {})", p.name),
                (TypeRef::Path, true) if p.optional => format!("{}.map(|p| p.to_str().unwrap_or_default())", p.name),
                (TypeRef::Path, true) => format!("{}.to_str().unwrap_or_default()", p.name),
                (TypeRef::Named(n), false) if !p.is_mut && self.opaque_param_types.contains(n) => {
                    format!("{n} {{ inner: std::sync::Arc::new({}.clone()) }}", p.name)
                }
                // (`{Binding}::from(core_value)`). PyO3 auto-converts the `#[pyclass]` to a Python
                (TypeRef::Named(n), true) if self.is_native_struct_param(n) => {
                    // A `&mut` param is the caller's own value: every field of it must survive the
                    // call, so it never goes through the host-facing conversion.
                    let helper = self.host_param_helpers.get(n).filter(|_| !p.is_mut);
                    let native = if p.optional {
                        match helper {
                            Some(helper) => format!("{}.map(|v| {}::from({helper}(v)))", p.name, n),
                            None => format!("{}.cloned().map({}::from)", p.name, n),
                        }
                    } else {
                        match helper {
                            Some(helper) => format!("{}::from({helper}({}))", n, p.name),
                            None => format!("{}::from((*{}).clone())", n, p.name),
                        }
                    };
                    self.options_lift_expr(n, native)
                }
                (TypeRef::Named(n), false) if self.is_native_struct_param(n) => {
                    let native = if p.optional {
                        format!("{}.map({}::from)", p.name, n)
                    } else {
                        format!("{}::from({}.clone())", n, p.name)
                    };
                    self.options_lift_expr(n, native)
                }
                (TypeRef::Named(_), true) if p.optional => {
                    format!("{}.map(|v| serde_json::to_string(v).unwrap_or_default())", p.name)
                }
                (TypeRef::Named(_), true) => {
                    format!("serde_json::to_string({}).unwrap_or_default()", p.name)
                }
                _ => p.name.clone(),
            })
            .collect();
        if args.len() == 1 {
            format!("{},", args[0])
        } else {
            args.join(", ")
        }
    }

    /// Build Python call argument expressions for an async method.
    ///
    /// `arg_override` replaces the expression for one named param — the swap-writeback path
    /// passes the `Py` handle it already owns instead of re-converting the taken document.
    fn async_py_args(&self, method: &MethodDef) -> String {
        self.async_py_args_with(method, None)
    }

    fn async_py_args_with(&self, method: &MethodDef, arg_override: Option<(&str, &str)>) -> String {
        let mut args: Vec<String> = method.params.iter().map(|p| self.async_py_arg(p)).collect();
        if let Some((param, expr)) = arg_override
            && let Some(position) = method.params.iter().position(|p| p.name == param)
        {
            args[position] = expr.to_string();
        }
        if args.len() == 1 {
            format!("{},", args[0])
        } else {
            args.join(", ")
        }
    }

    fn async_py_arg(&self, p: &crate::core::ir::ParamDef) -> String {
        match (&p.ty, p.is_ref) {
            // A borrowed `&[u8]` was already turned into an owned `Py<PyBytes>` by
            // `async_param_cloning`, off the async worker. Passing that handle is enough: building
            // a second `PyBytes` from an intermediate `Vec<u8>` copied the raster twice (#1047).
            (TypeRef::Bytes, true) => p.name.clone(),
            (TypeRef::Path, true) if p.optional => format!("{}_str.as_deref()", p.name),
            (TypeRef::Path, true) => format!("{}_str.as_str()", p.name),
            (TypeRef::Named(n), _) if self.is_native_struct_param(n) => {
                let native = if p.optional {
                    format!("{}_owned.map({}::from)", p.name, n)
                } else {
                    format!("{}::from({}_owned)", n, p.name)
                };
                self.options_lift_expr(n, native)
            }
            (TypeRef::Named(n), false) if self.is_native_struct_param(n) => {
                self.options_lift_expr(n, format!("{}::from({}.clone())", n, p.name))
            }
            (TypeRef::Named(_), true) if p.optional => format!("{}_json.as_deref()", p.name),
            (TypeRef::Named(_), true) => format!("{}_json.as_str()", p.name),
            _ => p.name.clone(),
        }
    }

    /// Wrap a native-pyclass expression in the options-dataclass lift when the type
    /// is publicly exported as an options dataclass; otherwise pass the native object.
    fn options_lift_expr(&self, type_name: &str, native_expr: String) -> String {
        use heck::ToSnakeCase;
        if self.options_dataclass_types.contains(type_name) {
            format!(
                "__alef_options_from_native(py, \"_from_native_{}\", {})",
                type_name.to_snake_case(),
                native_expr
            )
        } else {
            native_expr
        }
    }

    /// Check if a TypeRef is a Named type.
    fn is_named(&self, ty: &TypeRef) -> bool {
        matches!(ty, TypeRef::Named(_))
    }

    /// Name of the `__ALEF_WIRE_*` schema const to apply to a bare `Named` return DTO, when the
    /// type is known to require Python-attribute-to-wire-name remapping.
    fn wire_schema_return_const(&self, ty: &TypeRef) -> Option<String> {
        match ty {
            TypeRef::Named(name) if self.wire_schema_return_types.contains(name) => {
                Some(crate::codegen::generators::pyo3_wire_schema_const_name(name))
            }
            _ => None,
        }
    }

    /// Binding pyclass type name to extract for a native-object return, when the return is a bare
    /// `Named` struct on the native-marshalled return allowlist. The bridge tries
    /// `py_result.extract::<Binding>()` and converts via `From<Binding>` for the core type, falling
    /// back to the JSON/mapping path. `None` keeps the mapping path unchanged.
    fn native_struct_return<'a>(&self, ty: &'a TypeRef) -> Option<&'a str> {
        match ty {
            TypeRef::Named(n) if self.struct_return_types.contains(n) => Some(n.as_str()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod opaque_tests {
    use super::*;

    #[test]
    fn owned_opaque_callback_argument_is_native_not_serialized() {
        let generator = Pyo3BridgeGenerator {
            core_import: "sample_core".into(),
            type_paths: HashMap::new(),
            error_type: "Error".into(),
            struct_param_types: Default::default(),
            struct_return_types: Default::default(),
            wire_schema_return_types: Default::default(),
            opaque_param_types: std::collections::HashSet::from(["Control".into()]),
            forwardable_defaulted: Default::default(),
            options_dataclass_types: Default::default(),
            unit_enum_return_types: Default::default(),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };
        let method = MethodDef {
            params: vec![crate::core::ir::ParamDef {
                name: "control".into(),
                ty: TypeRef::Named("Control".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            generator.sync_py_args(&method),
            "Control { inner: std::sync::Arc::new(control.clone()) },"
        );
    }
}
