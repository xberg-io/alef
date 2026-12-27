//! Java (Panama FFM) trait bridge code generation for plugin systems.
//!
//! Emits four files per `[[trait_bridges]]` entry (Path A - hand-authored interface approach):
//!
//! 1. `I{TraitName}.java` — managed interface users implement
//! 2. `{TraitName}Bridge.java` — Panama upcall-stub bridge class with nested
//!    static fields for the live-bridge registry plus
//!    `register{TraitName}` / `unregister{TraitName}` static helpers
//! 3. `{TraitName}Adapter.java` — wrapper implementing the interface, delegating to user impl
//!
//! The Adapter conforms to the hand-authored sealed interface, wrapping the user's
//! implementation and passing it through to native side during registration.
//!
//! All complex parameter and return marshalling goes through Jackson JSON, matching
//! how the FFI vtable receives values from native callers.

use crate::backends::ffi::trait_bridge::{returns_byte_buffer, returns_through_out_result};
use crate::core::ir::{MethodDef, PrimitiveType, TypeDef, TypeRef};
use ahash::AHashSet;
use heck::{ToPascalCase, ToSnakeCase};
use minijinja::Value;
use std::collections::HashSet;

use crate::backends::java::gen_bindings::marshal::gen_ffi_param_layout_with_enums;
use crate::backends::java::gen_bindings::trait_bridge_naming as naming;
use crate::backends::java::template_env;
use crate::backends::java::type_map::java_type;

mod slots;
use slots::{
    direct_return_for, format_unmarshal_param, java_param_name, java_type_visible, native_reply_slot,
    writeback_with_slot,
};

/// The two generated Java files for one trait bridge.
pub struct BridgeFiles {
    pub interface_content: String,
    pub bridge_content: String,
    /// Identity of every vtable slot the bridge class writes, in the order it writes
    /// them. Named after the corresponding Rust vtable struct field so a caller can
    /// diff it against [`crate::codegen::generators::trait_bridge::vtable_slot_names`].
    pub vtable_slot_names: Vec<String>,
}

/// Generate both the managed interface file and the bridge class file for one trait.
///
/// `unregister_fn` is the configured name of the host-crate unregister function (e.g.
/// `"unregister_text_backend"`). When `Some`, a `public static void unregister{Trait}(String
/// name)` helper is emitted in the bridge class. When `None`, the method is omitted.
///
/// `clear_fn` is the configured name of the host-crate clear-all function (e.g.
/// `"clear_text_backends"`). When `Some`, a `public static void clearAll{Trait}()` helper is
/// emitted. When `None`, the method is omitted.
#[allow(clippy::too_many_arguments)]
pub fn gen_trait_bridge_files(
    trait_def: &TypeDef,
    prefix: &str,
    package: &str,
    has_super_trait: bool,
    unregister_fn: Option<&str>,
    clear_fn: Option<&str>,
    visible_type_names: &HashSet<&str>,
    excluded_types: &HashSet<String>,
    ffi_skip_methods: &[String],
) -> BridgeFiles {
    gen_trait_bridge_files_with_opaque(
        trait_def,
        prefix,
        package,
        has_super_trait,
        unregister_fn,
        clear_fn,
        visible_type_names,
        excluded_types,
        ffi_skip_methods,
        &HashSet::new(),
    )
}

/// Like [`gen_trait_bridge_files`], with the API's opaque type names so a `&mut` opaque handle
/// parameter is not treated as a JSON write-back document.
#[allow(clippy::too_many_arguments)]
pub fn gen_trait_bridge_files_with_opaque(
    trait_def: &TypeDef,
    prefix: &str,
    package: &str,
    has_super_trait: bool,
    unregister_fn: Option<&str>,
    clear_fn: Option<&str>,
    visible_type_names: &HashSet<&str>,
    excluded_types: &HashSet<String>,
    ffi_skip_methods: &[String],
    opaque_types: &HashSet<String>,
) -> BridgeFiles {
    let (bridge_content, vtable_slot_names) = gen_bridge_file(
        trait_def,
        prefix,
        package,
        has_super_trait,
        unregister_fn,
        clear_fn,
        visible_type_names,
        excluded_types,
        ffi_skip_methods,
        opaque_types,
    );
    BridgeFiles {
        interface_content: gen_interface_file(
            trait_def,
            package,
            has_super_trait,
            visible_type_names,
            excluded_types,
            ffi_skip_methods,
            opaque_types,
        ),
        bridge_content,
        vtable_slot_names,
    }
}

/// Generate a wrapper class file that implements the hand-authored sealed interface.
///
/// This file contains a Bridge wrapper class that:
/// 1. Implements the hand-authored interface (e.g., IDocumentExtractor)
/// 2. Takes the user impl in constructor
/// 3. Delegates all method calls to the user impl
///
/// The Bridge class is what the registration function passes to native side.
///
/// Note: The Adapter does not need to import List or Map since it only delegates to impl.
/// The interface itself declares the required imports for those types. This prevents
/// checkstyle unused-import warnings when methods don't actually use generic containers.
pub fn gen_trait_adapter_bridge_file(
    trait_def: &TypeDef,
    package: &str,
    has_super_trait: bool,
    visible_type_names: &HashSet<&str>,
    excluded_types: &HashSet<String>,
    ffi_skip_methods: &[String],
) -> String {
    gen_trait_adapter_bridge_file_with_opaque(
        trait_def,
        package,
        has_super_trait,
        visible_type_names,
        excluded_types,
        ffi_skip_methods,
        &HashSet::new(),
    )
}

/// Like [`gen_trait_adapter_bridge_file`], with the API's opaque type names.
pub fn gen_trait_adapter_bridge_file_with_opaque(
    trait_def: &TypeDef,
    package: &str,
    has_super_trait: bool,
    visible_type_names: &HashSet<&str>,
    excluded_types: &HashSet<String>,
    ffi_skip_methods: &[String],
    opaque_types: &HashSet<String>,
) -> String {
    let trait_pascal = trait_def.name.to_pascal_case();
    let bridge_class = format!("{trait_pascal}Adapter");
    let interface_name = format!("I{trait_pascal}");

    let skipped: HashSet<&str> = ffi_skip_methods.iter().map(|s| s.as_str()).collect();
    let bridge_methods: Vec<&MethodDef> = trait_def
        .methods
        .iter()
        .filter(|m| m.trait_source.is_none() && !skipped.contains(m.name.as_str()))
        .collect();

    let mut methods_code = String::new();

    if has_super_trait {
        methods_code.push_str("    @Override\n");
        methods_code.push_str("    public String name() {\n");
        methods_code.push_str("        return impl.name();\n");
        methods_code.push_str("    }\n\n");

        methods_code.push_str("    @Override\n");
        methods_code.push_str("    public String version() {\n");
        methods_code.push_str("        return impl.version();\n");
        methods_code.push_str("    }\n\n");

        methods_code.push_str("    @Override\n");
        methods_code.push_str("    public void initialize() throws Exception {\n");
        methods_code.push_str("        impl.initialize();\n");
        methods_code.push_str("    }\n\n");

        methods_code.push_str("    @Override\n");
        methods_code.push_str("    public void shutdown() throws Exception {\n");
        methods_code.push_str("        impl.shutdown();\n");
        methods_code.push_str("    }\n\n");
    }

    for method in &bridge_methods {
        let method_name = &method.name;
        let writeback = writeback_with_slot(method, opaque_types);
        let return_type_str = match writeback {
            Some(wb) => java_type_visible(&wb.ty, visible_type_names, excluded_types),
            None => java_type_visible(&method.return_type, visible_type_names, excluded_types),
        };

        let params_str = method
            .params
            .iter()
            .map(|p| {
                format!(
                    "{} {}",
                    java_type_visible(&p.ty, visible_type_names, excluded_types),
                    java_param_name(&p.name)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");

        let call_args: Vec<String> = method.params.iter().map(|p| java_param_name(&p.name)).collect();
        let call_args_str = call_args.join(", ");

        methods_code.push_str("    @Override\n");
        methods_code.push_str(&format!(
            "    public {} {}({}) throws Exception {{\n",
            return_type_str, method_name, params_str
        ));

        if writeback.is_none() && matches!(method.return_type, TypeRef::Unit) {
            methods_code.push_str(&format!("        impl.{}({});\n", method_name, call_args_str));
        } else {
            methods_code.push_str(&format!("        return impl.{}({});\n", method_name, call_args_str));
        }

        methods_code.push_str("    }\n\n");
    }

    let mut needs_list = false;
    let mut needs_map = false;

    fn check_type_needs_list_or_map(ty: &TypeRef) -> (bool, bool) {
        match ty {
            TypeRef::Vec(_) => (true, false),
            TypeRef::Map(_, _) => (false, true),
            TypeRef::Optional(inner) => check_type_needs_list_or_map(inner),
            _ => (false, false),
        }
    }

    for method in &bridge_methods {
        let (ret_list, ret_map) = check_type_needs_list_or_map(&method.return_type);
        needs_list = needs_list || ret_list;
        needs_map = needs_map || ret_map;

        for param in &method.params {
            let (param_list, param_map) = check_type_needs_list_or_map(&param.ty);
            needs_list = needs_list || param_list;
            needs_map = needs_map || param_map;
        }
    }

    let mut imports: Vec<&str> = vec![];
    if needs_list {
        imports.push("java.util.List");
    }
    if needs_map {
        imports.push("java.util.Map");
    }

    let ctx = crate::alef_context! {
        package => package,
        imports => imports,
        bridge_class => &bridge_class,
        interface_name => &interface_name,
        methods_code => &methods_code,
    };

    template_env::render("trait_adapter_bridge.jinja", ctx)
}

/// Generate the Java `unregister{Trait}` static helper body.
///
/// Returns an empty string when `unregister_fn` is `None` (opt-in; not all bridges need it).
/// The emitted method calls `NativeLib.{PREFIX}_UNREGISTER_{TRAIT}` via Panama FFM, mirrors
/// the local registry removal, and closes the bridge's arena.
pub fn gen_unregistration_fn(
    trait_pascal: &str,
    trait_snake_upper: &str,
    prefix_upper: &str,
    bridge_class: &str,
    registry_field: &str,
    unregister_fn: Option<&str>,
) -> String {
    if unregister_fn.is_none() {
        return String::new();
    }
    template_env::render(
        "bridge_unregister_method.jinja",
        crate::alef_context! {
            trait_pascal => trait_pascal,
            trait_snake_upper => trait_snake_upper,
            prefix_upper => prefix_upper,
            bridge_class => bridge_class,
            registry_field => registry_field,
            unregister_method_name => naming::unregister_method_name(trait_pascal),
        },
    )
}

/// Generate the Java `clear{Plural}` static helper body.
///
/// Returns an empty string when `clear_fn` is `None` (opt-in). The emitted method calls
/// `NativeLib.{PREFIX}_CLEAR_{TRAIT}` via Panama FFM (no arguments other than the out-error
/// pointer), then closes and removes every live bridge from the local registry.
///
/// The method name is derived from `clear_fn` (e.g., `clear_renderers` → `clearRenderers`)
/// to match the Rust function name convention where the plural is explicit.
pub fn gen_clear_fn(
    trait_pascal: &str,
    trait_snake_upper: &str,
    prefix_upper: &str,
    bridge_class: &str,
    registry_field: &str,
    clear_fn: Option<&str>,
) -> String {
    if clear_fn.is_none() {
        return String::new();
    }
    let method_name = clear_fn.map(naming::clear_method_name).unwrap_or_default();

    template_env::render(
        "bridge_clear_method.jinja",
        crate::alef_context! {
            trait_pascal => trait_pascal,
            trait_snake_upper => trait_snake_upper,
            prefix_upper => prefix_upper,
            bridge_class => bridge_class,
            registry_field => registry_field,
            method_name => &method_name,
        },
    )
}

/// Generate the standalone managed `I{Trait}` interface compilation unit.
fn gen_interface_file(
    trait_def: &TypeDef,
    package: &str,
    has_super_trait: bool,
    visible_type_names: &HashSet<&str>,
    excluded_types: &HashSet<String>,
    ffi_skip_methods: &[String],
    opaque_types: &HashSet<String>,
) -> String {
    let trait_pascal = trait_def.name.to_pascal_case();

    let skipped: HashSet<&str> = ffi_skip_methods.iter().map(|s| s.as_str()).collect();

    let methods: Vec<Value> = trait_def
        .methods
        .iter()
        .filter(|m| !skipped.contains(m.name.as_str()))
        .map(|m| {
            let writeback = writeback_with_slot(m, opaque_types);
            let return_type_str = match writeback {
                Some(wb) => java_type_visible(&wb.ty, visible_type_names, excluded_types),
                None => java_type_visible(&m.return_type, visible_type_names, excluded_types),
            };
            let params_str = m
                .params
                .iter()
                .map(|p| {
                    format!(
                        "{} {}",
                        java_type_visible(&p.ty, visible_type_names, excluded_types),
                        java_param_name(&p.name)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            crate::alef_context! {
                javadoc => format!("/** {}. */", m.name),
                signature => format!("{} {}({}) throws Exception", return_type_str, m.name, params_str),
                is_default => m.has_default_impl,
                method_name => &m.name,
            }
        })
        .collect();

    let methods_body: String = methods
        .iter()
        .filter_map(|m| m.get_attr("signature").ok())
        .map(|sig| sig.to_string())
        .collect::<Vec<_>>()
        .join("\n");

    let needs_list = methods_body.contains("List<");
    let needs_map = methods_body.contains("Map<");

    let ctx = crate::alef_context! {
        package => package,
        needs_list => needs_list,
        needs_map => needs_map,
        trait_pascal => &trait_pascal,
        has_super_trait => has_super_trait,
        methods => methods,
    };

    template_env::render("trait_interface.jinja", ctx)
}

/// Generate the bridge class compilation unit with upcall stubs, registry, and
/// register/unregister/clear helpers all nested inside the public top-level class.
///
/// Returns the file content plus the identity of each vtable slot in write order,
/// so the caller can prove the emitted layout matches the Rust vtable struct.
#[allow(clippy::too_many_arguments)]
fn gen_bridge_file(
    trait_def: &TypeDef,
    prefix: &str,
    package: &str,
    has_super_trait: bool,
    unregister_fn: Option<&str>,
    clear_fn: Option<&str>,
    visible_type_names: &HashSet<&str>,
    excluded_types: &HashSet<String>,
    ffi_skip_methods: &[String],
    opaque_types: &HashSet<String>,
) -> (String, Vec<String>) {
    let trait_pascal = naming::trait_pascal(&trait_def.name);
    let trait_snake = trait_def.name.to_snake_case();
    let prefix_upper = prefix.to_uppercase();
    let registry_field = format!("{}_BRIDGES", trait_snake.to_uppercase());
    let bridge_class = naming::bridge_class_name(&trait_pascal);

    let direct_return = |method: &MethodDef| -> Option<DirectReturn> {
        if method.error_type.is_some() {
            return None;
        }
        direct_return_for(&method.return_type)
    };

    let bridge_methods = crate::codegen::generators::trait_bridge::own_vtable_methods(trait_def, ffi_skip_methods);
    let has_default_methods = bridge_methods.iter().any(|m| m.has_default_impl);

    let lifecycle_methods: Vec<Value> = if has_super_trait {
        vec![
            crate::alef_context! {
                signature => "int handleName(MemorySegment userData, MemorySegment outName, MemorySegment outError)",
                body => "outName.reinterpret(ValueLayout.ADDRESS.byteSize()).set(ValueLayout.ADDRESS, 0, allocateCallbackString(impl.name()))",
                error_return => "1",
                void_call => true,
                success_return => "0",
            },
            crate::alef_context! {
                signature => "int handleVersion(MemorySegment userData, MemorySegment outVersion, MemorySegment outError)",
                body => "outVersion.reinterpret(ValueLayout.ADDRESS.byteSize()).set(ValueLayout.ADDRESS, 0, allocateCallbackString(impl.version()))",
                error_return => "1",
                void_call => true,
                success_return => "0",
            },
            crate::alef_context! {
                signature => "int handleInitialize(MemorySegment userData, MemorySegment outError)",
                body => "impl.initialize()",
                error_return => "1",
                void_call => true,
                success_return => "0",
            },
            crate::alef_context! {
                signature => "int handleShutdown(MemorySegment userData, MemorySegment outError)",
                body => "impl.shutdown()",
                error_return => "1",
                void_call => true,
                success_return => "0",
            },
        ]
    } else {
        vec![]
    };

    // The vtable leads with its destructors, after `struct_size`: `vtable_slot_names` order.
    let mut stubs: Vec<Value> = vec![
        crate::alef_context! {
            var_name => "stubFreeString",
            pascal_name => "FreeString",
            handle_name => "freeString",
            return_type => "void.class",
            method_type_params => "MemorySegment.class",
            descriptor_return => "ValueLayout.ADDRESS",
            descriptor_params => "ValueLayout.ADDRESS",
            returns_void => true,
            is_default => false,
            method_name => "",
        },
        crate::alef_context! {
            pascal_name => "FreeUserData",
            shared_segment => "FREE_USER_DATA_STUB",
        },
    ];
    let mut slot_names: Vec<String> = vec!["free_string".to_string(), "free_user_data".to_string()];
    if has_super_trait {
        let lifecycle_stubs = vec![
            (
                "Name",
                "int.class",
                "ValueLayout.JAVA_INT",
                ", MemorySegment.class, MemorySegment.class",
            ),
            (
                "Version",
                "int.class",
                "ValueLayout.JAVA_INT",
                ", MemorySegment.class, MemorySegment.class",
            ),
            (
                "Initialize",
                "int.class",
                "ValueLayout.JAVA_INT",
                ", MemorySegment.class",
            ),
            ("Shutdown", "int.class", "ValueLayout.JAVA_INT", ", MemorySegment.class"),
        ];
        for (pascal, return_type, descriptor_return, extra_param) in lifecycle_stubs {
            let handle = format!("handle{pascal}");
            let var_name = format!("stub{pascal}");
            let extra_descriptor = if pascal == "Name" || pascal == "Version" {
                ", ValueLayout.ADDRESS, ValueLayout.ADDRESS"
            } else if pascal == "Initialize" || pascal == "Shutdown" {
                ", ValueLayout.ADDRESS"
            } else {
                ""
            };
            stubs.push(crate::alef_context! {
                var_name => &var_name,
                pascal_name => pascal,
                handle_name => &handle,
                return_type => return_type,
                method_type_params => format!("MemorySegment.class{extra_param}"),
                descriptor_return => descriptor_return,
                descriptor_params => format!("ValueLayout.ADDRESS{extra_descriptor}"),
                returns_void => false,
                is_default => false,
                method_name => "",
            });
            slot_names.push(format!("{}_fn", pascal.to_snake_case()));
        }
    }

    for method in &bridge_methods {
        let method_pascal = method.name.to_pascal_case();
        let handle_name = format!("handle{method_pascal}");
        let stub_name = format!("stub{method_pascal}");
        slot_names.push(method.name.clone());

        let mut method_type_params = vec!["MemorySegment.class".to_string()];
        let direct = direct_return(method);
        let has_error = method.error_type.is_some();
        let reply_slot = native_reply_slot(method);

        let has_out_result = returns_through_out_result(&method.return_type, has_error);
        let has_out_error = has_error || has_out_result;

        for param in &method.params {
            let class_literal = match &param.ty {
                TypeRef::Primitive(PrimitiveType::Bool) => "int.class".to_string(),
                TypeRef::Primitive(p) => format!("{}.class", java_type(&TypeRef::Primitive(p.clone()))),
                TypeRef::Duration => "long.class".to_string(),
                _ => "MemorySegment.class".to_string(),
            };
            method_type_params.push(class_literal);
            if matches!(param.ty, TypeRef::Bytes) {
                method_type_params.push("long.class".to_string());
            }
            if reply_slot.is_some_and(|slot| slot.name == param.name) {
                // The FFI vtable places `out_<param>` immediately after the parameter (and its
                // bytes-length companion), before any trailing out_result/out_error.
                method_type_params.push("MemorySegment.class".to_string());
            }
        }
        if has_out_result {
            method_type_params.push("MemorySegment.class".to_string());
        }
        if returns_byte_buffer(&method.return_type) {
            method_type_params.push("MemorySegment.class".to_string());
        }
        if has_out_error {
            method_type_params.push("MemorySegment.class".to_string());
        }

        let mut func_desc_params = vec!["ValueLayout.ADDRESS".to_string()];
        for param in &method.params {
            let ffi_layout = match &param.ty {
                // `upcallStub` requires the method type to be exactly the descriptor's carriers. ~keep
                TypeRef::Primitive(_) => gen_ffi_param_layout_with_enums(&param.ty, &AHashSet::new()),
                TypeRef::Duration => "ValueLayout.JAVA_LONG".to_string(),
                _ => "ValueLayout.ADDRESS".to_string(),
            };
            func_desc_params.push(ffi_layout);
            if matches!(param.ty, TypeRef::Bytes) {
                func_desc_params.push("ValueLayout.JAVA_LONG".to_string());
            }
            if reply_slot.is_some_and(|slot| slot.name == param.name) {
                func_desc_params.push("ValueLayout.ADDRESS".to_string());
            }
        }
        if has_out_result {
            func_desc_params.push("ValueLayout.ADDRESS".to_string());
        }
        if returns_byte_buffer(&method.return_type) {
            func_desc_params.push("ValueLayout.ADDRESS".to_string());
        }
        if has_out_error {
            func_desc_params.push("ValueLayout.ADDRESS".to_string());
        }

        match direct {
            Some(d) => stubs.push(crate::alef_context! {
                var_name => &stub_name,
                pascal_name => &method_pascal,
                handle_name => &handle_name,
                return_type => d.method_type_class,
                method_type_params => method_type_params.join(", "),
                descriptor_return => d.descriptor,
                descriptor_params => func_desc_params.join(", "),
                returns_void => d.returns_void,
                is_default => method.has_default_impl,
                method_name => &method.name,
            }),
            None => stubs.push(crate::alef_context! {
                var_name => &stub_name,
                pascal_name => &method_pascal,
                handle_name => &handle_name,
                return_type => "int.class",
                method_type_params => method_type_params.join(", "),
                descriptor_return => "ValueLayout.JAVA_INT",
                descriptor_params => func_desc_params.join(", "),
                returns_void => false,
                is_default => method.has_default_impl,
                method_name => &method.name,
            }),
        }
    }

    let methods: Vec<Value> = bridge_methods
        .iter()
        .map(|method| {
            let handle = format!("handle{}", method.name.to_pascal_case());
            let mut sig_params = vec!["MemorySegment userData".to_string()];
            let direct = direct_return(method);
            let has_error = method.error_type.is_some();
            let writeback = writeback_with_slot(method, opaque_types);
            let has_out_result = returns_through_out_result(&method.return_type, has_error);
            let has_out_error = has_error || has_out_result;
            for param in &method.params {
                let local = java_param_name(&param.name);
                match &param.ty {
                    TypeRef::Primitive(PrimitiveType::Bool) => {
                        sig_params.push(format!("int {local}_raw"));
                    }
                    TypeRef::Primitive(p) => {
                        sig_params.push(format!("{} {local}", java_type(&TypeRef::Primitive(p.clone()))));
                    }
                    TypeRef::Duration => {
                        sig_params.push(format!("long {local}"));
                    }
                    _ => {
                        sig_params.push(format!("MemorySegment {local}_in"));
                    }
                }
                if matches!(param.ty, TypeRef::Bytes) {
                    sig_params.push(format!("long {local}Len"));
                }
                if native_reply_slot(method).is_some_and(|slot| slot.name == param.name) {
                    sig_params.push(format!("MemorySegment out{}", param.name.to_pascal_case()));
                }
            }
            if has_out_result {
                sig_params.push("MemorySegment outResult".to_string());
            }
            let byte_result = returns_byte_buffer(&method.return_type);
            if byte_result {
                sig_params.push("MemorySegment outResultLen".to_string());
            }
            if has_out_error {
                sig_params.push("MemorySegment outError".to_string());
            }

            let mut unmarshal_params: Vec<String> = vec![];
            for param in &method.params {
                let local = java_param_name(&param.name);
                if matches!(param.ty, TypeRef::Primitive(PrimitiveType::Bool)) {
                    unmarshal_params.push(format!("boolean {local} = {local}_raw != 0;"));
                } else if !matches!(param.ty, TypeRef::Primitive(_) | TypeRef::Duration) {
                    let segment = format!("{local}_in");
                    if let TypeRef::Named(name) = &param.ty
                        && (!visible_type_names.contains(name.as_str()) || excluded_types.contains(name))
                    {
                        unmarshal_params.push(format_unmarshal_param(&local, &segment, &TypeRef::String, None));
                        continue;
                    }
                    let bytes_len = if matches!(param.ty, TypeRef::Bytes) {
                        Some(format!("{local}Len"))
                    } else {
                        None
                    };
                    unmarshal_params.push(format_unmarshal_param(
                        &local,
                        &segment,
                        &param.ty,
                        bytes_len.as_deref(),
                    ));
                }
            }

            let java_args: Vec<String> = method.params.iter().map(|p| java_param_name(&p.name)).collect();
            let has_return = !matches!(method.return_type, TypeRef::Unit);
            let return_type_str = if has_return {
                java_type_visible(&method.return_type, visible_type_names, excluded_types)
            } else {
                String::new()
            };
            let is_hidden =
                |name: &String| !visible_type_names.contains(name.as_str()) || excluded_types.contains(name);
            let raw_result = match &method.return_type {
                TypeRef::String | TypeRef::Char | TypeRef::Path => true,
                TypeRef::Named(name) => is_hidden(name),
                // An excluded type is already JSON text; only its absence needs spelling.
                TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Named(name) if is_hidden(name)),
                _ => false,
            };
            let raw_expr = if matches!(method.return_type, TypeRef::Optional(_)) {
                "callbackResult == null ? \"null\" : callbackResult"
            } else {
                "callbackResult"
            };
            let json_expr = result_json_expr(&method.return_type);

            let call = format!("impl.{}({})", method.name, java_args.join(", "));
            let (is_direct, direct_sig_return, direct_return_stmt, direct_default_stmt) = match &direct {
                Some(d) => {
                    let direct_stmt = if writeback.is_some() {
                        let wb_ty = writeback
                            .map(|wb| java_type_visible(&wb.ty, visible_type_names, excluded_types))
                            .unwrap_or_default();
                        format!("{wb_ty} __alef_wb_result = {call};")
                    } else if d.returns_void {
                        format!("{call};")
                    } else {
                        d.return_stmt(&call)
                    };
                    (
                        true,
                        d.java_sig,
                        direct_stmt,
                        if d.returns_void {
                            String::new()
                        } else {
                            format!("return {};", d.default_literal)
                        },
                    )
                }
                None => (false, "", String::new(), String::new()),
            };

            crate::alef_context! {
                name => &method.name,
                handle_name => &handle,
                sig_params => sig_params.join(", "),
                unmarshal_params => unmarshal_params,
                return_type => &return_type_str,
                call_args => java_args.join(", "),
                has_return => has_return,
                raw_result => raw_result,
                raw_expr => raw_expr,
                json_expr => &json_expr,
                direct => is_direct,
                direct_sig_return => direct_sig_return,
                direct_return_stmt => direct_return_stmt,
                direct_default_stmt => direct_default_stmt,
                marshal_result => has_out_result,
                byte_result => byte_result,
                has_out_error => has_out_error,
                writeback_local => writeback.map(|wb| java_param_name(&wb.name)),
                writeback_out => writeback.map(|wb| format!("out{}", wb.name.to_pascal_case())),
                writeback_return_type => writeback.map(|wb| {
                    java_type_visible(&wb.ty, visible_type_names, excluded_types)
                }),
                writeback_serialize => writeback.map(|wb| {
                    let raw = match &wb.ty {
                        TypeRef::Named(name) => {
                            !visible_type_names.contains(name.as_str()) || excluded_types.contains(name)
                        }
                        _ => false,
                    };
                    if raw {
                        "__alef_wb_result"
                    } else {
                        "JSON.writeValueAsString(__alef_wb_result)"
                    }
                }),
                writeback_raw => writeback.is_some_and(|wb| match &wb.ty {
                    TypeRef::Named(name) => {
                        !visible_type_names.contains(name.as_str()) || excluded_types.contains(name)
                    }
                    _ => false,
                }),
            }
        })
        .collect();

    let num_methods = bridge_methods.len();
    let num_super_slots = if has_super_trait { 4usize } else { 0usize };

    // Size the struct layout from the stubs actually written rather than recomputing
    // the arithmetic: the template writes stub `i` at `(i + 1) * ADDRESS.byteSize()`, past
    // `struct_size`, so a layout narrower than the stub list would place the final upcall past the
    // allocation. ~keep
    let num_vtable_fields = stubs.len();
    let register_takes_name = has_super_trait;

    let trait_snake_upper = trait_snake.to_uppercase();
    let unregister_method = gen_unregistration_fn(
        &trait_pascal,
        &trait_snake_upper,
        &prefix_upper,
        &bridge_class,
        &registry_field,
        unregister_fn,
    );
    let clear_method = gen_clear_fn(
        &trait_pascal,
        &trait_snake_upper,
        &prefix_upper,
        &bridge_class,
        &registry_field,
        clear_fn,
    );

    let methods_body: String = methods
        .iter()
        .flat_map(|m| {
            let ret = m
                .get_attr("return_type")
                .ok()
                .map(|v| v.to_string())
                .unwrap_or_default();
            let unmarshal = m
                .get_attr("unmarshal_params")
                .ok()
                .map(|v| v.to_string())
                .unwrap_or_default();
            [ret, unmarshal]
        })
        .collect::<Vec<_>>()
        .join("\n");

    let needs_list = methods_body.contains("List<");
    let needs_map = methods_body.contains("Map<");

    let ctx = crate::alef_context! {
        package => package,
        needs_list => needs_list,
        needs_map => needs_map,
        has_default_methods => has_default_methods,
        trait_pascal => &trait_pascal,
        trait_snake_upper => &trait_snake_upper,
        bridge_class => &bridge_class,
        registry_field => &registry_field,
        prefix_upper => &prefix_upper,
        num_methods => num_methods,
        num_super_slots => num_super_slots,
        num_vtable_fields => num_vtable_fields,
        has_byte_results => bridge_methods.iter().any(|m| returns_byte_buffer(&m.return_type)),
        vtable_layout_fields_list => std::iter::once("ValueLayout.JAVA_LONG")
            .chain(std::iter::repeat_n("ValueLayout.ADDRESS", num_vtable_fields))
            .collect::<Vec<_>>(),
        lifecycle_methods => lifecycle_methods,
        stubs => stubs,
        methods => methods,
        register_takes_name => register_takes_name,
        register_method_name => naming::register_method_name(&trait_pascal),
        name_expr => if has_super_trait { "impl.name()" } else { "name" },
        unregister_method => &unregister_method,
        clear_method => &clear_method,
    };

    (template_env::render("trait_bridge.jinja", ctx), slot_names)
}

/// The expression serialising `callbackResult` for `out_result`. Java has no unsigned types, so a
/// value with the high bit set would otherwise be written as a negative number Rust rejects. ~keep
fn result_json_expr(ty: &TypeRef) -> String {
    let (inner, optional) = match ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    let unsigned = match inner {
        TypeRef::Primitive(PrimitiveType::U8) => "String.valueOf(Byte.toUnsignedInt(callbackResult))",
        TypeRef::Primitive(PrimitiveType::U16) => "String.valueOf(Short.toUnsignedInt(callbackResult))",
        TypeRef::Primitive(PrimitiveType::U32) => "Integer.toUnsignedString(callbackResult)",
        TypeRef::Primitive(PrimitiveType::U64 | PrimitiveType::Usize) => "Long.toUnsignedString(callbackResult)",
        _ => return "JSON.writeValueAsString(callbackResult)".to_string(),
    };
    if optional {
        format!("callbackResult == null ? \"null\" : {unsigned}")
    } else {
        unsigned.to_string()
    }
}

/// Shape of a direct-value (non-JSON-convention) trait-method return.
///
/// Mirrors `ffi::trait_bridge::c_return_convention`'s infallible-simple branch:
/// integer primitives (and Duration millis) return as 64-bit values, floats as
/// themselves, Unit as void. Integer layouts are promoted to `JAVA_LONG` for
/// the same JBR Win64 Panama reason documented on `java_ffi_type`.
struct DirectReturn {
    /// FunctionDescriptor return layout, e.g. `ValueLayout.JAVA_LONG`. Unused for void.
    descriptor: &'static str,
    /// MethodType return class literal, e.g. `long.class` / `void.class`.
    method_type_class: &'static str,
    /// Java handler signature return type, e.g. `long` / `void`.
    java_sig: &'static str,
    /// Default value returned when the host throws, e.g. `0L`. Empty for void.
    default_literal: &'static str,
    /// Wrap the `impl.method(args)` call expression into a return value
    /// (boolean -> 1L/0L, Optional -> orElse(default)).
    wrap: DirectWrap,
    returns_void: bool,
}

enum DirectWrap {
    /// `return <call>;` (implicit numeric widening covers narrow ints).
    Plain,
    /// `return <call> ? 1L : 0L;`
    BoolToLong,
}

impl DirectReturn {
    fn return_stmt(&self, call: &str) -> String {
        match self.wrap {
            DirectWrap::Plain => format!("return {call};"),
            DirectWrap::BoolToLong => format!("return {call} ? 1L : 0L;"),
        }
    }
}

#[cfg(test)]
mod tests;
