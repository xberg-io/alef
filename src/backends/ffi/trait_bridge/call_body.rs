//! `gen_vtable_call_body` — generates the body of sync vtable-forwarding methods.

use crate::codegen::generators::trait_bridge::{TraitBridgeSpec, format_type_ref};
use crate::core::ir::{MethodDef, ParamDef, PrimitiveType, TypeRef};

use super::{FfiBridgeGenerator, helpers::default_for_type};

impl FfiBridgeGenerator {
    /// Generate the body of a vtable-forwarding method call.
    ///
    /// When `inside_closure` is `true` the body will be inlined inside a
    /// `_SendFn` closure whose return type is
    /// `Box<dyn std::error::Error + Send + Sync>`.  Error construction then uses
    /// `Box::from(msg)` which satisfies that type.
    ///
    /// When `inside_closure` is `false` the body is emitted directly as the
    /// trait method body, whose return type is `Result<T, ErrorType>`.  Error
    /// construction then uses `spec.make_error(...)` to construct the trait's
    /// actual error type (e.g. `SampleCrateError::Plugin { ... }`).
    pub(super) fn gen_vtable_call_body(
        &self,
        method: &MethodDef,
        spec: &TraitBridgeSpec,
        inside_closure: bool,
    ) -> String {
        let name = &method.name;

        if method.returns_ref && matches!(&method.return_type, TypeRef::Vec(_)) {
            return format!("self.{name}_strs\n");
        }

        // A borrowed buffer has nothing to borrow from: the host's bytes are copied and released. ~keep
        let byte_buffer = super::returns_byte_buffer(&method.return_type);
        if byte_buffer && method.returns_ref {
            return format!(
                "compile_error!(\"trait bridge method `{name}` returns borrowed bytes, which the C ABI cannot \
                 carry: return `Vec<u8>`, or list it in `ffi_skip_methods`\")\n"
            );
        }

        // A `Unit`-returning method with one `&mut T` DTO parameter is the post-processor shape:
        // the host gets its own copy of the document, so the bridge must give it an out-slot to
        // hand the (optionally) updated value back. `opaque_type_names` is empty because every
        // `Named` parameter crosses here as JSON -- there is no host-owned handle to exclude.
        let opaque_type_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        let writeback = crate::codegen::generators::trait_bridge::writeback_param(method, &opaque_type_names);

        let mut out = String::with_capacity(512);
        let has_error = method.error_type.is_some();

        let make_err = |msg_literal: String| -> String {
            let msg_literal = msg_literal.trim_end().to_string();
            if inside_closure {
                format!("return Err(Box::from({msg_literal}));\n")
            } else {
                let coerced = if msg_literal.starts_with('"') {
                    format!("{msg_literal}.to_string()")
                } else {
                    msg_literal
                };
                format!("return Err({});\n", spec.make_error(&coerced))
            }
        };

        out.push_str(&crate::backends::ffi::template_env::render(
            "ffi_vtable_extract.jinja",
            crate::alef_context! {
                name => name,
            },
        ));
        if has_error {
            let null_msg = crate::backends::ffi::template_env::render(
                "ffi_vtable_not_initialised_msg.jinja",
                crate::alef_context! {
                    name => name,
                },
            );
            out.push_str(&make_err(null_msg));
        } else {
            let default_expr = default_for_type(&method.return_type);
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_return_default_4.jinja",
                crate::alef_context! {
                    wrapper => spec.wrapper_name(),
                    method_name => name,
                    default_expr => &default_expr,
                },
            ));
        }
        out.push_str(
            "};
",
        );

        for p in &method.params {
            let effective_optional = p.optional || matches!(&p.ty, TypeRef::Optional(_));
            let inner_ty: &TypeRef = match &p.ty {
                TypeRef::Optional(inner) => inner.as_ref(),
                other => other,
            };

            if effective_optional {
                match inner_ty {
                    TypeRef::String | TypeRef::Char | TypeRef::Path => {
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_opt_str_storage_and_ptr.jinja",
                            crate::alef_context! {
                                name => &p.name,
                                is_ref => p.is_ref,
                            },
                        ));
                    }
                    TypeRef::Named(_)
                    | TypeRef::Json
                    | TypeRef::Vec(_)
                    | TypeRef::Map(_, _)
                    | TypeRef::Primitive(_)
                    | TypeRef::Duration => {
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_opt_json_storage_open.jinja",
                            crate::alef_context! {
                                name => &p.name,
                            },
                        ));
                        // A `Duration` crosses as milliseconds, not as serde's `{secs, nanos}`.
                        out.push_str(match inner_ty {
                            TypeRef::Duration => "    let s = v.as_millis().to_string();\n",
                            _ => "    let s = serde_json::to_string(v).unwrap_or_default();\n",
                        });
                        out.push_str(
                            "    std::ffi::CString::new(s).ok()
",
                        );
                        out.push_str(
                            "});
",
                        );
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_opt_nullable_ptr.jinja",
                            crate::alef_context! {
                                name => &p.name,
                            },
                        ));
                    }
                    _ => {}
                }
            } else {
                match inner_ty {
                    TypeRef::String | TypeRef::Char | TypeRef::Path => {
                        let (val, needs_as_ref) = match inner_ty {
                            TypeRef::Path => {
                                let expr = format!("{}.to_string_lossy()", p.name);
                                (expr, true)
                            }
                            _ => {
                                let expr = if p.is_ref {
                                    p.name.clone()
                                } else {
                                    format!("{}.as_str()", p.name)
                                };
                                (expr, false)
                            }
                        };
                        let arg = if needs_as_ref { format!("{val}.as_ref()") } else { val };
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_cs_match_open.jinja",
                            crate::alef_context! {
                                name => &p.name,
                                arg => &arg,
                            },
                        ));
                        out.push_str(
                            "    Ok(s) => s,
",
                        );
                        out.push_str(
                            "    Err(_) => {
",
                        );
                        if has_error {
                            let param_name = &p.name;
                            let param_err_msg = crate::backends::ffi::template_env::render(
                                "ffi_nul_byte_param_msg.jinja",
                                crate::alef_context! {
                                    name => param_name,
                                },
                            );
                            out.push_str(&make_err(param_err_msg));
                        } else {
                            let default_expr = default_for_type(&method.return_type);
                            out.push_str(&crate::backends::ffi::template_env::render(
                                "ffi_return_default_8.jinja",
                                crate::alef_context! {
                                    default_expr => &default_expr,
                                },
                            ));
                        }
                        out.push_str(
                            "    }
",
                        );
                        out.push_str(
                            "};
",
                        );
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_cs_as_ptr.jinja",
                            crate::alef_context! {
                                name => &p.name,
                            },
                        ));
                    }
                    TypeRef::Json | TypeRef::Named(_) | TypeRef::Vec(_) | TypeRef::Map(_, _) => {
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_json_to_string.jinja",
                            crate::alef_context! {
                                name => &p.name,
                            },
                        ));
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_json_cs_match_open.jinja",
                            crate::alef_context! {
                                name => &p.name,
                            },
                        ));
                        out.push_str(
                            "    Ok(s) => s,
",
                        );
                        out.push_str(
                            "    Err(_) => {
",
                        );
                        if has_error {
                            let param_name = &p.name;
                            let param_err_msg = crate::backends::ffi::template_env::render(
                                "ffi_nul_byte_json_param_msg.jinja",
                                crate::alef_context! {
                                    name => param_name,
                                },
                            );
                            out.push_str(&make_err(param_err_msg));
                        } else {
                            let default_expr = default_for_type(&method.return_type);
                            out.push_str(&crate::backends::ffi::template_env::render(
                                "ffi_return_default_8.jinja",
                                crate::alef_context! {
                                    default_expr => &default_expr,
                                },
                            ));
                        }
                        out.push_str(
                            "    }
",
                        );
                        out.push_str(
                            "};
",
                        );
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_cs_as_ptr.jinja",
                            crate::alef_context! {
                                name => &p.name,
                            },
                        ));
                    }
                    _ => {}
                }
            }
        }

        let mut call_args = vec!["self.user_data".to_string()];
        for p in &method.params {
            let effective_optional = p.optional || matches!(&p.ty, TypeRef::Optional(_));
            let inner_ty: &TypeRef = match &p.ty {
                TypeRef::Optional(inner) => inner.as_ref(),
                other => other,
            };
            let arg = if effective_optional {
                format!("{}_ptr", p.name)
            } else {
                match inner_ty {
                    TypeRef::String
                    | TypeRef::Char
                    | TypeRef::Path
                    | TypeRef::Json
                    | TypeRef::Named(_)
                    | TypeRef::Vec(_)
                    | TypeRef::Map(_, _) => format!("{}_ptr", p.name),
                    TypeRef::Primitive(PrimitiveType::Bool) => format!("{} as i32", p.name),
                    TypeRef::Bytes => format!("{}.as_ptr()", p.name),
                    TypeRef::Duration => format!("u64::try_from({}.as_millis()).unwrap_or(u64::MAX)", p.name),
                    _ => p.name.clone(),
                }
            };
            call_args.push(arg);
            if matches!(&p.ty, TypeRef::Bytes) {
                call_args.push(format!("{}.len()", p.name));
            }
            if writeback.is_some_and(|w| w.name == p.name) {
                // The async wrapper declares this slot inside its `spawn_blocking` closure and
                // returns it alongside the call result; the sync body declares it here. Either
                // way the callee writes through `&mut`, never through a copied null pointer.
                if !inside_closure {
                    out.push_str("let mut _out_");
                    out.push_str(&p.name);
                    out.push_str(": *mut std::ffi::c_char = std::ptr::null_mut();\n");
                }
                call_args.push(format!("&mut _out_{}", p.name));
            }
        }

        let needs_result_out = super::returns_through_out_result(&method.return_type, has_error);
        if byte_buffer {
            out.push_str("let mut _out_result: *mut u8 = std::ptr::null_mut();\n");
            out.push_str("let mut _out_result_len: usize = 0;\n");
            call_args.push("&mut _out_result".to_string());
            call_args.push("&mut _out_result_len".to_string());
        } else if needs_result_out {
            out.push_str("let mut _out_result: *mut std::ffi::c_char = std::ptr::null_mut();\n");
            call_args.push("&mut _out_result".to_string());
        }
        let needs_out_error = has_error || needs_result_out;
        if needs_out_error {
            out.push_str(
                "let mut _out_error: *mut std::ffi::c_char = std::ptr::null_mut();
",
            );
            call_args.push("&mut _out_error".to_string());
        }

        let args_str = call_args.join(", ");

        out.push_str("// SAFETY: fp is a valid non-null function pointer; all temporaries outlive this call;\n");
        out.push_str("// user_data validity is the caller's responsibility (documented in the vtable API).\n");
        // tripping clippy::let_and_return. Skip the binding in that case and emit the
        let tail_returns_rc_only = !has_error
            && matches!(
                method.return_type,
                TypeRef::Primitive(
                    PrimitiveType::U8
                        | PrimitiveType::U16
                        | PrimitiveType::U32
                        | PrimitiveType::U64
                        | PrimitiveType::I8
                        | PrimitiveType::I16
                        | PrimitiveType::I32
                        | PrimitiveType::I64
                        | PrimitiveType::F32
                        | PrimitiveType::F64
                        | PrimitiveType::Usize
                        | PrimitiveType::Isize,
                ) | TypeRef::Duration
            );
        if !tail_returns_rc_only {
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_unsafe_fp_call.jinja",
                crate::alef_context! {
                    args => &args_str,
                },
            ));
        }

        if !has_error && needs_result_out {
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_vtable_infallible_error_check.jinja",
                crate::alef_context! {
                    name => name,
                    wrapper => spec.wrapper_name(),
                    vtable_expr => "self.vtable",
                },
            ));
        }

        if has_error {
            let error_return = make_err("msg".to_string());
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_vtable_error_check.jinja",
                crate::alef_context! {
                    name => name,
                    vtable_expr => "self.vtable",
                    error_return => &error_return,
                },
            ));

            if !inside_closure && let Some(wb) = writeback {
                out.push_str(&self.gen_writeback_apply(wb, method, spec, "self.vtable", &wb.name));
            }

            match &method.return_type {
                TypeRef::Unit => {
                    out.push_str(
                        "Ok(())
",
                    );
                }
                ty if super::returns_byte_buffer(ty) => {
                    let optional = matches!(ty, TypeRef::Optional(_));
                    out.push_str("if _out_result.is_null() {\n");
                    if optional {
                        out.push_str("    return Ok(None);\n");
                    } else {
                        let null_result_msg = crate::backends::ffi::template_env::render(
                            "ffi_vtable_null_out_result_msg.jinja",
                            crate::alef_context! { name => name },
                        );
                        out.push_str(&make_err(null_result_msg));
                    }
                    out.push_str("}\n");
                    out.push_str(&take_out_bytes("self.vtable"));
                    out.push_str(if optional { "Ok(Some(bytes))\n" } else { "Ok(bytes)\n" });
                }
                TypeRef::String | TypeRef::Char | TypeRef::Path => {
                    out.push_str(&crate::backends::ffi::template_env::render(
                        "ffi_decode_string_result.jinja",
                        crate::alef_context! { vtable_expr => "self.vtable" },
                    ));
                }
                TypeRef::Named(_) | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) => {
                    let ret_ty = format_type_ref(&method.return_type, &spec.type_paths);
                    out.push_str(
                        "if _out_result.is_null() {
",
                    );
                    let null_result_msg = crate::backends::ffi::template_env::render(
                        "ffi_vtable_null_out_result_msg.jinja",
                        crate::alef_context! {
                            name => name,
                        },
                    );
                    out.push_str(&make_err(null_result_msg));
                    out.push_str(
                        "}
",
                    );
                    out.push_str("// SAFETY: out_result was written by the callee as a valid NUL-terminated string.\n");
                    out.push_str(
                        "let json = unsafe { std::ffi::CStr::from_ptr(_out_result) }.to_string_lossy().into_owned();\n",
                    );
                    out.push_str("if let Some(free_fn) = self.vtable.free_string {\n");
                    out.push_str("    // SAFETY: free_fn is the vtable-provided destructor for callback strings.\n");
                    out.push_str("    unsafe { free_fn(_out_result) };\n");
                    out.push_str("}\n");
                    if inside_closure {
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_serde_from_str_err.jinja",
                            crate::alef_context! {
                                ret_ty => &ret_ty,
                                bare_name => matches!(&method.return_type, TypeRef::Named(_)),
                            },
                        ));
                    } else {
                        let err_constructor = spec.make_error("e.to_string()");
                        out.push_str(&crate::backends::ffi::template_env::render(
                            "ffi_sync_serde_from_str_err.jinja",
                            crate::alef_context! {
                                ret_ty => &ret_ty,
                                bare_name => matches!(&method.return_type, TypeRef::Named(_)),
                                err_constructor => &err_constructor,
                            },
                        ));
                    }
                }
                TypeRef::Optional(_) | TypeRef::Primitive(_) | TypeRef::Duration => {
                    let optional = matches!(method.return_type, TypeRef::Optional(_));
                    out.push_str("if _out_result.is_null() {\n");
                    if optional {
                        out.push_str("    return Ok(None);\n");
                    } else {
                        let null_result_msg = crate::backends::ffi::template_env::render(
                            "ffi_vtable_null_out_result_msg.jinja",
                            crate::alef_context! { name => name },
                        );
                        out.push_str(&make_err(null_result_msg));
                    }
                    out.push_str("}\n");
                    out.push_str(&take_out_result("self.vtable"));
                    let (wire_ty, convert) = scalar_wire_type(&method.return_type, &spec.type_paths);
                    let bare_name = names_an_optional_type(&method.return_type);
                    let map_err = if inside_closure {
                        "Box::from(e.to_string()) as Box<dyn std::error::Error + Send + Sync>".to_string()
                    } else {
                        spec.make_error("e.to_string()")
                    };
                    let decoded = crate::backends::ffi::template_env::render(
                        "ffi_sync_serde_from_str_err.jinja",
                        crate::alef_context! {
                            ret_ty => &wire_ty,
                            bare_name => bare_name,
                            err_constructor => &map_err,
                        },
                    );
                    out.push_str(decoded.trim_end());
                    out.push_str(convert);
                    out.push('\n');
                }
                other => {
                    let ret_ty = format_type_ref(other, &spec.type_paths);
                    out.push_str(&crate::backends::ffi::template_env::render(
                        "ffi_ok_rc_as.jinja",
                        crate::alef_context! {
                            ret_ty => &ret_ty,
                        },
                    ));
                }
            }
        } else {
            if !inside_closure && let Some(wb) = writeback {
                out.push_str(&self.gen_writeback_apply(wb, method, spec, "self.vtable", &wb.name));
            }
            match &method.return_type {
                TypeRef::Unit => {}
                ty if super::returns_byte_buffer(ty) => {
                    let optional = matches!(ty, TypeRef::Optional(_));
                    out.push_str("if _out_result.is_null() {\n");
                    if optional {
                        out.push_str("    return None;\n");
                    } else {
                        out.push_str(&format!(
                            "    tracing::warn!(wrapper = \"{wrapper}\", method = \"{name}\", \"host wrote no result; returning default\");\n",
                            wrapper = spec.wrapper_name(),
                        ));
                        out.push_str("    return Default::default();\n");
                    }
                    out.push_str("}\n");
                    out.push_str(&take_out_bytes("self.vtable"));
                    out.push_str(if optional { "Some(bytes)\n" } else { "bytes\n" });
                }
                TypeRef::String | TypeRef::Char | TypeRef::Path => {
                    out.push_str(&crate::backends::ffi::template_env::render(
                        "ffi_decode_string_value.jinja",
                        crate::alef_context! {
                            wrapper => spec.wrapper_name(),
                            method_name => name,
                            vtable_expr => "self.vtable",
                        },
                    ));
                }
                TypeRef::Named(_) | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) => {
                    let ret_ty = format_type_ref(&method.return_type, &spec.type_paths);
                    out.push_str(
                        "if _out_result.is_null() {
",
                    );
                    out.push_str(&format!(
                        "    tracing::warn!(wrapper = \"{wrapper}\", method = \"{name}\", \"host wrote no result; returning default\");
",
                        wrapper = spec.wrapper_name(),
                    ));
                    out.push_str(
                        "    return Default::default();
",
                    );
                    out.push_str(
                        "}
",
                    );
                    out.push_str("// SAFETY: out_result was written by the callee as a valid NUL-terminated string.\n");
                    out.push_str(
                        "let json = unsafe { std::ffi::CStr::from_ptr(_out_result) }.to_string_lossy().into_owned();\n",
                    );
                    out.push_str("if let Some(free_fn) = self.vtable.free_string {\n");
                    out.push_str("    // SAFETY: free_fn is the vtable-provided destructor for callback strings.\n");
                    out.push_str("    unsafe { free_fn(_out_result) };\n");
                    out.push_str("}\n");
                    out.push_str(&crate::backends::ffi::template_env::render(
                        "ffi_serde_from_str_default.jinja",
                        crate::alef_context! {
                            wrapper => spec.wrapper_name(),
                            method_name => name,
                            ret_ty => &ret_ty,
                                bare_name => matches!(&method.return_type, TypeRef::Named(_)),
                        },
                    ));
                }
                TypeRef::Primitive(PrimitiveType::Bool) => {
                    out.push_str(
                        "_rc != 0
",
                    );
                }
                TypeRef::Primitive(_) => {
                    // (no preceding `let _rc = ...;`) to avoid clippy::let_and_return.
                    out.push_str(&crate::backends::ffi::template_env::render(
                        "ffi_unsafe_fp_tail.jinja",
                        crate::alef_context! {
                            args => &args_str,
                        },
                    ));
                }
                TypeRef::Duration => {
                    out.push_str("std::time::Duration::from_millis(");
                    let call = crate::backends::ffi::template_env::render(
                        "ffi_unsafe_fp_tail.jinja",
                        crate::alef_context! { args => &args_str },
                    );
                    out.push_str(call.trim_end());
                    out.push_str(")\n");
                }
                TypeRef::Optional(_) => {
                    out.push_str("if _out_result.is_null() {\n    return None;\n}\n");
                    out.push_str(&take_out_result("self.vtable"));
                    let (wire_ty, convert) = scalar_wire_type(&method.return_type, &spec.type_paths);
                    // The default template has already unwrapped the `Result`, leaving the `Option`. ~keep
                    let convert = if convert.is_empty() {
                        ""
                    } else {
                        ".map(std::time::Duration::from_millis)"
                    };
                    let decoded = crate::backends::ffi::template_env::render(
                        "ffi_serde_from_str_default.jinja",
                        crate::alef_context! {
                            wrapper => spec.wrapper_name(),
                            method_name => name,
                            ret_ty => &wire_ty,
                            bare_name => names_an_optional_type(&method.return_type),
                        },
                    );
                    out.push_str(decoded.trim_end());
                    out.push_str(convert);
                    out.push('\n');
                }
                TypeRef::Bytes => {} // handled by the byte-buffer arm
            }
        }

        out
    }

    /// Emit the statement that applies a host-written reply to the caller's `&mut` parameter.
    ///
    /// `target_expr` is the expression naming the mutable target: the parameter itself in a sync
    /// bridge, or the hoisted borrow captured outside the async `spawn_blocking` closure. A null
    /// out-slot means the host left the value unchanged (the pre-fix, and still supported, case).
    pub(super) fn gen_writeback_apply(
        &self,
        param: &ParamDef,
        method: &MethodDef,
        spec: &TraitBridgeSpec,
        vtable_expr: &str,
        target_expr: &str,
    ) -> String {
        let name = &param.name;
        let core_ty = format_type_ref(&param.ty, &spec.type_paths);
        let mut out = String::with_capacity(512);

        out.push_str(&format!("if !_out_{name}.is_null() {{\n"));
        out.push_str("    // SAFETY: the callee wrote the out-slot as a valid NUL-terminated JSON string.\n");
        out.push_str(&format!(
            "    let __alef_wb_json = unsafe {{ std::ffi::CStr::from_ptr(_out_{name}) }}.to_string_lossy().into_owned();\n"
        ));
        out.push_str(&format!("    if let Some(free_fn) = {vtable_expr}.free_string {{\n"));
        out.push_str("        // SAFETY: free_fn is the vtable-provided destructor for callback strings.\n");
        out.push_str(&format!("        unsafe {{ free_fn(_out_{name}) }};\n"));
        out.push_str("    }\n");
        let redact = crate::codegen::secret_errors::redact_json(&core_ty);
        out.push_str(&format!(
            "    match serde_json::from_str::<{core_ty}>(&__alef_wb_json){redact} {{\n        Ok(__alef_wb_value) => *{target_expr} = __alef_wb_value,\n        Err(e) => {{\n"
        ));
        if method.error_type.is_some() {
            let err = spec.make_error(&format!(
                "format!(\"Plugin '{{}}' method '{name}' returned an invalid updated value: {{}}\", self.cached_name, e)"
            ));
            out.push_str(&format!("            return Err({err});\n"));
        } else {
            out.push_str(&format!(
                "            tracing::warn!(wrapper = \"{0}\", method = \"{name}\", error = %e, \"host returned an invalid updated value; leaving the original unchanged\");\n",
                spec.wrapper_name()
            ));
        }
        out.push_str("        }\n    }\n}\n");
        out
    }
}

/// Copy the callee's `out_result` string and hand it back to the host's destructor.
fn take_out_result(vtable_expr: &str) -> String {
    format!(
        "// SAFETY: out_result was written by the callee as a valid NUL-terminated string.\n\
         let json = unsafe {{ std::ffi::CStr::from_ptr(_out_result) }}.to_string_lossy().into_owned();\n\
         if let Some(free_fn) = {vtable_expr}.free_string {{\n    \
             // SAFETY: free_fn is the vtable-provided destructor for callback strings.\n    \
             unsafe {{ free_fn(_out_result) }};\n\
         }}\n"
    )
}

/// Copy the callee's `out_result` buffer and hand it back to the host's destructor.
fn take_out_bytes(vtable_expr: &str) -> String {
    format!(
        "// SAFETY: the callee wrote `_out_result_len` initialised bytes at the non-null out_result.\n\
         let bytes = unsafe {{ std::slice::from_raw_parts(_out_result, _out_result_len) }}.to_vec();\n\
         if let Some(free_fn) = {vtable_expr}.free_string {{\n    \
             // SAFETY: free_fn is the vtable-provided destructor for callback allocations.\n    \
             unsafe {{ free_fn(_out_result.cast()) }};\n\
         }}\n"
    )
}

/// The type the JSON of a scalar or optional return is parsed as, and the conversion from it to the
/// declared type. A `Duration` crosses as milliseconds, not as serde's `{secs, nanos}`.
fn scalar_wire_type(ty: &TypeRef, type_paths: &std::collections::HashMap<String, String>) -> (String, &'static str) {
    match ty {
        TypeRef::Duration => ("u64".to_string(), ".map(std::time::Duration::from_millis)"),
        TypeRef::Optional(inner) if matches!(**inner, TypeRef::Duration) => (
            "Option<u64>".to_string(),
            ".map(|millis| millis.map(std::time::Duration::from_millis))",
        ),
        _ => (format_type_ref(ty, type_paths), ""),
    }
}

/// Whether a host may spell this optional return as an enum's bare variant name.
fn names_an_optional_type(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Optional(inner) if matches!(**inner, TypeRef::Named(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::generators::trait_bridge::TraitBridgeSpec;
    use crate::core::config::TraitBridgeConfig;
    use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeRef};
    use std::collections::HashMap;

    fn make_simple_trait_spec<'a>(
        trait_def: &'a crate::core::ir::TypeDef,
        bridge_cfg: &'a TraitBridgeConfig,
    ) -> TraitBridgeSpec<'a> {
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

    fn make_generator() -> FfiBridgeGenerator {
        FfiBridgeGenerator {
            prefix: "ml".to_string(),
            core_import: "my_lib".to_string(),
            type_paths: HashMap::new(),
            error_type: "MyError".to_string(),
            plugin_error_constructor: None,
            lifetime_type_names: Default::default(),
        }
    }

    fn make_bridge_cfg() -> TraitBridgeConfig {
        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: "TestTrait".to_string(),
            super_trait: None,
            registry_getter: None,
            register_fn: None,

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

    fn make_trait_def(name: &str, methods: Vec<MethodDef>) -> crate::core::ir::TypeDef {
        crate::core::ir::TypeDef {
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

    fn make_method(name: &str, return_type: TypeRef, has_error: bool) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![],
            return_type,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: if has_error {
                Some("Box<dyn std::error::Error + Send + Sync>".to_string())
            } else {
                None
            },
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

    #[test]
    fn call_body_checks_fp_not_null() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg();
        let method = make_method("run", TypeRef::Unit, false);
        let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
        let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

        let body = generator.gen_vtable_call_body(&method, &spec, true);
        assert!(body.contains("self.vtable.run"), "must access vtable fn ptr");
        assert!(body.contains("else {"), "must check for None fn ptr");
    }

    #[test]
    fn call_body_fallible_method_returns_err_on_rc_nonzero() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg();
        let method = make_method("process", TypeRef::String, true);
        let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
        let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

        let body = generator.gen_vtable_call_body(&method, &spec, true);
        assert!(
            body.contains("Err(Box::from("),
            "fallible method must return Err on failure (inside_closure=true)"
        );
        assert!(body.contains("_out_error"), "must use out_error param");
    }

    #[test]
    fn call_body_infallible_complex_method_consumes_host_error() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg();
        let method = make_method("render", TypeRef::String, false);
        let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
        let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

        let body = generator.gen_vtable_call_body(&method, &spec, false);

        assert!(body.contains("if _rc != 0"));
        assert!(body.contains("CStr::from_ptr(_out_error)"));
        assert!(body.contains("free_fn(_out_error)"));
        assert!(body.contains("host callback failed; returning default"));
    }

    #[test]
    fn call_body_string_param_uses_cstring() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg();
        let method = MethodDef {
            name: "greet".to_string(),
            params: vec![ParamDef {
                name: "msg".to_string(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                sanitized: false,
                typed_default: None,
                is_ref: true,
                is_mut: false,
                newtype_wrapper: None,
                original_type: None,
                map_is_ahash: false,
                map_key_is_cow: false,
                vec_inner_is_ref: false,
                map_is_btree: false,
                core_wrapper: crate::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: None,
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
        };
        let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
        let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

        let body = generator.gen_vtable_call_body(&method, &spec, true);
        assert!(body.contains("CString::new"), "string param must convert to CString");
        assert!(body.contains("msg_ptr"), "must create _ptr binding for string param");
    }

    #[test]
    fn call_body_infallible_bool_return() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg();
        let method = make_method("ping", TypeRef::Primitive(PrimitiveType::Bool), false);
        let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
        let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

        let body = generator.gen_vtable_call_body(&method, &spec, true);
        assert!(body.contains("_rc != 0"), "bool return must compare rc to 0");
    }

    /// Regression (#114): call body for a Bytes parameter must pass both `.as_ptr()` and
    /// `.len()` to the vtable call.  The vtable field now has a companion `{name}_len: usize`
    /// immediately after `{name}: *const u8`, and the call body must supply both arguments.
    /// A payload containing a 0x00 byte would be silently truncated if only the pointer were
    /// passed and the callee fell back to a strlen scan.
    #[test]
    fn call_body_bytes_param_passes_ptr_and_len() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg();
        let method = MethodDef {
            name: "ingest".to_string(),
            params: vec![ParamDef {
                name: "data".to_string(),
                ty: TypeRef::Bytes,
                optional: false,
                default: None,
                sanitized: false,
                typed_default: None,
                is_ref: true,
                is_mut: false,
                newtype_wrapper: None,
                original_type: None,
                map_is_ahash: false,
                map_key_is_cow: false,
                vec_inner_is_ref: false,
                map_is_btree: false,
                core_wrapper: crate::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: None,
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
        };
        let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
        let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

        let body = generator.gen_vtable_call_body(&method, &spec, true);
        assert!(
            body.contains("data.as_ptr()"),
            "call body must pass `.as_ptr()` for Bytes param;\nactual:\n{body}"
        );
        assert!(
            body.contains("data.len()"),
            "call body must pass `.len()` companion for Bytes param;\nactual:\n{body}"
        );
    }

    /// Regression: sync method bodies (inside_closure=false) must not emit bare &'static str
    /// literals when the error constructor wraps a String (e.g. `MyError::Other(String)`).
    ///
    /// Before the fix, `make_err("\"some message\"")` with `inside_closure=false` produced
    /// `MyError::from("some message")` — a `&'static str` — which fails to compile when the
    /// error variant requires a `String`.  After the fix every static-string error path emits
    /// `"some message".to_string()`.
    #[test]
    fn bug_sync_static_error_literal_coerced_to_string() {
        let generator = make_generator();
        let bridge_cfg = make_bridge_cfg();
        let method = MethodDef {
            name: "submit".to_string(),
            params: vec![ParamDef {
                name: "doc".to_string(),
                ty: TypeRef::Named("MyDoc".to_string()),
                optional: false,
                default: None,
                sanitized: false,
                typed_default: None,
                is_ref: true,
                is_mut: false,
                newtype_wrapper: None,
                original_type: None,
                map_is_ahash: false,
                map_key_is_cow: false,
                vec_inner_is_ref: false,
                map_is_btree: false,
                core_wrapper: crate::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: Some("MyError".to_string()),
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
        };
        let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
        let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

        let sync_body = generator.gen_vtable_call_body(&method, &spec, false);

        assert!(
            sync_body.contains("\".to_string()"),
            "sync body must coerce string literals to String via .to_string();\n\
             actual body:\n{sync_body}"
        );

        for line in sync_body.lines() {
            if line.contains("MyError::from(\"") {
                assert!(
                    line.contains(".to_string()"),
                    "string literal passed to error constructor without .to_string():\n  {line}\n\
                     full body:\n{sync_body}"
                );
            }
        }
    }
}
