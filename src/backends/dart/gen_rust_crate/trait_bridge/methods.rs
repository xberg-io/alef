use crate::core::ir::{MethodDef, ReceiverKind, TypeRef};

use super::defaults::default_delegate_name;
use super::excluded::{excluded_carrier_name, excluded_type_core_path};
use crate::backends::dart::gen_rust_crate::trait_types::{
    trait_impl_param_conversion, trait_impl_param_type, trait_impl_return_conversion, trait_impl_return_type,
};
use crate::backends::dart::trait_methods::{is_optional_callback_method, is_static_trait_method};

pub(super) fn bridge_method_self_receiver(method: &MethodDef) -> Option<&'static str> {
    if is_static_trait_method(method) {
        return None;
    }
    match method.receiver {
        Some(ReceiverKind::RefMut) => Some("&mut self"),
        Some(ReceiverKind::Owned) => Some("self"),
        _ => Some("&self"),
    }
}

pub(super) fn bridge_method_params_sig(
    method: &MethodDef,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    lifetime_type_names: &std::collections::HashSet<String>,
) -> String {
    let mut parts = Vec::new();
    if let Some(receiver) = bridge_method_self_receiver(method) {
        parts.push(receiver.to_string());
    }
    parts.extend(method.params.iter().map(|p| {
        let orig_ty = trait_impl_param_type(p, source_crate_name, type_paths, lifetime_type_names);
        format!("{}: {orig_ty}", p.name)
    }));
    parts.join(", ")
}

pub(super) fn bridge_method_is_ref_slice_of_str(method: &MethodDef) -> bool {
    method.returns_ref
        && matches!(
            &method.return_type,
            TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String)
        )
}

pub(super) fn bridge_method_return_sig(
    method: &MethodDef,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    let ret = if bridge_method_is_ref_slice_of_str(method) {
        "&[&str]".to_string()
    } else {
        trait_impl_return_type(&method.return_type, source_crate_name, type_paths)
    };
    if method.error_type.is_some() {
        if matches!(method.return_type, TypeRef::Unit) {
            format!("{source_crate_name}::Result<()>")
        } else {
            format!("{source_crate_name}::Result<{ret}>")
        }
    } else {
        ret
    }
}

/// Emit one method implementation on the bridge struct.
///
/// The method signature must match the **original** trait signature (ref-aware,
/// original primitive widths). The closures stored in the struct hold
/// FRB-friendly types (`u64` stays lossless; `f32` widens to `f64`). The
/// impl body converts between the two representations.
///
/// For methods with an `error_type`, the return type is
/// `{source_crate}::Result<T>` — the Dart callback never fails, so the body
/// wraps the awaited value in `Ok(...)`.
pub(super) fn emit_trait_bridge_method(
    out: &mut String,
    method: &MethodDef,
    bridge_name: &str,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    lifetime_type_names: &std::collections::HashSet<String>,
) {
    emit_trait_bridge_method_with_receiver(
        out,
        method,
        bridge_name,
        source_crate_name,
        type_paths,
        excluded_type_paths,
        lifetime_type_names,
        "self",
    );
}

/// Emit the method body with a chosen receiver expression (normally `self`, or
/// `self.0` when the same callback dispatch is reused by a default delegate that
/// only holds a shared reference to the callback struct).
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_trait_bridge_method_with_receiver(
    out: &mut String,
    method: &MethodDef,
    bridge_name: &str,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    lifetime_type_names: &std::collections::HashSet<String>,
    receiver_expr: &str,
) {
    let method_name = &method.name;

    let params_sig = bridge_method_params_sig(method, source_crate_name, type_paths, lifetime_type_names);
    let return_sig = bridge_method_return_sig(method, source_crate_name, type_paths);
    let is_ref_slice_of_str = bridge_method_is_ref_slice_of_str(method);

    let async_kw = if method.is_async { "async " } else { "" };
    out.push_str(&crate::backends::dart::template_env::render(
        "rust_method_signature.jinja",
        crate::alef_context! {
            async_kw => async_kw,
            method_name => method_name.as_str(),
            params => params_sig.as_str(),
            return_sig => return_sig.as_str(),
        },
    ));

    let optional_callback = is_optional_callback_method(method);
    if optional_callback {
        let delegate_name = default_delegate_name(bridge_name, method);
        // The delegate owns the callbacks; only an owned `self` receiver can hand itself over.
        let delegate_target = match method.receiver {
            Some(ReceiverKind::Owned) if receiver_expr == "self" => receiver_expr.to_string(),
            _ if receiver_expr == "self" => "Clone::clone(self)".to_string(),
            _ => format!("Clone::clone(&{receiver_expr})"),
        };
        let fallback_args = method
            .params
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let await_suffix = if method.is_async { ".await" } else { "" };
        let _ = std::fmt::Write::write_fmt(
            out,
            format_args!(
                "        let Some(__callback) = {receiver_expr}.{method_name}.as_ref() else {{\n            return {delegate_name}({delegate_target}).{method_name}({fallback_args}){await_suffix};\n        }};\n"
            ),
        );
    }

    for p in &method.params {
        let conv = trait_impl_param_conversion(p, excluded_type_paths);
        if !conv.is_empty() {
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_method_param_conversion.jinja",
                crate::alef_context! {
                    conversion => conv,
                },
            ));
        }
    }

    let mut pre_bindings = String::new();
    let call_args: Vec<String> = method
        .params
        .iter()
        .map(|p| {
            let carrier_type = match &p.ty {
                TypeRef::Named(name) if excluded_type_paths.contains_key(name) => Some(excluded_carrier_name(name)),
                _ => None,
            };
            if let Some(carrier_type) = carrier_type {
                let local = format!("__{}_local", p.name);
                let expr = if p.optional {
                    if method.error_type.is_some() {
                        format!(
                            "{name}.map(|v| serde_json::to_string(&v).map(|json| {carrier_type} {{ json }})).transpose()?",
                            name = p.name,
                            carrier_type = carrier_type,
                        )
                    } else {
                        format!(
                            "{name}.map(|v| {carrier_type} {{ json: serde_json::to_string(&v).expect(\"serialize excluded Dart trait bridge value\") }})",
                            name = p.name,
                            carrier_type = carrier_type,
                        )
                    }
                } else if method.error_type.is_some() {
                    format!(
                        "{carrier_type} {{ json: serde_json::to_string(&{name})? }}",
                        name = p.name,
                        carrier_type = carrier_type,
                    )
                } else {
                    format!(
                        "{carrier_type} {{ json: serde_json::to_string(&{name}).expect(\"serialize excluded Dart trait bridge value\") }}",
                        name = p.name,
                        carrier_type = carrier_type,
                    )
                };
                let _ = std::fmt::Write::write_fmt(
                    &mut pre_bindings,
                    format_args!("        let {local} = {expr};\n", local = local, expr = expr),
                );
                local
            } else {
                p.name.clone()
            }
        })
        .collect();
    if !pre_bindings.is_empty() {
        out.push_str(&pre_bindings);
    }
    let call_expr = if optional_callback {
        format!("(__callback)({})", call_args.join(", "))
    } else {
        format!("({receiver_expr}.{method_name})({})", call_args.join(", "))
    };

    let ret_conv = trait_impl_return_conversion(&method.return_type, source_crate_name);

    let named_return_default = ret_conv == "__NAMED_RETURN_DEFAULT__";

    let excluded_return_name = match &method.return_type {
        TypeRef::Named(name) if excluded_type_paths.contains_key(name) => Some(name.as_str()),
        _ => None,
    };
    if let Some(excluded_return_name) = excluded_return_name {
        let core_path = excluded_type_core_path(excluded_return_name, source_crate_name, excluded_type_paths);
        let carrier_type = excluded_carrier_name(excluded_return_name);
        if method.is_async {
            if method.error_type.is_some() {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_excluded_async_result_return.rs.jinja",
                    crate::alef_context! {
                        carrier_type => carrier_type.as_str(),
                        call_expr => call_expr.as_str(),
                        core_path => core_path.as_str(),
                    },
                ));
            } else {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_excluded_async_plain_return.rs.jinja",
                    crate::alef_context! {
                        carrier_type => carrier_type.as_str(),
                        call_expr => call_expr.as_str(),
                        core_path => core_path.as_str(),
                    },
                ));
            }
        } else {
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_method_block_on.jinja",
                crate::alef_context! {
                    call_expr => call_expr.as_str(),
                    result_var => "__ret_bridge",
                    has_error => method.error_type.is_some(),
                    resume_panic => true,
                    wrapper => bridge_name,
                    method_name => method_name.as_str(),
                },
            ));
            if method.error_type.is_some() {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_excluded_block_on_result_return.rs.jinja",
                    crate::alef_context! {
                        core_path => core_path.as_str(),
                    },
                ));
            } else {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_excluded_block_on_plain_return.rs.jinja",
                    crate::alef_context! {
                        core_path => core_path.as_str(),
                    },
                ));
            }
        }
        if method.error_type.is_some() {
            out.push_str("        Ok(__ret)\n");
        } else {
            out.push_str("        __ret\n");
        }
        out.push_str("    }\n");
        return;
    }

    if method.error_type.is_some() {
        if method.is_async {
            if named_return_default {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_method_default_await.jinja",
                    crate::alef_context! {
                        call_expr => call_expr.as_str(),
                        return_expr => "Ok(Default::default())",
                    },
                ));
            } else if ret_conv.is_empty() {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_method_ok_await.jinja",
                    crate::alef_context! {
                        call_expr => call_expr.as_str(),
                    },
                ));
            } else {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_method_await_result.jinja",
                    crate::alef_context! {
                        call_expr => call_expr.as_str(),
                        ret_conv => ret_conv.as_str(),
                    },
                ));
            }
        } else {
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_method_block_on.jinja",
                crate::alef_context! {
                    call_expr => call_expr.as_str(),
                    result_var => "__result",
                    has_error => true,
                    wrapper => bridge_name,
                    method_name => method_name.as_str(),
                },
            ));
            if named_return_default {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_method_default_from_result.jinja",
                    crate::alef_context! {
                        return_expr => "Ok(Default::default())",
                    },
                ));
            } else {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_trait_method_ok_block_on.jinja",
                    crate::alef_context! {
                        ret_conv => ret_conv.as_str(),
                    },
                ));
            }
        }
    } else if method.is_async {
        if named_return_default {
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_method_default_await.jinja",
                crate::alef_context! {
                    call_expr => call_expr.as_str(),
                    return_expr => "Default::default()",
                },
            ));
        } else if ret_conv.is_empty() {
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_method_await_plain.jinja",
                crate::alef_context! {
                    call_expr => call_expr.as_str(),
                },
            ));
        } else {
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_method_await_result.jinja",
                crate::alef_context! {
                    call_expr => call_expr.as_str(),
                    ret_conv => ret_conv.as_str(),
                },
            ));
        }
    } else {
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_method_block_on.jinja",
            crate::alef_context! {
                call_expr => call_expr.as_str(),
                result_var => "__result",
                has_error => false,
                wrapper => bridge_name,
                method_name => method_name.as_str(),
            },
        ));
        if named_return_default {
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_method_default_from_result.jinja",
                crate::alef_context! {
                    return_expr => "Default::default()",
                },
            ));
        } else if is_ref_slice_of_str {
            out.push_str(
                "            ;\n        \
                 let __strs: Vec<&'static str> = __result\n            \
                 .into_iter()\n            \
                 .map(|s| -> &'static str { Box::leak(s.into_boxed_str()) })\n            \
                 .collect();\n        \
                 Box::leak(__strs.into_boxed_slice())\n",
            );
        } else {
            out.push_str(&crate::backends::dart::template_env::render(
                "rust_trait_method_plain_block_on_result.jinja",
                crate::alef_context! {
                    ret_conv => ret_conv.as_str(),
                },
            ));
        }
    }
    out.push_str("    }\n");
}

/// Emit a required static trait function on the wrapper.
///
/// A static associated function has no `self`, so it cannot read the per-instance
/// callback fields stored in the wrapper. It still has to exist in the trait impl to
/// satisfy the trait contract; make the unsupported runtime boundary explicit.
pub(super) fn emit_static_trait_method_stub(
    out: &mut String,
    method: &MethodDef,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    lifetime_type_names: &std::collections::HashSet<String>,
) {
    let params_sig = bridge_method_params_sig(method, source_crate_name, type_paths, lifetime_type_names);
    let return_sig = bridge_method_return_sig(method, source_crate_name, type_paths);
    let async_kw = if method.is_async { "async " } else { "" };
    out.push_str(&crate::backends::dart::template_env::render(
        "rust_method_signature.jinja",
        crate::alef_context! {
            async_kw => async_kw,
            method_name => method.name.as_str(),
            params => params_sig.as_str(),
            return_sig => return_sig.as_str(),
        },
    ));
    out.push_str(&format!(
        "        unimplemented!(\"static trait method `{}` cannot be dispatched through the Dart instance trait bridge\")\n    }}\n",
        method.name
    ));
}
