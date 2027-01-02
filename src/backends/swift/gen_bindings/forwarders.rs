use crate::backends::swift::gen_bindings::bridge_artifacts::already_emitted_top_level_names;
use crate::backends::swift::gen_bindings::bridged_call::bridged_call;
use crate::backends::swift::gen_bindings::client::emit_doc_comment;
use crate::backends::swift::gen_rust_crate::type_bridge::{
    compute_handle_returned_types, forces_fallible_argument_bridge, result_ok_needs_json_bridge_with_handles,
};
use crate::backends::swift::naming::swift_rust_shim_ident as swift_ident;
use crate::core::config::{BridgeBinding, Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, PrimitiveType, TypeRef};
use heck::ToLowerCamelCase;
use std::collections::HashSet;

mod capsule;
mod enum_params;
mod writeback;

use enum_params::enum_param_conversion;
pub(super) use enum_params::{EnumParamTypes, ForwarderParamTypes, data_enum_from_bridge, enum_container_suffix};

pub(super) struct ForwarderArg {
    pub(super) setup_line: Option<String>,
    pub(super) arg_expr: String,
}

pub(super) struct FreeFunctionForwarderContext<'a> {
    handle_returned_types: &'a HashSet<String>,
    error_type_name: &'a str,
    client_class_names: &'a HashSet<String>,
    owned_vector_types: &'a HashSet<String>,
}

fn forwarder_param_signature(
    ty: &TypeRef,
    swift_param_name: &str,
    optional: bool,
    known_dto_names: &std::collections::HashSet<String>,
    enums: EnumParamTypes<'_>,
) -> (String, ForwarderArg) {
    let inner_ty = if optional {
        if let TypeRef::Optional(inner) = ty {
            inner.as_ref().clone()
        } else {
            ty.clone()
        }
    } else {
        ty.clone()
    };
    let make_optional = |inner: &str| -> String {
        if optional || matches!(ty, TypeRef::Optional(_)) {
            format!("{inner}?")
        } else {
            inner.to_string()
        }
    };
    let is_optional = optional || matches!(ty, TypeRef::Optional(_));
    match &inner_ty {
        TypeRef::Named(name) if enums.all.contains(name) => {
            let local = format!("_rb_{swift_param_name}");
            (
                make_optional(name),
                ForwarderArg {
                    setup_line: Some(enum_param_conversion(
                        swift_param_name,
                        &local,
                        false,
                        is_optional,
                        enums.unit.contains(name),
                    )),
                    arg_expr: local,
                },
            )
        }
        TypeRef::Bytes => {
            let swift_ty = make_optional("[UInt8]");
            let local = format!("_rb_{swift_param_name}");
            let setup = if optional || matches!(ty, TypeRef::Optional(_)) {
                Some(format!(
                    "let {local} = {swift_param_name}.map {{ bytes -> RustVec<UInt8> in let __alefVec = RustVec<UInt8>(); for b in bytes {{ __alefVec.push(value: b) }}; return __alefVec }}"
                ))
            } else {
                Some(format!(
                    "let {local}: RustVec<UInt8> = {{ let __alefVec = RustVec<UInt8>(); for b in {swift_param_name} {{ __alefVec.push(value: b) }}; return __alefVec }}()"
                ))
            };
            (
                swift_ty,
                ForwarderArg {
                    setup_line: setup,
                    arg_expr: local,
                },
            )
        }
        TypeRef::Vec(elem) => match elem.as_ref() {
            TypeRef::Named(name) if enums.all.contains(name) => {
                let local = format!("_rb_{swift_param_name}");
                (
                    make_optional(&format!("[{name}]")),
                    ForwarderArg {
                        setup_line: Some(enum_param_conversion(
                            swift_param_name,
                            &local,
                            true,
                            is_optional,
                            enums.unit.contains(name),
                        )),
                        arg_expr: local,
                    },
                )
            }
            TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json => {
                let (swift_ty, text) = if matches!(elem.as_ref(), TypeRef::Char) {
                    (make_optional("[Character]"), "String(s)")
                } else {
                    (make_optional("[String]"), "s")
                };
                let local = format!("_rb_{swift_param_name}");
                let setup = if optional || matches!(ty, TypeRef::Optional(_)) {
                    Some(format!(
                        "let {local} = {swift_param_name}.map {{ strs -> RustVec<RustString> in let __alefVec = RustVec<RustString>(); for s in strs {{ __alefVec.push(value: RustString({text})) }}; return __alefVec }}"
                    ))
                } else {
                    Some(format!(
                        "let {local}: RustVec<RustString> = {{ let __alefVec = RustVec<RustString>(); for s in {swift_param_name} {{ __alefVec.push(value: RustString({text})) }}; return __alefVec }}()"
                    ))
                };
                (
                    swift_ty,
                    ForwarderArg {
                        setup_line: setup,
                        arg_expr: local,
                    },
                )
            }
            TypeRef::Primitive(_) => {
                let inner = super::overloads::swift_type_name(elem);
                let swift_ty = make_optional(&format!("[{inner}]"));
                let local = format!("_rb_{swift_param_name}");
                let setup = if optional || matches!(ty, TypeRef::Optional(_)) {
                    Some(format!(
                        "let {local} = {swift_param_name}.map {{ xs -> RustVec<{inner}> in let __alefVec = RustVec<{inner}>(); for x in xs {{ __alefVec.push(value: x) }}; return __alefVec }}"
                    ))
                } else {
                    Some(format!(
                        "let {local}: RustVec<{inner}> = {{ let __alefVec = RustVec<{inner}>(); for x in {swift_param_name} {{ __alefVec.push(value: x) }}; return __alefVec }}()"
                    ))
                };
                (
                    swift_ty,
                    ForwarderArg {
                        setup_line: setup,
                        arg_expr: local,
                    },
                )
            }
            TypeRef::Named(name) if known_dto_names.contains(name) => {
                let swift_ty = make_optional(&format!("[{name}]"));
                let local = format!("_rb_{swift_param_name}");
                // ~keep A known DTO crosses the bridge as its typed RustBridge wrapper, not a
                // ~keep JSON string: `Vec<Name>` is a swift-bridge leaf while the facade type is
                // ~keep a first-class struct, so each element goes through `intoRust()`.
                let bridge_name = format!("RustBridge.{name}");
                let setup = if optional || matches!(ty, TypeRef::Optional(_)) {
                    Some(format!(
                        "let {local} = try {swift_param_name}.map {{ items -> RustVec<{bridge_name}> in let __alefVec = RustVec<{bridge_name}>(); for item in items {{ __alefVec.push(value: try item.intoRust()) }}; return __alefVec }}"
                    ))
                } else {
                    Some(format!(
                        "let {local}: RustVec<{bridge_name}> = try {{ let __alefVec = RustVec<{bridge_name}>(); for item in {swift_param_name} {{ __alefVec.push(value: try item.intoRust()) }}; return __alefVec }}()"
                    ))
                };
                (
                    swift_ty,
                    ForwarderArg {
                        setup_line: setup,
                        arg_expr: local,
                    },
                )
            }
            TypeRef::Named(name) => {
                let swift_ty = make_optional(&format!("[{name}]"));
                let local = format!("_rb_{swift_param_name}");
                let inner = super::overloads::swift_type_name(elem);
                let setup = if optional || matches!(ty, TypeRef::Optional(_)) {
                    Some(format!(
                        "let {local} = {swift_param_name}.map {{ xs -> RustVec<{inner}> in let __alefVec = RustVec<{inner}>(); for x in xs {{ __alefVec.push(value: x) }}; return __alefVec }}"
                    ))
                } else {
                    Some(format!(
                        "let {local}: RustVec<{inner}> = {{ let __alefVec = RustVec<{inner}>(); for x in {swift_param_name} {{ __alefVec.push(value: x) }}; return __alefVec }}()"
                    ))
                };
                (
                    swift_ty,
                    ForwarderArg {
                        setup_line: setup,
                        arg_expr: local,
                    },
                )
            }
            TypeRef::Vec(_) | TypeRef::Map(_, _) => {
                let local = format!("_rb_{swift_param_name}");
                (
                    make_optional(&super::overloads::swift_type_name(&inner_ty)),
                    ForwarderArg {
                        setup_line: Some(enum_params::json_param_conversion(
                            swift_param_name,
                            &local,
                            is_optional,
                        )),
                        arg_expr: local,
                    },
                )
            }
            _ => {
                let swift_ty = make_optional(&super::overloads::swift_type_name(ty));
                (
                    swift_ty,
                    ForwarderArg {
                        setup_line: None,
                        arg_expr: swift_param_name.to_string(),
                    },
                )
            }
        },
        TypeRef::Named(name) if known_dto_names.contains(name) => {
            let swift_ty = make_optional(&super::overloads::swift_type_name(&inner_ty));
            let local = format!("_rb_{swift_param_name}");
            let setup = if optional || matches!(ty, TypeRef::Optional(_)) {
                Some(format!("let {local} = try {swift_param_name}?.intoRust()"))
            } else {
                Some(format!("let {local} = try {swift_param_name}.intoRust()"))
            };
            (
                swift_ty,
                ForwarderArg {
                    setup_line: setup,
                    arg_expr: local,
                },
            )
        }
        TypeRef::Char => {
            let local = format!("_rb_{swift_param_name}");
            let setup = if is_optional {
                format!("let {local} = {swift_param_name}.map {{ RustString(String($0)) }}")
            } else {
                format!("let {local} = RustString(String({swift_param_name}))")
            };
            (
                make_optional("Character"),
                ForwarderArg {
                    setup_line: Some(setup),
                    arg_expr: local,
                },
            )
        }
        TypeRef::String | TypeRef::Path | TypeRef::Json => {
            let swift_ty = make_optional("String");
            let local = format!("_rb_{swift_param_name}");
            let setup = if optional || matches!(ty, TypeRef::Optional(_)) {
                Some(format!("let {local} = {swift_param_name}.map {{ RustString($0) }}"))
            } else {
                Some(format!("let {local} = RustString({swift_param_name})"))
            };
            (
                swift_ty,
                ForwarderArg {
                    setup_line: setup,
                    arg_expr: local,
                },
            )
        }
        TypeRef::Map(_, _) => {
            let local = format!("_rb_{swift_param_name}");
            (
                make_optional(&super::overloads::swift_type_name(&inner_ty)),
                ForwarderArg {
                    setup_line: Some(enum_params::json_param_conversion(
                        swift_param_name,
                        &local,
                        is_optional,
                    )),
                    arg_expr: local,
                },
            )
        }
        _ => {
            let swift_ty = make_optional(&super::overloads::swift_type_name(&inner_ty));
            (
                swift_ty,
                ForwarderArg {
                    setup_line: None,
                    arg_expr: swift_param_name.to_string(),
                },
            )
        }
    }
}

pub(super) fn prepared_param_signature(
    param: &crate::core::ir::ParamDef,
    swift_name: &str,
    types: ForwarderParamTypes<'_>,
) -> (String, ForwarderArg) {
    let (signature, mut argument) = forwarder_param_signature(
        &param.ty,
        swift_name,
        param.optional,
        types.known_dto_names,
        types.enums,
    );
    if crate::backends::swift::owned_vector_inputs::element(param)
        .is_some_and(|name| types.owned_vector_types.contains(name))
    {
        argument.setup_line = Some(crate::backends::swift::owned_vector_inputs::conversion(
            param,
            &argument.arg_expr,
            swift_name,
        ));
    } else if argument.setup_line.is_none()
        && argument.arg_expr == swift_name
        && crate::backends::swift::owned_vector_inputs::single(param)
            .is_some_and(|name| types.owned_vector_types.contains(name))
    {
        let local = format!("_rb_{}", swift_name.trim_matches('`'));
        argument.setup_line = Some(crate::backends::swift::owned_vector_inputs::single_conversion(
            param, &local, swift_name,
        ));
        argument.arg_expr = local;
    }
    (signature, argument)
}

/// Recursively collect every `TypeRef::Named(...)` reference inside `ty` into `out`.
///
/// Mirrors `crate::backends::pyo3::gen_bindings::types::collect_named_types` but is
/// kept module-local to avoid coupling the swift backend to pyo3 internals.
fn collect_named_type_refs(ty: &TypeRef, out: &mut HashSet<String>) {
    match ty {
        TypeRef::Named(name) => {
            out.insert(name.clone());
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => collect_named_type_refs(inner, out),
        TypeRef::Map(k, v) => {
            collect_named_type_refs(k, out);
            collect_named_type_refs(v, out);
        }
        _ => {}
    }
}

/// Returns true when any param type or the return type of `func` references a Named
/// type whose name appears in `exclude_types`. Walks `Vec<T>`, `Option<T>`, and `Map<K,V>`.
///
/// Used by the free-function forwarder and JSON-overload emitters to skip wrappers whose
/// generated signature would otherwise reference a Swift type the DTO emitter has already
/// filtered out (e.g. via `[crates.swift].exclude_types` or `binding_excluded`).
pub(super) fn function_references_excluded_type(func: &FunctionDef, exclude_types: &HashSet<String>) -> bool {
    if exclude_types.is_empty() {
        return false;
    }
    let mut referenced: HashSet<String> = HashSet::new();
    for param in &func.params {
        collect_named_type_refs(&param.ty, &mut referenced);
    }
    collect_named_type_refs(&func.return_type, &mut referenced);
    referenced.iter().any(|name| exclude_types.contains(name))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_free_function_forwarders(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    known_dto_names: &HashSet<String>,
    enum_names: &HashSet<String>,
    unit_enum_names: &HashSet<String>,
    error_type_name: &str,
    client_class_names: &HashSet<String>,
    exclude_types: &HashSet<String>,
    bridgeability: &crate::backends::swift::gen_rust_crate::shims::BridgeabilityFilter<'_>,
    out: &mut String,
) {
    let exclude_functions = bridgeability.exclude_functions();

    let capsule_types: std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig> = config
        .swift
        .as_ref()
        .map(|c| c.capsule_types.clone())
        .unwrap_or_default();

    let already = already_emitted_top_level_names(api);
    let mut emitted_any = false;

    let opaque_types: ahash::AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    let handle_returned_types = compute_handle_returned_types(api);
    let owned_inputs =
        crate::backends::swift::owned_vector_inputs::collect(api, config, exclude_types, exclude_functions, |name| {
            known_dto_names.contains(name)
        });
    let owned_vector_types: HashSet<String> = owned_inputs.into_iter().map(|input| input.name).collect();
    let enum_params = EnumParamTypes {
        all: enum_names,
        unit: unit_enum_names,
    };

    for func in &api.functions {
        if func.binding_excluded || !bridgeability.is_bridgeable(func) {
            continue;
        }
        if function_references_excluded_type(func, exclude_types) {
            continue;
        }
        let swift_name = swift_ident(&func.name.to_lower_camel_case());
        if already.contains(&swift_name) {
            continue;
        }
        if !emitted_any {
            out.push_str("// MARK: - Free-function Forwarders\n");
            out.push_str(
                "// Re-export every public free function on the source Rust crate as a\n\
                 // top-level `public func` on the host module so consumers do not need to\n\
                 // `import RustBridge` directly. Forwarders take Swift-native parameter\n\
                 // types and convert to the swift-bridge runtime types internally.\n\n",
            );
            emitted_any = true;
        }
        if let Some(capsule_cfg) = capsule::swift_capsule_return_config(func, &capsule_types) {
            if func.is_async {
                capsule::emit_async_capsule_free_function_forwarder(
                    func,
                    &swift_name,
                    capsule_cfg,
                    ForwarderParamTypes {
                        known_dto_names,
                        owned_vector_types: &owned_vector_types,
                        enums: enum_params,
                    },
                    out,
                );
            } else {
                capsule::emit_capsule_free_function_forwarder(
                    func,
                    &swift_name,
                    capsule_cfg,
                    ForwarderParamTypes {
                        known_dto_names,
                        owned_vector_types: &owned_vector_types,
                        enums: enum_params,
                    },
                    out,
                );
            }
            continue;
        }
        if let Some(wb_type_name) =
            crate::codegen::mut_writeback::writeback_param(&func.params, &func.return_type, &opaque_types)
                .and_then(crate::codegen::mut_writeback::writeback_type_name)
        {
            let types = ForwarderParamTypes {
                known_dto_names,
                owned_vector_types: &owned_vector_types,
                enums: enum_params,
            };
            writeback::emit_free_function_forwarder(func, &swift_name, wb_type_name, types, out);
            continue;
        }
        if func.is_async {
            emit_async_free_function_forwarder(
                func,
                &swift_name,
                known_dto_names,
                enum_params,
                FreeFunctionForwarderContext {
                    handle_returned_types: &handle_returned_types,
                    error_type_name,
                    client_class_names,
                    owned_vector_types: &owned_vector_types,
                },
                out,
            );
        } else {
            emit_single_free_function_forwarder(
                func,
                &swift_name,
                known_dto_names,
                enum_params,
                FreeFunctionForwarderContext {
                    handle_returned_types: &handle_returned_types,
                    error_type_name,
                    client_class_names,
                    owned_vector_types: &owned_vector_types,
                },
                out,
            );
        }
    }
}

/// Whether `func`'s bridge function returns a `Result` only because it can reject an argument.
fn rejects_arguments(func: &FunctionDef, enums: EnumParamTypes<'_>) -> bool {
    forces_fallible_argument_bridge(&func.params, func.error_type.as_ref(), |n| enums.all.contains(n))
}

/// The `throws` word of the sync forwarder declared for `func`. ~keep
fn sync_throws_clause(
    func: &FunctionDef,
    known_dto_names: &HashSet<String>,
    enums: EnumParamTypes<'_>,
) -> &'static str {
    let fallible = func.error_type.is_some() || rejects_arguments(func, enums);
    super::effects_clause(&func.params, &func.return_type, fallible, false, known_dto_names)
}

/// What a caller of the sync forwarder declared for `func` has to declare itself: the Swift return
/// type and the `throws` word, or `None` when no forwarder is declared. A capsule forwarder returns
/// the host type, and a write-back forwarder returns the updated value and always throws. ~keep
pub(super) fn sync_forwarder_result(
    func: &FunctionDef,
    known_dto_names: &HashSet<String>,
    enum_names: &HashSet<String>,
    opaque_types: &ahash::AHashSet<String>,
    capsule_types: &std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
) -> Option<(String, &'static str)> {
    // Only whether a parameter is an enum matters here, not whether the enum is unit-only. ~keep
    let enums = EnumParamTypes {
        all: enum_names,
        unit: enum_names,
    };
    if let Some(capsule_cfg) = capsule::swift_capsule_return_config(func, capsule_types) {
        let host_type = capsule_cfg.required_host_type("Language", "swift").ok()?;
        capsule_cfg.construct_required("cLang", "Language", "swift").ok()?;
        return Some(capsule::sync_declaration(func, host_type, known_dto_names, enums));
    }
    if let Some(updated) =
        crate::codegen::mut_writeback::effective_return_type(&func.params, &func.return_type, opaque_types)
    {
        return Some((forwarder_return_type(&updated), " throws"));
    }
    Some((
        forwarder_return_type(&func.return_type),
        sync_throws_clause(func, known_dto_names, enums),
    ))
}

pub(super) fn emit_single_free_function_forwarder(
    func: &FunctionDef,
    swift_name: &str,
    known_dto_names: &HashSet<String>,
    enums: EnumParamTypes<'_>,
    context: FreeFunctionForwarderContext<'_>,
    out: &mut String,
) {
    let error_type_name = context.error_type_name;
    let client_class_names = context.client_class_names;
    let owned_vector_types = context.owned_vector_types;
    let return_conversion_throws = return_value_conversion_throws(&func.return_type, known_dto_names);
    // Whether the bridge function returns a `Result`: the core's error, or a rejected argument. ~keep
    let rejects_arguments = rejects_arguments(func, enums);
    let fallible = func.error_type.is_some() || rejects_arguments;
    let throws_clause = sync_throws_clause(func, known_dto_names, enums);
    let return_ty = forwarder_return_type(&func.return_type);
    let return_clause = if matches!(&func.return_type, TypeRef::Unit) {
        String::new()
    } else {
        format!(" -> {return_ty}")
    };

    let param_types = ForwarderParamTypes {
        known_dto_names,
        owned_vector_types,
        enums,
    };
    let mut sig_params: Vec<String> = Vec::with_capacity(func.params.len());
    let mut conversion_lines: Vec<String> = Vec::new();
    let mut call_args: Vec<String> = Vec::with_capacity(func.params.len());

    for param in &func.params {
        let swift_param_name = swift_ident(&param.name.to_lower_camel_case());
        let (swift_ty, local_expr) = prepared_param_signature(param, &swift_param_name, param_types);
        let param_default = if param.optional { " = nil" } else { "" };
        sig_params.push(format!("{swift_param_name}: {swift_ty}{param_default}"));
        if let Some(line) = local_expr.setup_line.clone() {
            conversion_lines.push(line);
        }
        call_args.push(local_expr.arg_expr);
    }
    let sig = sig_params.join(", ");
    let args = call_args.join(", ");

    if !func.doc.is_empty() {
        emit_doc_comment(&func.doc, "", out);
    }
    let mut conversion_body = String::new();
    for line in &conversion_lines {
        conversion_body.push_str(&crate::backends::swift::template_env::render(
            "swift_forwarder_conversion_line.swift.jinja",
            crate::alef_context! { line => line, },
        ));
    }
    let return_suffix = enum_container_suffix(&func.return_type, enums)
        .or_else(|| super::owned_returns::array_suffix(&func.return_type, known_dto_names, client_class_names))
        .unwrap_or_else(|| {
            forwarder_return_conversion_suffix_with_throws(&func.return_type, known_dto_names, fallible)
        });
    let effective_try = if fallible || return_conversion_throws {
        "try "
    } else {
        ""
    };
    let sync_call = format!("RustBridge.{swift_name}({args})");
    let (bridge_call, result_call) = if fallible {
        let call = bridged_call(&sync_call, true, false);
        (call.clone(), call)
    } else {
        (sync_call.clone(), format!("{effective_try}{sync_call}"))
    };

    // A rejected argument turns the return into a `Result`, whose `Ok` value crosses as JSON text
    // for more types than a bare return does. ~keep
    // A bare JSON value already crosses as its own text, which is what the facade returns. ~keep
    let decodes_json = return_uses_json_bridge(&func.return_type) && !matches!(func.return_type, TypeRef::Json)
        || fallible && result_ok_needs_json_bridge_with_handles(&func.return_type, context.handle_returned_types);
    let body = if fallible && decodes_json {
        let decode_ty = forwarder_return_type(&func.return_type);
        crate::backends::swift::template_env::render(
            "swift_sync_forwarder_decode_json_body.swift.jinja",
            crate::alef_context! {
                function_name => swift_name,
                args => &args,
                decode_type => &decode_ty,
            },
        )
    } else if non_throwing_optional_string_uses_json_bridge(&func.return_type, fallible) {
        let decode_ty = forwarder_return_type(&func.return_type);
        crate::backends::swift::template_env::render(
            "swift_sync_forwarder_decode_optional_json_body.swift.jinja",
            crate::alef_context! {
                function_name => swift_name,
                args => &args,
                decode_type => &decode_ty,
            },
        )
    } else if matches!(&func.return_type, TypeRef::Named(n) if client_class_names.contains(n)) {
        let class_name = swift_type_name(&func.return_type);
        crate::backends::swift::template_env::render(
            "swift_sync_forwarder_client_return_body.swift.jinja",
            crate::alef_context! {
                bridge_call => &bridge_call,
                class_name => &class_name,
            },
        )
    } else if matches!(&func.return_type, TypeRef::Named(name) if enums.unit.contains(name)) {
        // `known_dto_names` (used by `bare_named_dto_return` below) intentionally also ~keep
        // contains String-backed unit enums, since they are Codable first-class types. ~keep
        // Those enums have no positional `init(_ rb:)` — only the synthesized ~keep
        // `init(from: Decoder)` — so they cannot use the struct-return template. Decode ~keep
        // via the enum's `RawValue` initializer instead, matching the pattern already ~keep
        // used for enum-typed DTO fields (see `dto::swift_ffi_read_expr`). ~keep
        let enum_name = swift_type_name(&func.return_type);
        crate::backends::swift::template_env::render(
            "swift_sync_forwarder_unit_enum_return_body.swift.jinja",
            crate::alef_context! {
                bridge_call => &bridge_call,
                enum_name => &enum_name,
                error_type_name => error_type_name,
            },
        )
    } else if let TypeRef::Named(name) = &func.return_type
        && known_dto_names.contains(name)
        && enums.is_data(name)
    {
        crate::backends::swift::template_env::render(
            "swift_sync_forwarder_data_enum_return_body.swift.jinja",
            crate::alef_context! {
                bridge_call => &bridge_call,
                decoded => data_enum_from_bridge(&swift_type_name(&func.return_type), "_rb"),
            },
        )
    } else if bare_named_dto_return(&func.return_type, known_dto_names) {
        let dto_name = swift_type_name(&func.return_type);
        crate::backends::swift::template_env::render(
            "swift_sync_forwarder_dto_return_body.swift.jinja",
            crate::alef_context! {
                bridge_call => &bridge_call,
                dto_name => &dto_name,
            },
        )
    } else {
        crate::backends::swift::template_env::render(
            "swift_sync_forwarder_result_return_body.swift.jinja",
            crate::alef_context! {
                bridge_call => &result_call,
                return_suffix => &return_suffix,
            },
        )
    };
    out.push_str(&crate::backends::swift::template_env::render(
        "swift_sync_forwarder.swift.jinja",
        crate::alef_context! {
            function_name => swift_name,
            params => &sig,
            throws_clause => throws_clause,
            return_clause => return_clause,
            conversion_lines => conversion_body,
            body => body,
        },
    ));
}

pub(super) fn emit_async_free_function_forwarder(
    func: &FunctionDef,
    swift_name: &str,
    known_dto_names: &HashSet<String>,
    enums: EnumParamTypes<'_>,
    context: FreeFunctionForwarderContext<'_>,
    out: &mut String,
) {
    let return_ty = forwarder_return_type(&func.return_type);
    let return_clause = if matches!(&func.return_type, TypeRef::Unit) {
        String::new()
    } else {
        format!(" -> {return_ty}")
    };

    let mut sig_params: Vec<String> = Vec::with_capacity(func.params.len());
    let mut conversion_lines: Vec<String> = Vec::new();
    let mut call_args: Vec<String> = Vec::with_capacity(func.params.len());

    for param in &func.params {
        let swift_param_name = swift_ident(&param.name.to_lower_camel_case());
        let (swift_ty, local_expr) = prepared_param_signature(
            param,
            &swift_param_name,
            ForwarderParamTypes {
                known_dto_names,
                owned_vector_types: context.owned_vector_types,
                enums,
            },
        );
        let param_default = if param.optional { " = nil" } else { "" };
        sig_params.push(format!("{swift_param_name}: {swift_ty}{param_default}"));
        if let Some(line) = local_expr.setup_line.clone() {
            conversion_lines.push(line);
        }
        call_args.push(local_expr.arg_expr);
    }
    let sig = sig_params.join(", ");
    let args = call_args.join(", ");

    if !func.doc.is_empty() {
        emit_doc_comment(&func.doc, "", out);
    }

    let result_ok_uses_json_bridge =
        result_ok_needs_json_bridge_with_handles(&func.return_type, context.handle_returned_types);

    let (bridge_call, return_stmt) = match &func.return_type {
        TypeRef::Named(name) if enums.unit.contains(name) => {
            // `known_dto_names` (checked below) intentionally also contains String-backed ~keep
            // unit enums, since they are Codable first-class types. Those enums have no ~keep
            // positional `init(_ rb:)` — only the synthesized `init(from: Decoder)` — so ~keep
            // they cannot use the struct-return path. Decode via the enum's `RawValue` ~keep
            // initializer instead, matching the pattern already used for enum-typed DTO ~keep
            // fields (see `dto::swift_ffi_read_expr`). ~keep
            let enum_name = swift_ident(name);
            (
                bridged_call(&format!("RustBridge.{swift_name}({args})"), true, true),
                format!(
                    "        let _rbRawValue = _rb_obj.to_string().toString()\n        guard let _rbValue = {enum_name}(rawValue: _rbRawValue) else {{\n            throw {}.validation(message: \"Unknown {enum_name} variant\", source: _rbRawValue)\n        }}\n        return _rbValue",
                    context.error_type_name
                ),
            )
        }
        TypeRef::Named(name) if known_dto_names.contains(name) && enums.is_data(name) => (
            bridged_call(&format!("RustBridge.{swift_name}({args})"), true, true),
            format!(
                "        return {}",
                data_enum_from_bridge(&swift_ident(name), "_rb_obj")
            ),
        ),
        TypeRef::Named(name) if known_dto_names.contains(name) => {
            let struct_name = swift_ident(name);
            (
                bridged_call(&format!("RustBridge.{swift_name}({args})"), true, true),
                format!("        return try {struct_name}(_rb_obj)"),
            )
        }
        _ if result_ok_uses_json_bridge => {
            let decode_ty = forwarder_return_type(&func.return_type);
            (
                format!(
                    "{}.toString()",
                    bridged_call(&format!("RustBridge.{swift_name}({args})"), true, true)
                ),
                format!(
                    "        let _rb_data = _rb_result.data(using: .utf8) ?? Data()\n        return try JSONDecoder().decode({decode_ty}.self, from: _rb_data)"
                ),
            )
        }
        TypeRef::String | TypeRef::Json => (
            bridged_call(&format!("RustBridge.{swift_name}({args})"), true, true),
            "        return result.toString()".to_string(),
        ),
        TypeRef::Bytes => (
            bridged_call(&format!("RustBridge.{swift_name}({args})"), true, true),
            "        return result.map { $0 }".to_string(),
        ),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Json) => (
            bridged_call(&format!("RustBridge.{swift_name}({args})"), true, true),
            "        return result.map { $0.as_str().toString() }".to_string(),
        ),
        _ => (
            bridged_call(&format!("RustBridge.{swift_name}({args})"), true, true),
            "        return result".to_string(),
        ),
    };

    let mut conversion_body = String::new();
    for line in &conversion_lines {
        conversion_body.push_str(&crate::backends::swift::template_env::render(
            "swift_forwarder_conversion_line.swift.jinja",
            crate::alef_context! { line => line, },
        ));
    }

    let mut body = String::new();
    if matches!(&func.return_type, TypeRef::Named(name) if known_dto_names.contains(name)) {
        body.push_str(&crate::backends::swift::template_env::render(
            "swift_forwarder_dto_return_body.swift.jinja",
            crate::alef_context! {
                bridge_call => &bridge_call,
                return_statement => &return_stmt,
            },
        ));
    } else if result_ok_uses_json_bridge {
        let decode_ty = forwarder_return_type(&func.return_type);
        body.push_str(&crate::backends::swift::template_env::render(
            "swift_forwarder_decode_json_body.swift.jinja",
            crate::alef_context! {
                bridge_call => &bridge_call,
                decode_type => &decode_ty,
            },
        ));
    } else if let Some(suffix) = enum_container_suffix(&func.return_type, enums)
        .or_else(|| super::owned_returns::array_suffix(&func.return_type, known_dto_names, context.client_class_names))
    {
        body.push_str(&crate::backends::swift::template_env::render(
            "swift_forwarder_owned_array_body.swift.jinja",
            crate::alef_context! { bridge_call => &bridge_call, suffix => &suffix,
            conversion_throws => return_value_conversion_throws(&func.return_type, known_dto_names) },
        ));
    } else if matches!(&func.return_type, TypeRef::Unit) {
        body.push_str(&crate::backends::swift::template_env::render(
            "swift_forwarder_unit_body.swift.jinja",
            crate::alef_context! { bridge_call => &bridge_call, },
        ));
    } else {
        body.push_str(&crate::backends::swift::template_env::render(
            "swift_forwarder_let_return_body.swift.jinja",
            crate::alef_context! {
                bridge_call => &bridge_call,
                return_statement => &return_stmt,
            },
        ));
    }

    out.push_str(&render_async_forwarder(
        swift_name,
        &sig,
        &return_clause,
        &conversion_body,
        &body,
    ));
    out.push('\n');
}

/// Render a free-function forwarder that awaits an `async` swift-bridge function.
///
/// The bridged Rust function is declared `async fn` in its `extern "Rust"` block, so
/// swift-bridge's generated Swift suspends on a continuation instead of parking a thread; the
/// forwarder just awaits it. Callers build `conversion_lines` and `body` at the 8-space depth
/// the sync forwarder bodies use, so one level is stripped here. Every async bridge function
/// returns a `Result`, hence the unconditional `throws`.
pub(super) fn render_async_forwarder(
    function_name: &str,
    params: &str,
    return_clause: &str,
    conversion_lines: &str,
    body: &str,
) -> String {
    fn dedent_one_level(text: &str) -> String {
        text.split_inclusive('\n')
            .map(|line| line.strip_prefix("    ").unwrap_or(line))
            .collect()
    }
    crate::backends::swift::template_env::render(
        "swift_async_forwarder.swift.jinja",
        crate::alef_context! {
            function_name => function_name,
            params => params,
            return_clause => return_clause,
            conversion_lines => dedent_one_level(conversion_lines),
            body => dedent_one_level(body),
        },
    )
}

/// The Swift-visible name of a trait-bridge forwarder for a configured
/// `register_fn`/`unregister_fn`/`clear_fn`.
///
/// Must match the `swift_name` swift-bridge stamps on the matching `extern "Rust"` declaration
/// (`gen_rust_crate::plugin_inbound::inbound_externs`), or the forwarder calls a `RustBridge`
/// symbol that does not exist. `SwiftBackend::trait_bridge_registration_surface` reports through
/// this helper so the reference docs cannot name a forwarder Swift never declares. ~keep
pub(crate) fn swift_trait_forwarder_name(configured_fn: &str) -> String {
    configured_fn.to_lower_camel_case()
}

pub(super) fn emit_trait_bridge_forwarders(config: &ResolvedCrateConfig, out: &mut String) {
    let mut emitted_any = false;
    for bridge_cfg in config.trait_bridges_for(Language::Swift) {
        if bridge_cfg.bind_via != BridgeBinding::FunctionParam {
            continue;
        }
        if bridge_cfg.exclude_languages.iter().any(|l| l == "swift") {
            continue;
        }
        if bridge_cfg.register_fn.is_none() && bridge_cfg.unregister_fn.is_none() && bridge_cfg.clear_fn.is_none() {
            continue;
        }
        if !emitted_any {
            out.push_str("// MARK: - Trait Bridge Registration Forwarders\n");
            out.push_str(
                "// Top-level `public func` re-exports of the swift-bridge–generated\n\
                 // `register_*` / `unregister_*` / `clear_*` plugin registration entry\n\
                 // points so consumers do not need to `import RustBridge` for plugin work.\n\n",
            );
            emitted_any = true;
        }
        let trait_name = &bridge_cfg.trait_name;
        let box_type = format!("Swift{trait_name}Box");

        if let Some(register_fn) = bridge_cfg.register_fn.as_deref() {
            let camel = swift_trait_forwarder_name(register_fn);
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_trait_forwarder_register.swift.jinja",
                crate::alef_context! {
                    trait_name => trait_name,
                    box_type => &box_type,
                    function_name => &camel,
                },
            ));
        }
        if let Some(unregister_fn) = bridge_cfg.unregister_fn.as_deref() {
            let camel = swift_trait_forwarder_name(unregister_fn);
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_trait_forwarder_unregister.swift.jinja",
                crate::alef_context! {
                    trait_name => trait_name,
                    function_name => &camel,
                },
            ));
        }
        if let Some(clear_fn) = bridge_cfg.clear_fn.as_deref() {
            let camel = swift_trait_forwarder_name(clear_fn);
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_trait_forwarder_clear.swift.jinja",
                crate::alef_context! {
                    trait_name => trait_name,
                    function_name => &camel,
                },
            ));
        }
    }
}

pub(super) fn param_conversion_throws(ty: &TypeRef, known_dto_names: &HashSet<String>) -> bool {
    match ty {
        TypeRef::Named(name) => known_dto_names.contains(name),
        TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Named(name) if known_dto_names.contains(name)),
        TypeRef::Vec(elem) => matches!(elem.as_ref(), TypeRef::Named(name) if known_dto_names.contains(name)),
        _ => false,
    }
}

pub(super) fn forwarder_return_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => "String".to_string(),
        TypeRef::Bytes => "[UInt8]".to_string(),
        TypeRef::Vec(inner) => format!("[{}]", forwarder_return_type(inner)),
        TypeRef::Optional(inner) => format!("{}?", forwarder_return_type(inner)),
        _ => swift_type_name(ty),
    }
}

pub(super) fn forwarder_return_conversion_suffix_with_throws(
    ty: &TypeRef,
    known_dto_names: &HashSet<String>,
    throws: bool,
) -> String {
    forwarder_return_conversion_suffix_inner(ty, known_dto_names, throws)
}

fn forwarder_return_conversion_suffix_inner(ty: &TypeRef, known_dto_names: &HashSet<String>, _throws: bool) -> String {
    match ty {
        TypeRef::String | TypeRef::Json => ".toString()".to_string(),
        TypeRef::Bytes => ".map { $0 }".to_string(),
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::String | TypeRef::Json => ".map { $0.as_str().toString() }".to_string(),
            TypeRef::Primitive(_) => ".map { $0 }".to_string(),
            TypeRef::Named(name) => {
                let struct_name = swift_ident(name);
                if known_dto_names.contains(name) {
                    format!(".map {{ ref in try {struct_name}(ref) }}")
                } else {
                    String::new()
                }
            }
            _ => String::new(),
        },
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) if known_dto_names.contains(name) => format!(".map {{ try {name}($0) }}"),
            TypeRef::String => String::new(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

pub(super) fn return_value_conversion_throws(ty: &TypeRef, known_dto_names: &HashSet<String>) -> bool {
    match ty {
        TypeRef::Optional(inner) => matches!(
            inner.as_ref(),
            TypeRef::Named(name) if known_dto_names.contains(name)
        ),
        TypeRef::Named(name) => known_dto_names.contains(name),
        TypeRef::Vec(inner) => matches!(inner.as_ref(), TypeRef::Named(name) if known_dto_names.contains(name)),
        _ => false,
    }
}

pub(super) fn bare_named_dto_return(ty: &TypeRef, known_dto_names: &HashSet<String>) -> bool {
    matches!(ty, TypeRef::Named(name) if known_dto_names.contains(name))
}

pub(super) fn return_uses_json_bridge(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Vec(inner) => matches!(inner.as_ref(), TypeRef::Vec(_) | TypeRef::Map(_, _)),
        TypeRef::Map(_, _) | TypeRef::Json => true,
        TypeRef::Optional(inner) => return_uses_json_bridge(inner),
        _ => false,
    }
}

pub(super) fn non_throwing_optional_string_uses_json_bridge(ty: &TypeRef, throws: bool) -> bool {
    if throws {
        return false;
    }
    matches!(ty, TypeRef::Optional(inner) if matches!(
        inner.as_ref(),
        TypeRef::String | TypeRef::Primitive(_) | TypeRef::Json | TypeRef::Bytes
    ))
}

fn swift_type_name(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => "String".to_string(),
        TypeRef::Bytes => "[UInt8]".to_string(),
        TypeRef::Path => "String".to_string(),
        TypeRef::Json => "String".to_string(),
        TypeRef::Duration => "Duration".to_string(),
        TypeRef::Char => "Character".to_string(),
        TypeRef::Unit => "Void".to_string(),
        TypeRef::Named(name) => name.clone(),
        TypeRef::Optional(inner) => format!("{}?", swift_type_name(inner)),
        TypeRef::Vec(inner) => format!("[{}]", swift_type_name(inner)),
        TypeRef::Map(k, v) => format!("[{}: {}]", swift_type_name(k), swift_type_name(v)),
        TypeRef::Primitive(p) => match p {
            PrimitiveType::Bool => "Bool",
            PrimitiveType::U8 => "UInt8",
            PrimitiveType::U16 => "UInt16",
            PrimitiveType::U32 => "UInt32",
            PrimitiveType::U64 => "UInt64",
            PrimitiveType::I8 => "Int8",
            PrimitiveType::I16 => "Int16",
            PrimitiveType::I32 => "Int32",
            PrimitiveType::I64 => "Int64",
            PrimitiveType::Usize => "UInt",
            PrimitiveType::Isize => "Int",
            PrimitiveType::F32 => "Float",
            PrimitiveType::F64 => "Double",
        }
        .to_string(),
    }
}

#[cfg(test)]
mod enum_param_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vec_param_shadowing_tests;
