//! Constructor generation and extern "C" registration/unregistration functions.

use crate::codegen::generators::trait_bridge::{
    TraitBridgeGenerator, TraitBridgeSpec, default_delegate_name, format_param_type_with_lifetimes,
    forwarded_defaulted_methods, trait_method_signature,
};
use crate::core::ir::{MethodDef, TypeRef};

use super::FfiBridgeGenerator;

/// The exported C symbol for a trait bridge's `register` entry point.
///
/// These three helpers name the ABI symbols the generated `extern "C"` items carry. The
/// spelling lives in `codegen::c_consumer`, the ABI surface every C-consuming backend asks, so
/// Go's cgo call site and the C reference docs cannot drift from what cbindgen exports. ~keep
pub(crate) fn ffi_register_symbol(prefix: &str, register_fn: &str) -> String {
    crate::codegen::c_consumer::trait_register_symbol(prefix, register_fn)
}

/// The exported C symbol for a trait bridge's `unregister` entry point. Derived from the trait
/// name rather than the configured `unregister_fn`; see [`ffi_register_symbol`]. ~keep
pub(crate) fn ffi_unregister_symbol(prefix: &str, trait_name: &str) -> String {
    crate::codegen::c_consumer::trait_unregister_symbol(prefix, trait_name)
}

/// The exported C symbol for a trait bridge's `clear` entry point. Derived from the trait name
/// rather than the configured `clear_fn`; see [`ffi_register_symbol`]. ~keep
pub(crate) fn ffi_clear_symbol(prefix: &str, trait_name: &str) -> String {
    crate::codegen::c_consumer::trait_clear_symbol(prefix, trait_name)
}

impl FfiBridgeGenerator {
    /// Own trait methods whose vtable slots must be non-null at registration:
    /// required methods plus Rust-defaulted methods the shared default-delegate
    /// machinery cannot forward (`&mut self`, borrowed returns). FFI emits no
    /// default guard for those shapes, so the host must supply them like required
    /// methods and their slice caches must be populated at construction.
    pub(super) fn required_vtable_methods<'a>(&self, spec: &'a TraitBridgeSpec) -> Vec<&'a MethodDef> {
        crate::codegen::generators::trait_bridge::own_vtable_methods(
            spec.trait_def,
            &spec.bridge_config.ffi_skip_methods,
        )
        .into_iter()
        .filter(|method| {
            !crate::codegen::generators::trait_bridge::is_delegate_forwardable_defaulted_method(spec.trait_def, method)
        })
        .collect()
    }

    /// Generate the `impl {Bridge} { pub unsafe fn new(...) }` constructor block.
    ///
    /// For required methods that return `&[T]` (IR: `Vec(T)` + `returns_ref = true`), an
    /// extra cache-and-leak block is emitted: the vtable fn pointer is called once at
    /// construction, the JSON result is deserialised into a `Vec<String>`, each string is
    /// leaked into a `'static str`, and the resulting slice is stored in the bridge struct.
    /// The trait impl then returns from that field directly, satisfying the `&[&str]` return
    /// type without any per-call vtable overhead or lifetime gymnastics.
    pub(super) fn gen_constructor_impl(&self, spec: &TraitBridgeSpec) -> String {
        let bridge = self.bridge_name(spec);
        let vtable = self.vtable_name(spec);

        let slice_cache_methods: Vec<&crate::core::ir::MethodDef> = self
            .required_vtable_methods(spec)
            .into_iter()
            .filter(|m| m.returns_ref && matches!(&m.return_type, crate::core::ir::TypeRef::Vec(_)))
            .collect();

        if slice_cache_methods.is_empty() {
            return crate::backends::ffi::template_env::render(
                "constructor_impl.jinja",
                crate::alef_context! {
                    bridge_name => &bridge,
                    vtable_name => &vtable,
                },
            );
        }

        let mut cache_init_blocks = String::new();
        let mut field_inits = String::new();

        for method in &slice_cache_methods {
            let fname = &method.name;
            let field = format!("{fname}_strs");

            cache_init_blocks.push_str(&crate::backends::ffi::template_env::render(
                "constructor_slice_cache_init.jinja",
                crate::alef_context! {
                    method_name => fname,
                    field_name => &field,
                },
            ));

            field_inits.push_str(&crate::backends::ffi::template_env::render(
                "constructor_field_init.jinja",
                crate::alef_context! {
                    field => &field,
                },
            ));
        }

        crate::backends::ffi::template_env::render(
            "constructor_impl_with_cache.jinja",
            crate::alef_context! {
                bridge_name => &bridge,
                vtable_name => &vtable,
                cache_init_blocks => &cache_init_blocks,
                field_inits => &field_inits,
            },
        )
    }

    /// Generate the `extern "C"` register and unregister functions.
    pub(super) fn gen_registration_fn_impl(&self, spec: &TraitBridgeSpec) -> String {
        let register_fn_name = spec
            .bridge_config
            .register_fn
            .as_deref()
            .expect("gen_registration_fn called without register_fn");
        let registry_getter = spec
            .bridge_config
            .registry_getter
            .as_deref()
            .expect("gen_registration_fn called without registry_getter");

        let prefix = &self.prefix;
        let vtable = self.vtable_name(spec);
        let bridge = self.bridge_name(spec);
        let trait_path = spec.trait_path();
        let full_register_name = ffi_register_symbol(prefix, register_fn_name);
        let full_unregister_name = ffi_unregister_symbol(prefix, &spec.trait_def.name);

        let mut out = String::with_capacity(2048);

        out.push_str(&crate::backends::ffi::template_env::render(
            "register_fn_header.jinja",
            crate::alef_context! {
                trait_name => &spec.trait_def.name,
                full_register_name => &full_register_name,
                vtable_name => &vtable,
            },
        ));

        for method in self.required_vtable_methods(spec) {
            out.push_str(&crate::backends::ffi::template_env::render(
                "register_fn_vtable_check.jinja",
                crate::alef_context! {
                    method_name => &method.name,
                },
            ));
        }

        let register_call = if let Some(extra_args) = &spec.bridge_config.register_extra_args {
            format!("registry.register(arc, {extra_args})")
        } else {
            "registry.register(arc)".to_string()
        };

        out.push_str(&crate::backends::ffi::template_env::render(
            "register_fn_body.jinja",
            crate::alef_context! {
                bridge_name => &bridge,
                trait_path => &trait_path,
                registry_getter => registry_getter,
                register_call => &register_call,
            },
        ));

        out.push('\n');

        out.push_str(&crate::backends::ffi::template_env::render(
            "unregister_fn.jinja",
            crate::alef_context! {
                full_unregister_name => &full_unregister_name,
                registry_getter => registry_getter,
            },
        ));

        if let Some(clear_fn) = spec.bridge_config.clear_fn.as_deref() {
            let full_clear_name = ffi_clear_symbol(prefix, &spec.trait_def.name);
            let host_path = crate::codegen::generators::trait_bridge::host_function_path(spec, clear_fn);
            out.push('\n');
            out.push_str(&crate::backends::ffi::template_env::render(
                "clear_fn.jinja",
                crate::alef_context! {
                    full_clear_name => &full_clear_name,
                    host_path => &host_path,
                    free_string_fn => format!("{prefix}_free_string"),
                },
            ));
        }

        out
    }

    /// Generate the trait impl for FFI visitor bridges.
    ///
    /// Unlike the shared `gen_bridge_trait_impl` which filters out methods with default
    /// implementations, this function generates all methods (including defaults) because
    /// the FFI vtable pattern requires each method to forward through the vtable.
    /// This is critical for visitor-style traits where all methods have
    /// default implementations.
    pub(super) fn gen_ffi_trait_impl(&self, spec: &TraitBridgeSpec) -> String {
        use crate::codegen::generators::trait_bridge::{format_return_type, gen_bridge_plugin_impl};

        let wrapper = spec.wrapper_name();
        let trait_path = spec.trait_path();

        let has_async_methods = spec.trait_def.methods.iter().any(|m| m.is_async);
        let async_trait_is_send = <Self as TraitBridgeGenerator>::async_trait_is_send(self);

        let skip_methods = &spec.bridge_config.ffi_skip_methods;
        let forwarded_defaulted: Vec<String> = forwarded_defaulted_methods(spec, self)
            .into_iter()
            .map(|method| method.name.clone())
            .collect();
        let mut methods_code = String::with_capacity(2048);
        for (i, method) in spec
            .trait_def
            .methods
            .iter()
            .filter(|m| !skip_methods.iter().any(|s| s == &m.name))
            .enumerate()
        {
            if i > 0 {
                methods_code.push_str("\n\n");
            }

            let async_kw = if method.is_async { "async " } else { "" };
            let receiver = match &method.receiver {
                Some(crate::core::ir::ReceiverKind::Ref) => "&self",
                Some(crate::core::ir::ReceiverKind::RefMut) => "&mut self",
                Some(crate::core::ir::ReceiverKind::Owned) => "self",
                None => "",
            };

            let params: Vec<String> = method
                .params
                .iter()
                .map(|p| {
                    format!(
                        "{}: {}",
                        p.name,
                        format_param_type_with_lifetimes(p, &spec.type_paths, &self.lifetime_type_names)
                    )
                })
                .collect();

            let all_params = if receiver.is_empty() {
                params.join(", ")
            } else if params.is_empty() {
                receiver.to_string()
            } else {
                format!("{}, {}", receiver, params.join(", "))
            };

            let error_override = method.error_type.as_ref().map(|_| spec.error_path());
            let ret = format_return_type(
                &method.return_type,
                error_override.as_deref(),
                &spec.type_paths,
                method.returns_ref,
            );

            let raw_body = if method.is_async {
                self.gen_async_method_body(method, spec)
            } else {
                self.gen_sync_method_body(method, spec)
            };
            let raw_body = match self
                .gen_method_absence_check(method, spec)
                .filter(|_| forwarded_defaulted.contains(&method.name))
            {
                Some(absence) => {
                    let sig = trait_method_signature(method, spec);
                    let guard = crate::codegen::template_env::render(
                        "generators/trait_bridge/default_method_guard.jinja",
                        crate::alef_context! {
                            absence => absence,
                            delegate_name => default_delegate_name(spec, method),
                            method_name => &method.name,
                            arg_names => &sig.arg_names,
                            is_async => method.is_async,
                        },
                    );
                    format!("{guard}{raw_body}")
                }
                None => raw_body,
            };

            let indented_body = raw_body
                .lines()
                .map(|line| format!("        {line}"))
                .collect::<Vec<_>>()
                .join("\n");

            methods_code.push_str(&crate::backends::ffi::template_env::render(
                "ffi_trait_method_impl.jinja",
                crate::alef_context! {
                    async_kw,
                    method_name => method.name.clone(),
                    all_params,
                    ret,
                    indented_body,
                },
            ));
        }

        let mut impl_code = String::new();
        let _ = gen_bridge_plugin_impl;

        if has_async_methods {
            if async_trait_is_send {
                impl_code.push_str("#[async_trait::async_trait]\n");
            } else {
                impl_code.push_str("#[async_trait::async_trait(?Send)]\n");
            }
        }
        impl_code.push_str(&crate::backends::ffi::template_env::render(
            "ffi_trait_impl.jinja",
            crate::alef_context! {
                trait_path,
                wrapper_name => wrapper,
                methods_code,
            },
        ));

        impl_code
    }
}

impl TraitBridgeGenerator for FfiBridgeGenerator {
    fn foreign_object_type(&self) -> &str {
        "*const std::ffi::c_void"
    }

    fn bridge_imports(&self) -> Vec<String> {
        vec![
            "std::ffi::{c_void, c_char, CStr, CString}".to_string(),
            "std::sync::Arc".to_string(),
        ]
    }

    fn gen_sync_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        self.gen_vtable_call_body(method, spec, false)
    }

    fn gen_async_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        if method.returns_ref && matches!(&method.return_type, TypeRef::Vec(_)) {
            return format!("self.{}_strs\n", method.name);
        }

        let sync_body = self
            .gen_vtable_call_body(method, spec, true)
            .replace("self.vtable.", "vtable.")
            .replace("self.user_data", "user_data");
        let has_error = method.error_type.is_some();
        let method_name = &method.name;
        let _cached_name_clone = if has_error {
            "let _cached_name = self.cached_name.clone();\n"
        } else {
            ""
        };

        let _vtable_name = self.vtable_name(spec);
        let mut out = String::with_capacity(1024);

        out.push_str(
            "struct _SendFn<F>(F);
",
        );
        out.push_str("// SAFETY: caller guarantees vtable fn pointers and user_data are valid across threads.\n");
        out.push_str(
            "unsafe impl<F> Send for _SendFn<F> {}
",
        );
        out.push_str(
            "impl<F: FnOnce() -> R, R> _SendFn<F> {
",
        );
        out.push_str(
            "    fn call(self) -> R { (self.0)() }
",
        );
        out.push_str(
            "}
",
        );
        out.push('\n');
        out.push_str(&crate::backends::ffi::template_env::render(
            "ffi_async_cached_name_init.jinja",
            crate::alef_context! {
                has_cached_name => has_error,
            },
        ));
        out.push_str(
            "let user_data = self.user_data;
",
        );
        // A `Unit`-returning method with one `&mut T` DTO parameter gets a reply slot. The
        // original borrow is moved aside so the `spawn_blocking` closure can own a clone for the
        // JSON input while the caller's `&mut` stays available for the write-back after the
        // await. `opaque_type_names` is empty: every `Named` trait-bridge parameter crosses as
        // JSON here, so there is no host-owned handle to exclude.
        let opaque_type_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        let writeback = crate::codegen::generators::trait_bridge::writeback_param(method, &opaque_type_names);
        for p in &method.params {
            if writeback.is_some_and(|wb| wb.name == p.name) {
                out.push_str(&format!(
                    "let __alef_wb_{0} = {0};
let {0} = (*__alef_wb_{0}).clone();
",
                    p.name
                ));
                continue;
            }
            let clone_expr = match &p.ty {
                TypeRef::Path => format!("{}.to_path_buf()", p.name),
                TypeRef::Bytes => format!("{}.to_vec()", p.name),
                TypeRef::String | TypeRef::Char if p.is_ref => format!("{}.to_string()", p.name),
                _ => format!("{}.clone()", p.name),
            };
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_async_capture_param.jinja",
                crate::alef_context! {
                    param_name => &p.name,
                    expr => &clone_expr,
                },
            ));
        }
        out.push('\n');
        if let Some(wb) = writeback {
            // The reply slot must be allocated *inside* the closure: `spawn_blocking` needs
            // `'static`, so the slot cannot be a borrow of the async frame. The closure returns
            // the slot with the result, and the write-back runs after the await against the
            // caller's `&mut` (the clone was consumed by the closure).
            out.push_str(&format!(
                "let _task = _SendFn(move || {{
    let mut _out_{name}: *mut std::ffi::c_char = std::ptr::null_mut();
    let __alef_body = (|| {{
",
                name = wb.name
            ));
            for line in sync_body.lines() {
                out.push_str(&format!("        {line}\n"));
            }
            out.push_str(&format!(
                "    }})();
    (__alef_body, _out_{name} as usize)
}});
",
                name = wb.name
            ));
            out.push_str(&format!(
                "let (__alef_result, __alef_out_{name}_addr) = tokio::task::spawn_blocking(move || _task.call())
.await
",
                name = wb.name
            ));
            // The `JoinError` handling must chain onto the awaited call, before the tuple is
            // destructured into `let` bindings: the `let _out_...` statement below cannot sit
            // between `.await` and its `.map_err`. ~keep
            if has_error {
                let spawn_error_constructor =
                    spec.make_error(&format!("format!(\"spawn_blocking failed in {method_name}: {{}}\", e)"));
                out.push_str(
                    crate::backends::ffi::template_env::render(
                        "ffi_async_map_err_method.jinja",
                        crate::alef_context! {
                            spawn_error_constructor => &spawn_error_constructor,
                        },
                    )
                    .trim_end(),
                );
                out.push_str(";\n");
            } else {
                out.push_str(
                    ".unwrap_or_else(|_| ((), 0usize));
",
                );
            }
            out.push_str(&format!(
                "let _out_{name} = __alef_out_{name}_addr as *mut std::ffi::c_char;
",
                name = wb.name
            ));
            if has_error {
                let inner_error_constructor = spec.make_error("e.to_string()");
                out.push_str(
                    "let __alef_result = __alef_result.map_err(|e: Box<dyn std::error::Error + Send + Sync>| ",
                );
                out.push_str(&inner_error_constructor);
                out.push_str(
                    ");
__alef_result?;
",
                );
                out.push_str(&self.gen_writeback_apply(
                    wb,
                    method,
                    spec,
                    "self.vtable",
                    &format!("__alef_wb_{}", wb.name),
                ));
                out.push_str(
                    "Ok(())
",
                );
            } else {
                out.push_str(&self.gen_writeback_apply(
                    wb,
                    method,
                    spec,
                    "self.vtable",
                    &format!("__alef_wb_{}", wb.name),
                ));
                out.push_str(
                    "__alef_result
",
                );
            }
            return out;
        }
        out.push_str(
            "let _task = _SendFn(move || {
",
        );
        out.push_str(
            "    // Inline the sync body:
",
        );
        for line in sync_body.lines() {
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_async_body_indent.jinja",
                crate::alef_context! {
                    line => line,
                },
            ));
        }
        out.push_str(
            "});
",
        );
        out.push_str(
            "tokio::task::spawn_blocking(move || _task.call())
",
        );
        out.push_str(
            ".await
",
        );
        if has_error {
            let inner_error_constructor = spec.make_error("e.to_string()");
            let spawn_error_constructor =
                spec.make_error(&format!("format!(\"spawn_blocking failed in {method_name}: {{}}\", e)"));
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_async_map_err_method.jinja",
                crate::alef_context! {
                    spawn_error_constructor => &spawn_error_constructor,
                },
            ));
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_async_box_error_map.jinja",
                crate::alef_context! {
                    inner_error_constructor => &inner_error_constructor,
                },
            ));
        } else {
            out.push_str(
                ".unwrap_or_else(|_| Default::default())
",
            );
        }
        out
    }

    fn gen_constructor(&self, spec: &TraitBridgeSpec) -> String {
        self.gen_constructor_impl(spec)
    }

    fn gen_registration_fn(&self, spec: &TraitBridgeSpec) -> String {
        self.gen_registration_fn_impl(spec)
    }

    fn gen_method_presence_check(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> Option<String> {
        if spec
            .bridge_config
            .ffi_skip_methods
            .iter()
            .any(|skip| skip == &method.name)
        {
            return None;
        }
        Some(format!("self.vtable.{}.is_some()", method.name))
    }

    fn gen_method_absence_check(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> Option<String> {
        if spec
            .bridge_config
            .ffi_skip_methods
            .iter()
            .any(|skip| skip == &method.name)
        {
            return None;
        }
        Some(format!("self.vtable.{}.is_none()", method.name))
    }

    fn bridge_impl_implements_unforwarded_defaulted_method(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> bool {
        // `gen_ffi_trait_impl` emits every non-skipped own method, including
        // non-forwardable defaulted ones, and registration requires their vtable slots.
        !spec
            .bridge_config
            .ffi_skip_methods
            .iter()
            .any(|skip| skip == &method.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::generators::trait_bridge::TraitBridgeGenerator;
    use crate::core::config::TraitBridgeConfig;
    use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
    use std::collections::HashMap;

    fn make_bridge_cfg_with_register(trait_name: &str) -> TraitBridgeConfig {
        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: trait_name.to_string(),
            super_trait: None,
            registry_getter: Some("my_lib::get_registry".to_string()),
            register_fn: Some(format!("register_{}", trait_name.to_lowercase())),
            unregister_fn: None,
            clear_fn: None,
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: Vec::new(),
            bind_via: crate::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
            ffi_skip_methods: Vec::new(),
        }
    }

    fn make_trait_def(name: &str, methods: Vec<MethodDef>) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            rust_path: format!("my_lib::{name}"),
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

    fn make_method_required(name: &str) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: Some("Box<dyn std::error::Error + Send + Sync>".to_string()),
            doc: String::new(),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            sanitized: false,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }
    }

    fn make_generator() -> FfiBridgeGenerator {
        FfiBridgeGenerator {
            prefix: "ml".to_string(),
            core_import: "my_lib".to_string(),
            type_paths: HashMap::new(),
            error_type: "MyError".to_string(),
            plugin_error_constructor: None,
            lifetime_type_names: std::collections::HashSet::new(),
        }
    }

    fn make_spec<'a>(trait_def: &'a TypeDef, bridge_cfg: &'a TraitBridgeConfig) -> TraitBridgeSpec<'a> {
        TraitBridgeSpec {
            trait_def,
            bridge_config: bridge_cfg,
            core_import: "my_lib",
            wrapper_prefix: "Ml",
            type_paths: HashMap::new(),
            lifetime_type_names: std::collections::HashSet::new(),
            error_type: "MyError".to_string(),
            error_constructor: "MyError::from({msg})".to_string(),
        }
    }

    #[test]
    fn constructor_generates_unsafe_new() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg_with_register("Backend");
        let trait_def = make_trait_def("Backend", vec![]);
        let spec = make_spec(&trait_def, &bridge_cfg);

        let out = generator.gen_constructor(&spec);
        assert!(out.contains("pub unsafe fn new("), "must generate unsafe new");
        assert!(out.contains("impl MlBackendBridge"), "must be in impl block");
    }

    #[test]
    fn register_fn_is_extern_c_no_mangle() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg_with_register("Backend");
        let trait_def = make_trait_def("Backend", vec![make_method_required("run")]);
        let spec = make_spec(&trait_def, &bridge_cfg);

        let out = generator.gen_registration_fn(&spec);
        assert!(out.contains("#[unsafe(no_mangle)]"), "must be no_mangle");
        assert!(
            out.contains("extern \"C\" fn ml_register_backend"),
            "must have correct name"
        );
        assert!(
            out.contains("extern \"C\" fn ml_unregister_backend"),
            "must have unregister fn"
        );
    }

    #[test]
    fn register_fn_validates_null_name() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg_with_register("Backend");
        let trait_def = make_trait_def("Backend", vec![]);
        let spec = make_spec(&trait_def, &bridge_cfg);

        let out = generator.gen_registration_fn(&spec);
        assert!(out.contains("if name.is_null()"), "must check name for null");
    }

    #[test]
    fn register_fn_validates_required_fn_ptrs() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg_with_register("Backend");
        let trait_def = make_trait_def("Backend", vec![make_method_required("run")]);
        let spec = make_spec(&trait_def, &bridge_cfg);

        let out = generator.gen_registration_fn(&spec);
        assert!(
            out.contains("vtable_ref.run.is_none()"),
            "must validate required fn ptr"
        );
    }

    #[test]
    fn trait_bridge_generator_foreign_object_type() {
        let generator = make_generator();
        assert_eq!(generator.foreign_object_type(), "*const std::ffi::c_void");
    }

    /// A fallible async method with a `&mut` writeback parameter allocates its reply slot inside
    /// the `spawn_blocking` closure, so the awaited result is a `(Result<_, _>, usize)` tuple. The
    /// `JoinError` mapping must chain directly onto the `.await`; emitting it after the
    /// `let _out_<name>` binding produced `let ... = spawn_blocking(...).await` followed by a bare
    /// `let _out_... = ...;` and then a `.map_err(...)` statement, which is not valid Rust.
    #[test]
    fn async_writeback_method_chains_join_error_mapping_before_out_slot() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg_with_register("PostProcessor");
        let mut method = make_method_required("process");
        method.is_async = true;
        method.params = vec![ParamDef {
            name: "document".to_string(),
            ty: TypeRef::Named("Document".to_string()),
            is_ref: true,
            is_mut: true,
            ..ParamDef::default()
        }];
        let trait_def = make_trait_def("PostProcessor", vec![method.clone()]);
        let spec = make_spec(&trait_def, &bridge_cfg);

        let body = generator.gen_async_method_body(&method, &spec);

        let chained = ".await
    .map_err(|e| MyError::from(format!(\"spawn_blocking failed in process: {}\", e)))?;
let _out_document";
        assert!(
            body.contains(chained),
            "the JoinError map_err must chain onto .await and terminate before the out slot binding;\nactual body:\n{body}"
        );

        let await_at = body
            .find(".await\n")
            .expect("awaited spawn_blocking call must be present");
        let map_err_at = body
            .find(".map_err(|e| MyError::from(format!(\"spawn_blocking failed in process: {}\", e)))?")
            .expect("JoinError map_err must be chained onto .await");
        let out_at = body
            .find("let _out_document")
            .expect("out slot binding must be present");
        let inner_at = body
            .find("let __alef_result = __alef_result.map_err(|e: Box<dyn std::error::Error + Send + Sync>|")
            .expect("inner error mapping must run after destructuring");

        assert!(
            await_at < map_err_at && map_err_at < out_at && out_at < inner_at,
            "the chained map_err must precede the out slot binding, which must precede the inner error map;\nactual body:\n{body}"
        );
    }
}
