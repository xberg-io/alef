use crate::codegen::generators::binding_helpers::resolve_err_conv;
use crate::codegen::generators::binding_helpers::{
    apply_return_newtype_unwrap, gen_async_body_with_error_type as gen_async_body, gen_call_args, gen_call_args_cfg,
    gen_call_args_with_let_bindings_mutex_json_str, gen_named_let_bindings, gen_named_let_bindings_by_ref,
    gen_serde_let_bindings, gen_unimplemented_body, has_named_params, map_return,
};
use crate::codegen::generators::{AdapterBodies, AsyncPattern, RustBindingConfig};
use crate::codegen::mut_writeback;
use crate::codegen::shared::function_sig_defaults;
use crate::codegen::type_mapper::{TypeMapper, map_binding_type};
use crate::core::ir::{ApiSurface, FunctionDef, ParamDef, TypeRef};
use ahash::{AHashMap, AHashSet};

/// Detect whether the core-call expression already evaluates to `Arc<T>` for the
/// binding's `inner` field. Used to avoid wrapping `Self { inner: Arc::new(self.inner.clone()) }`
/// where `self.inner` is already `Arc<T>`.
fn expr_is_already_arc(expr: &str) -> bool {
    let trimmed = expr.trim();
    trimmed == "self.inner"
        || trimmed == "self.inner.clone()"
        || trimmed.starts_with("self.inner.as_ref()")
        || trimmed.starts_with("self.inner.clone()")
}

/// Build the Arc-wrapping expression for an opaque type's `inner` field. Wraps in a
/// `Mutex` when the opaque type has `&mut self` methods (signalled by `mutex_types`).
fn arc_wrap_expr(val: &str, name: &str, mutex_types: &AHashSet<String>) -> String {
    if mutex_types.contains(name) {
        format!("Arc::new(std::sync::Mutex::new({val}))")
    } else {
        format!("Arc::new({val})")
    }
}

/// Compute the cast target for a leaf primitive given the active wide-integer cast flags.
///
/// Mirrors the extendr type mapper: large ints (`usize`/`u64`/`i64`/`isize`) map to `f64`
/// when `cast_large_ints_to_f64` is set, and small unsigned ints (`u8`/`u16`/`u32`) map to
/// `i32` when `cast_uints_to_i32` is set. Returns `None` for any primitive the mapper leaves
/// unchanged, so backends that do not set these flags (pyo3/napi/wasm) never trigger a cast.
fn wide_int_cast_target(
    prim: &crate::core::ir::PrimitiveType,
    cast_large_ints_to_f64: bool,
    cast_uints_to_i32: bool,
) -> Option<&'static str> {
    use crate::core::ir::PrimitiveType;
    match prim {
        PrimitiveType::Usize | PrimitiveType::U64 | PrimitiveType::I64 | PrimitiveType::Isize
            if cast_large_ints_to_f64 =>
        {
            Some("f64")
        }
        PrimitiveType::U8 | PrimitiveType::U16 | PrimitiveType::U32 if cast_uints_to_i32 => Some("i32"),
        _ => None,
    }
}

/// When a wide-integer cast flag rewrites the return type's leaf primitive to a different
/// R-representable type, cast the core-call result so the wrapper body matches the rendered
/// signature (e.g. body yields `Vec<usize>` but the signature says `Vec<f64>`).
///
/// Returns `None` when no cast is needed (no flags set, or the primitive is left unchanged by
/// the mapper). Handles the four shapes the mapper can rewrite: scalar `P`, `Vec<P>`,
/// `Option<P>`, and `Option<Vec<P>>`. `expr` must already be the unwrapped value (the `Ok`
/// payload / awaited value), never a `Result` or a serialized `String`.
fn cast_return_expr(
    ret: &TypeRef,
    expr: &str,
    cast_large_ints_to_f64: bool,
    cast_uints_to_i32: bool,
) -> Option<String> {
    // A binding holds a duration as milliseconds whatever numbers its host takes. ~keep
    let millis = if cast_large_ints_to_f64 { "f64" } else { "u64" };
    match ret {
        TypeRef::Duration => Some(format!("({expr}).as_millis() as {millis}")),
        TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Duration) => {
            Some(format!("{expr}.map(|v| v.as_millis() as {millis})"))
        }
        _ if !cast_large_ints_to_f64 && !cast_uints_to_i32 => None,
        TypeRef::Primitive(prim) => {
            let target = wide_int_cast_target(prim, cast_large_ints_to_f64, cast_uints_to_i32)?;
            Some(format!("({expr}) as {target}"))
        }
        TypeRef::Vec(inner) => {
            let TypeRef::Primitive(prim) = inner.as_ref() else {
                return None;
            };
            let target = wide_int_cast_target(prim, cast_large_ints_to_f64, cast_uints_to_i32)?;
            Some(format!(
                "{expr}{}",
                super::binding_helpers::host_list_suffix(prim, target)
            ))
        }
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Primitive(prim) => {
                let target = wide_int_cast_target(prim, cast_large_ints_to_f64, cast_uints_to_i32)?;
                Some(format!("{expr}.map(|v| v as {target})"))
            }
            TypeRef::Vec(vinner) => {
                let TypeRef::Primitive(prim) = vinner.as_ref() else {
                    return None;
                };
                let target = wide_int_cast_target(prim, cast_large_ints_to_f64, cast_uints_to_i32)?;
                let list = super::binding_helpers::host_list_suffix(prim, target);
                Some(format!("{expr}.map(|xs| xs{list})"))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether the parameter at `idx` should be accepted as `PyRef<'_, T>` rather than extracted by
/// value. Only a non-opaque `Named` parameter that the core borrows (`is_ref`), is not itself
/// optional, is not promoted behind an earlier optional parameter, and is not `&mut` qualifies;
/// the backend must also have emitted a borrowed `From<&T>` conversion for the name.
fn is_pyref_param(params: &[ParamDef], idx: usize, opaque_types: &AHashSet<String>, cfg: &RustBindingConfig) -> bool {
    if !cfg.pyref_named_params {
        return false;
    }
    let p = &params[idx];
    if !p.is_ref || p.optional || p.is_mut || params[..idx].iter().any(|earlier| earlier.optional) {
        return false;
    }
    let TypeRef::Named(name) = &p.ty else {
        return false;
    };
    if opaque_types.contains(name.as_str()) {
        return false;
    }
    cfg.pyref_param_type_names
        .is_none_or(|names| names.contains(name.as_str()))
}

/// Core type path for a `Named` parameter, preferring the real module path when known.
fn named_core_path_for(name: &str, core_import: &str, cfg: &RustBindingConfig) -> String {
    cfg.type_paths
        .and_then(|paths| paths.get(name))
        .cloned()
        .unwrap_or_else(|| format!("{core_import}::{name}"))
}

/// Whether a function that cannot delegate converts its arguments through serde.
pub(crate) fn takes_serde_path(func: &FunctionDef, opaque_types: &AHashSet<String>, has_serde: bool) -> bool {
    has_serde && has_named_params(&func.params, opaque_types) && func.error_type.is_some()
}

/// Generate a free function. Equivalent to `gen_function_with_mutex` with no mutex types.
pub fn gen_function(
    func: &FunctionDef,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
    adapter_bodies: &AdapterBodies,
    opaque_types: &AHashSet<String>,
) -> String {
    gen_function_with_mutex(func, mapper, cfg, adapter_bodies, opaque_types, &AHashSet::new())
}

/// Generate a free function. `mutex_types` is the subset of opaque types whose `inner`
/// field is `Arc<Mutex<T>>` (because the type has `&mut self` methods); their
/// constructors emit `Arc::new(Mutex::new(v))` instead of `Arc::new(v)`.
pub fn gen_function_with_mutex(
    func: &FunctionDef,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
    adapter_bodies: &AdapterBodies,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
) -> String {
    let map_fn = |ty: &crate::core::ir::TypeRef| map_binding_type(ty, mapper, cfg.bytes_type_override);
    // A custom (serde) adapter body takes its own path and never consumes the named let bindings,
    // so a `PyRef` there would have nothing to convert it; keep those parameters by value.
    let can_delegate =
        crate::codegen::generators::can_auto_delegate_function_with_named_let_bindings(func, opaque_types);
    let pyref_idxs: Vec<usize> = if can_delegate {
        (0..func.params.len())
            .filter(|idx| is_pyref_param(&func.params, *idx, opaque_types, cfg))
            .collect()
    } else {
        Vec::new()
    };
    let mut param_strings: Vec<String> = if cfg.named_non_opaque_params_by_ref {
        let mut seen_optional = false;
        func.params
            .iter()
            .enumerate()
            .map(|(idx, p)| {
                if p.optional {
                    seen_optional = true;
                }
                let promoted =
                    seen_optional && !p.optional && crate::codegen::shared::is_promoted_optional(&func.params, idx);
                let ty = match &p.ty {
                    TypeRef::Named(n) if !opaque_types.contains(n.as_str()) => {
                        let _ = promoted;
                        if p.optional {
                            format!("Nullable<&{}>", map_fn(&p.ty))
                        } else {
                            format!("&{}", map_fn(&p.ty))
                        }
                    }
                    TypeRef::Optional(inner) => {
                        let inner_str_if_named = if let TypeRef::Named(n) = inner.as_ref() {
                            if !opaque_types.contains(n.as_str()) {
                                Some(n.clone())
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if let Some(inner_name) = inner_str_if_named {
                            format!("extendr_api::Nullable<&{}>", inner_name)
                        } else if p.optional || seen_optional {
                            format!("Option<{}>", map_fn(&p.ty))
                        } else {
                            map_fn(&p.ty)
                        }
                    }
                    _ => {
                        if p.optional || seen_optional {
                            format!("Option<{}>", map_fn(&p.ty))
                        } else {
                            map_fn(&p.ty)
                        }
                    }
                };
                format!("{}: {}", p.name, ty)
            })
            .collect::<Vec<_>>()
    } else {
        crate::codegen::shared::function_params_vec(&func.params, &map_fn)
    };
    let reference_prelude = if cfg.named_non_opaque_params_by_ref {
        crate::codegen::generators::reference_params::take_by_reference(
            &mut param_strings,
            &func.params,
            opaque_types,
            func.is_async,
        )
    } else {
        String::new()
    };
    for &idx in &pyref_idxs {
        let p = &func.params[idx];
        param_strings[idx] = format!("{}: pyo3::PyRef<'_, {}>", p.name, map_fn(&p.ty));
    }
    let params = param_strings.join(", ");

    // A `&mut T` DTO parameter on a unit-returning function cannot write back through the
    // mutated intermediate (the host DTO is by-value/frozen), so the binding must return the
    // updated value instead. Scoped to owned-param backends (pyo3/napi), sync and async alike:
    // the async `Pyo3FutureIntoPy` branch below special-cases the write-back body directly rather
    // than routing through `gen_async_body`'s unit-return handling, whose hardcoded `Ok(())` tail
    // would no longer match this declared return type. `named_non_opaque_params_by_ref` backends
    // (extendr) pass params by reference under a different, untouched code path. See
    // `mut_writeback` for the policy; `reject_unsupported_writeback` is called by each backend's
    // `generate_bindings` before this function runs, so any shape this module cannot express has
    // already been rejected. ~keep
    let writeback_param = if !cfg.named_non_opaque_params_by_ref {
        mut_writeback::writeback_param(&func.params, &func.return_type, opaque_types)
    } else {
        None
    };
    let writeback_var = writeback_param.map(|p| format!("{}_core", p.name));

    let return_type = match writeback_param {
        Some(p) => mapper.map_type(&p.ty),
        None => mapper.map_type(&func.return_type),
    };
    let ret = mapper.wrap_return(&return_type, func.error_type.is_some());

    let effective_params: std::borrow::Cow<[crate::core::ir::ParamDef]> = std::borrow::Cow::Borrowed(&func.params);
    let use_let_bindings = has_named_params(&effective_params, opaque_types);
    let call_args = if use_let_bindings {
        gen_call_args_with_let_bindings_mutex_json_str(
            &effective_params,
            opaque_types,
            mutex_types,
            cfg.cast_uints_to_i32,
            cfg.cast_large_ints_to_f64,
        )
    } else if cfg.cast_uints_to_i32 || cfg.cast_large_ints_to_f64 {
        gen_call_args_cfg(
            &effective_params,
            opaque_types,
            cfg.cast_uints_to_i32,
            cfg.cast_large_ints_to_f64,
        )
    } else {
        gen_call_args(&effective_params, opaque_types)
    };
    let call_args = if use_let_bindings && cfg.named_non_opaque_params_by_ref {
        crate::codegen::str_slices::lend_optional_bindings(call_args, &effective_params, opaque_types)
    } else {
        call_args
    };
    let core_import = cfg.core_import;
    let mut let_bindings = if use_let_bindings {
        if cfg.named_non_opaque_params_by_ref {
            gen_named_let_bindings_by_ref(
                &func.params,
                opaque_types,
                &ahash::AHashSet::new(),
                core_import,
                cfg.type_paths,
            )
        } else {
            gen_named_let_bindings(
                &func.params,
                opaque_types,
                &ahash::AHashSet::new(),
                core_import,
                cfg.type_paths,
            )
        }
    } else {
        String::new()
    };
    // `PyRef` cannot cross into the `pyo3_async_runtimes` future (it is not `Send`), and the
    // borrowed core conversion must run while the GIL is held, so build the owned core value in
    // the function body and move only that into the future/detached closure.
    let mut pyref_bindings = String::new();
    for &idx in &pyref_idxs {
        let p = &func.params[idx];
        let TypeRef::Named(name) = &p.ty else { continue };
        let core_path = named_core_path_for(name, core_import, cfg);
        let owned_line = format!("let {}_core: {core_path} = {}.into();", p.name, p.name);
        let borrowed_line = format!("let {}_core: {core_path} = (&*{}).into();", p.name, p.name);
        let_bindings = let_bindings.replace(&owned_line, "");
        pyref_bindings.push_str(&borrowed_line);
        pyref_bindings.push_str("\n    ");
    }
    // A `bytes` parameter whose core signature takes ownership still needs a `Vec<u8>`; shadow
    // the borrowed wrapper with the owned value once, so the shared call-argument builder keeps
    // passing the parameter name unchanged. Borrowed core signatures need nothing: `AlefPyBytes`
    // derefs to `[u8]`.
    let mut bytes_bindings = String::new();
    if cfg.bytes_type_override.is_some() {
        for (idx, p) in func.params.iter().enumerate() {
            if !matches!(p.ty, TypeRef::Bytes) || p.is_ref {
                continue;
            }
            let promoted = crate::codegen::shared::is_promoted_optional(&func.params, idx);
            let line = if p.optional || promoted {
                format!("let {}: Option<Vec<u8>> = {}.map(Into::into);", p.name, p.name)
            } else {
                format!("let {}: Vec<u8> = {}.into();", p.name, p.name)
            };
            bytes_bindings.push_str(&line);
            bytes_bindings.push_str("\n    ");
        }
    }

    let core_fn_path = {
        let path = func.rust_path.replace('-', "_");
        if path.starts_with(core_import) {
            path
        } else {
            format!("{core_import}::{}", func.name)
        }
    };

    let pyo3_sync = !func.is_async && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy;
    let detach_core_call = |core_call: &str| -> String {
        if pyo3_sync {
            // clippy::redundant_closure. Pass the function path directly in that case; the
            if let Some(path) = core_call.strip_suffix("()") {
                format!("py.detach({path})")
            } else {
                format!("py.detach(|| {core_call})")
            }
        } else {
            core_call.to_string()
        }
    };

    let serde_err_conv = resolve_err_conv(cfg, func.error_type.as_deref());

    let body = if !can_delegate {
        if let Some(adapter_body) = adapter_bodies.get(&func.name) {
            adapter_body.clone()
        } else if takes_serde_path(func, opaque_types, cfg.has_serde) {
            let is_async_pyo3 = func.is_async && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy;
            let serde_indent = if is_async_pyo3 { "        " } else { "    " };
            // Argument (de)serialization errors are not the core error type. ~keep
            let serde_bindings = gen_serde_let_bindings(
                &func.params,
                opaque_types,
                core_import,
                &resolve_err_conv(cfg, None),
                serde_indent,
            );
            let core_call = detach_core_call(&crate::codegen::handle_locks::locked_call(
                format!("{core_fn_path}({call_args})"),
                &func.params,
                mutex_types,
                None,
            ));

            let returns_ref = func.returns_ref;
            let wrap_return = |expr: &str| -> String {
                let unwrapped = apply_return_newtype_unwrap(expr, &func.return_newtype_wrapper);
                let expr = unwrapped.as_str();
                let expr = &*super::binding_helpers::copy_lent_numbers(expr, &func.return_type, returns_ref);
                if let Some(cast) = cast_return_expr(
                    &func.return_type,
                    expr,
                    cfg.cast_large_ints_to_f64,
                    cfg.cast_uints_to_i32,
                ) {
                    return cast;
                }
                if let Some(map) = map_return(
                    expr,
                    &func.return_type,
                    opaque_types,
                    returns_ref,
                    func.returns_cow,
                    mapper.json() == "String",
                ) {
                    return map;
                }
                match &func.return_type {
                    TypeRef::Vec(inner) => match inner.as_ref() {
                        TypeRef::Named(_) => {
                            format!("{expr}.into_iter().map(Into::into).collect()")
                        }
                        _ => expr.to_string(),
                    },
                    TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                        let mapped_name = mapper.named(name);
                        if returns_ref {
                            format!("{mapped_name} {{ inner: Arc::new({expr}.clone()) }}")
                        } else {
                            format!("{mapped_name} {{ inner: Arc::new({expr}) }}")
                        }
                    }
                    TypeRef::Named(_) => {
                        if returns_ref {
                            format!("{return_type}::from({expr}.clone())")
                        } else {
                            format!("{return_type}::from({expr})")
                        }
                    }
                    TypeRef::String | TypeRef::Bytes => expr.to_string(),
                    TypeRef::Path => format!("{expr}.to_string_lossy().to_string()"),
                    TypeRef::Json => format!("{expr}.to_string()"),
                    _ => expr.to_string(),
                }
            };

            if is_async_pyo3 {
                let is_unit = matches!(func.return_type, TypeRef::Unit);
                let wrapped = wrap_return("result");
                let core_await = format!("{core_call}.await\n            {serde_err_conv}?");
                let inner_body = if is_unit {
                    format!(
                        "{bytes_bindings}{serde_bindings}{core_await};\n            Ok({})",
                        super::binding_helpers::PYO3_ASYNC_UNIT
                    )
                } else {
                    if wrapped.contains(".into()") || wrapped.contains("::from(") || wrapped.contains("Into::into") {
                        format!(
                            "{bytes_bindings}{serde_bindings}let result = {core_await};\n            let wrapped_result: {return_type} = {wrapped};\n            Ok(wrapped_result)"
                        )
                    } else {
                        format!("{bytes_bindings}{serde_bindings}let result = {core_await};\n            Ok({wrapped})")
                    }
                };
                format!("pyo3_async_runtimes::tokio::future_into_py(py, async move {{\n{inner_body}\n        }})")
            } else if func.is_async {
                let is_unit = matches!(func.return_type, TypeRef::Unit);
                let wrapped = wrap_return("result");
                let async_body = gen_async_body(
                    &core_call,
                    cfg,
                    func.error_type.is_some(),
                    &wrapped,
                    false,
                    "",
                    is_unit,
                    Some(&return_type),
                    func.error_type.as_deref(),
                );
                format!("{serde_bindings}{async_body}")
            } else if matches!(func.return_type, TypeRef::Unit) {
                let await_kw = if func.is_async { ".await" } else { "" };
                let debug_marker = if func.is_async { "/*ASYNC_UNIT*/ " } else { "" };
                format!("{serde_bindings}{debug_marker}{core_call}{await_kw}{serde_err_conv}?;\n    Ok(())")
            } else {
                let wrapped = wrap_return("val");
                let await_kw = if func.is_async { ".await" } else { "" };
                if wrapped == "val" {
                    format!("{serde_bindings}{core_call}{await_kw}{serde_err_conv}")
                } else if wrapped == "val.into()" {
                    format!("{serde_bindings}{core_call}{await_kw}.map(Into::into){serde_err_conv}")
                } else if let Some(type_path) = wrapped.strip_suffix("::from(val)") {
                    format!("{serde_bindings}{core_call}{await_kw}.map({type_path}::from){serde_err_conv}")
                } else {
                    format!("{serde_bindings}{core_call}{await_kw}.map(|val| {wrapped}){serde_err_conv}")
                }
            }
        } else if func.is_async && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy {
            let suppress = if func.params.is_empty() {
                String::new()
            } else {
                let names: Vec<&str> = func.params.iter().map(|p| p.name.as_str()).collect();
                format!("let _ = ({});\n        ", names.join(", "))
            };
            format!(
                "{suppress}Err(pyo3::exceptions::PyNotImplementedError::new_err(\"not implemented: {}\"))",
                func.name
            )
        } else {
            gen_unimplemented_body(
                &func.return_type,
                &func.name,
                func.error_type.is_some(),
                cfg,
                &func.params,
                opaque_types,
            )
        }
    } else if func.is_async {
        let core_call = format!("{core_fn_path}({call_args})");
        let core_call = match crate::codegen::handle_locks::locked_await(&core_call, &func.params, mutex_types, None) {
            Some(locked) if cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy => {
                format!("alef_hold_across_await(move || async move {{ {locked} }})")
            }
            Some(locked) => format!("async move {{ {locked} }}"),
            None => core_call,
        };
        let result_expr = apply_return_newtype_unwrap("result", &func.return_newtype_wrapper);
        let return_wrap = match &func.return_type {
            TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                let mapped_n = mapper.named(n);
                let wrap = arc_wrap_expr(&result_expr, n, mutex_types);
                format!("{mapped_n} {{ inner: {wrap} }}")
            }
            TypeRef::Named(_) => {
                format!("{return_type}::from({result_expr})")
            }
            TypeRef::Vec(inner) => match inner.as_ref() {
                TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                    let mapped_n = mapper.named(n);
                    let wrap = arc_wrap_expr("v", n, mutex_types);
                    format!("{result_expr}.into_iter().map(|v| {mapped_n} {{ inner: {wrap} }}).collect::<Vec<_>>()")
                }
                TypeRef::Named(_) => {
                    let inner_mapped = mapper.map_type(inner);
                    format!("{result_expr}.into_iter().map({inner_mapped}::from).collect::<Vec<_>>()")
                }
                _ => result_expr.clone(),
            },
            TypeRef::Unit => result_expr.clone(),
            _ => {
                let cast = cast_return_expr(
                    &func.return_type,
                    &result_expr,
                    cfg.cast_large_ints_to_f64,
                    cfg.cast_uints_to_i32,
                );
                cast.unwrap_or_else(|| {
                    super::binding_helpers::wrap_return(
                        &result_expr,
                        &func.return_type,
                        "",
                        opaque_types,
                        false,
                        func.returns_ref,
                        func.returns_cow,
                    )
                })
            }
        };

        if cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy
            && (!let_bindings.is_empty() || !bytes_bindings.is_empty())
        {
            if let Some(var) = &writeback_var {
                // Async `&mut` DTO write-back: the awaited core call resolves to `()` (or
                // `Result<(), E>` on success), which the ordinary unit-return handling below
                // would fold into a hardcoded `Ok(())` -- no longer valid once the declared
                // return type is the mutated DTO. Resolve to the mutated intermediate instead,
                // mirroring the sync write-back branch further down with an `.await` ahead of
                // the discard. ~keep
                let inner_body = if func.error_type.is_some() {
                    format!(
                        "{bytes_bindings}{let_bindings}{core_call}.await\n            \
                         {serde_err_conv}?;\n            \
                         Ok({var}.into())"
                    )
                } else {
                    format!("{bytes_bindings}{let_bindings}{core_call}.await;\n            Ok({var}.into())")
                };
                format!(
                    "{pyref_bindings}pyo3_async_runtimes::tokio::future_into_py(py, async move {{\n{inner_body}\n        }})"
                )
            } else {
                let is_unit = matches!(func.return_type, TypeRef::Unit);
                let awaited = if func.error_type.is_some() {
                    format!("{core_call}.await\n            {serde_err_conv}?")
                } else {
                    format!("{core_call}.await")
                };
                let result_handling = if is_unit {
                    format!("{awaited};")
                } else {
                    format!("let result = {awaited};")
                };
                let (ok_expr, extra_binding) = if is_unit {
                    (super::binding_helpers::PYO3_ASYNC_UNIT.to_string(), String::new())
                } else if return_wrap.contains(".into()") || return_wrap.contains("::from(") {
                    let wrapped_var = "wrapped_result";
                    let binding = if let Some(ret_type) = Some(&return_type) {
                        format!("let {wrapped_var}: {ret_type} = {return_wrap};\n            ")
                    } else {
                        format!("let {wrapped_var} = {return_wrap};\n            ")
                    };
                    (wrapped_var.to_string(), binding)
                } else {
                    (return_wrap.to_string(), String::new())
                };
                let inner_body = format!(
                    "{bytes_bindings}{let_bindings}{result_handling}\n            {extra_binding}Ok({ok_expr})"
                );
                format!(
                    "{pyref_bindings}pyo3_async_runtimes::tokio::future_into_py(py, async move {{\n{inner_body}\n        }})"
                )
            }
        } else {
            let inner_bindings = format!("{bytes_bindings}{let_bindings}");
            let async_body = gen_async_body(
                &core_call,
                cfg,
                func.error_type.is_some(),
                &return_wrap,
                false,
                &inner_bindings,
                matches!(func.return_type, TypeRef::Unit),
                Some(&return_type),
                func.error_type.as_deref(),
            );
            format!("{pyref_bindings}{async_body}")
        }
    } else {
        let core_call = detach_core_call(&crate::codegen::handle_locks::locked_call(
            format!("{core_fn_path}({call_args})"),
            &func.params,
            mutex_types,
            None,
        ));

        let cast_value = |expr: &str| -> String {
            cast_return_expr(
                &func.return_type,
                expr,
                cfg.cast_large_ints_to_f64,
                cfg.cast_uints_to_i32,
            )
            .unwrap_or_else(|| expr.to_string())
        };

        let returns_ref = func.returns_ref;
        let wrap_return = |expr: &str| -> String {
            let unwrapped = apply_return_newtype_unwrap(expr, &func.return_newtype_wrapper);
            let expr = unwrapped.as_str();
            let expr = &*super::binding_helpers::copy_lent_numbers(expr, &func.return_type, returns_ref);
            if let Some(map) = map_return(
                expr,
                &func.return_type,
                opaque_types,
                returns_ref,
                func.returns_cow,
                mapper.json() == "String",
            ) {
                return map;
            }
            match &func.return_type {
                TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                    let mapped_name = mapper.named(name);
                    if expr_is_already_arc(expr) {
                        format!("{mapped_name} {{ inner: {expr} }}")
                    } else if returns_ref {
                        let wrap = arc_wrap_expr(&format!("{expr}.clone()"), name, mutex_types);
                        format!("{mapped_name} {{ inner: {wrap} }}")
                    } else {
                        let wrap = arc_wrap_expr(expr, name, mutex_types);
                        format!("{mapped_name} {{ inner: {wrap} }}")
                    }
                }
                TypeRef::Named(_name) => {
                    if returns_ref {
                        format!("{expr}.clone().into()")
                    } else {
                        format!("{expr}.into()")
                    }
                }
                TypeRef::String | TypeRef::Bytes => {
                    if returns_ref {
                        format!("{expr}.into()")
                    } else {
                        expr.to_string()
                    }
                }
                TypeRef::Path => format!("{expr}.to_string_lossy().to_string()"),
                TypeRef::Json => format!("{expr}.to_string()"),
                TypeRef::Optional(inner) => match inner.as_ref() {
                    TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                        let mapped_name = mapper.named(name);
                        if returns_ref {
                            let wrap = arc_wrap_expr("v.clone()", name, mutex_types);
                            format!("{expr}.map(|v| {mapped_name} {{ inner: {wrap} }})")
                        } else {
                            let wrap = arc_wrap_expr("v", name, mutex_types);
                            format!("{expr}.map(|v| {mapped_name} {{ inner: {wrap} }})")
                        }
                    }
                    TypeRef::Named(_) => {
                        if returns_ref {
                            format!("{expr}.map(|v| v.clone().into())")
                        } else {
                            format!("{expr}.map(Into::into)")
                        }
                    }
                    TypeRef::Path => {
                        format!("{expr}.map(|v| v.to_string_lossy().to_string())")
                    }
                    TypeRef::String | TypeRef::Bytes => {
                        if returns_ref {
                            format!("{expr}.map(Into::into)")
                        } else {
                            expr.to_string()
                        }
                    }
                    TypeRef::Vec(vi) => match vi.as_ref() {
                        TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                            let mapped_name = mapper.named(name);
                            let wrap = arc_wrap_expr("x", name, mutex_types);
                            format!(
                                "{expr}.map(|v| v.into_iter().map(|x| {mapped_name} {{ inner: {wrap} }}).collect())"
                            )
                        }
                        TypeRef::Named(_) => {
                            format!("{expr}.map(|v| v.into_iter().map(Into::into).collect())")
                        }
                        _ => expr.to_string(),
                    },
                    _ => expr.to_string(),
                },
                TypeRef::Vec(inner) => match inner.as_ref() {
                    TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                        let mapped_name = mapper.named(name);
                        if returns_ref {
                            let wrap = arc_wrap_expr("v.clone()", name, mutex_types);
                            format!("{expr}.into_iter().map(|v| {mapped_name} {{ inner: {wrap} }}).collect()")
                        } else {
                            let wrap = arc_wrap_expr("v", name, mutex_types);
                            format!("{expr}.into_iter().map(|v| {mapped_name} {{ inner: {wrap} }}).collect()")
                        }
                    }
                    TypeRef::Named(_) => {
                        if returns_ref {
                            // to avoid clippy::into_iter_on_ref under -D warnings.
                            format!("{expr}.iter().map(|v| v.clone().into()).collect()")
                        } else {
                            format!("{expr}.into_iter().map(Into::into).collect()")
                        }
                    }
                    TypeRef::Path => {
                        format!("{expr}.into_iter().map(|v| v.to_string_lossy().to_string()).collect()")
                    }
                    TypeRef::String => {
                        if returns_ref {
                            format!("{expr}.iter().map(|s| s.to_string()).collect()")
                        } else {
                            expr.to_string()
                        }
                    }
                    TypeRef::Bytes => {
                        if returns_ref {
                            format!("{expr}.iter().map(|b| b.to_vec()).collect()")
                        } else {
                            expr.to_string()
                        }
                    }
                    _ => expr.to_string(),
                },
                _ => expr.to_string(),
            }
        };

        let err_conv = func
            .error_type
            .is_some()
            .then(|| resolve_err_conv(cfg, func.error_type.as_deref()));

        if let Some(var) = &writeback_var {
            // The core call mutates `{var}` and returns `()`; the binding hands back the
            // mutated intermediate instead of the (discarded) unit value. ~keep
            match err_conv {
                Some(conv) => format!("{core_call}.map(|_| {var}.into()){conv}"),
                None => format!("{core_call};\n    {var}.into()"),
            }
        } else if let Some(err_conv) = err_conv {
            let wrapped = wrap_return("val");
            let cast_val = cast_value("val");
            if wrapped == "val" {
                if cast_val == "val" {
                    format!("{core_call}{err_conv}")
                } else {
                    format!("{core_call}.map(|val| {cast_val}){err_conv}")
                }
            } else if wrapped == "val.into()" {
                format!("{core_call}.map(Into::into){err_conv}")
            } else if let Some(type_path) = wrapped.strip_suffix("::from(val)") {
                format!("{core_call}.map({type_path}::from){err_conv}")
            } else {
                format!("{core_call}.map(|val| {wrapped}){err_conv}")
            }
        } else {
            let cast = cast_value(&core_call);
            wrap_return(&cast)
        }
    };

    let body = if !let_bindings.is_empty() && !func.is_async {
        if can_delegate {
            format!("{let_bindings}{body}")
        } else {
            body
        }
    } else {
        body
    };
    // Sync wrappers run the borrowed `PyRef` conversion, then any owned-bytes shadow, before the
    // core call. Async wrappers put these inside/around the future where they belong.
    let body = if func.is_async {
        body
    } else {
        format!("{pyref_bindings}{bytes_bindings}{body}")
    };
    let body = format!("{reference_prelude}{body}");

    // must NOT be `async fn` because extendr's `#[extendr]` cannot return a Future.
    let async_kw = if func.is_async && !matches!(cfg.async_pattern, AsyncPattern::TokioBlockOn | AsyncPattern::RBlockOn)
    {
        "async "
    } else {
        ""
    };
    let func_needs_py = func.is_async && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy;

    let ret = if func_needs_py {
        "PyResult<Bound<'py, PyAny>>".to_string()
    } else {
        ret
    };
    let func_lifetime = if func_needs_py { "<'py>" } else { "" };

    // PyO3 supplies this argument automatically; it is excluded from `#[pyo3(signature = (...))]`.
    let sync_py_prefix = if pyo3_sync { "py: Python<'_>, " } else { "" };

    let (func_sig, _params_formatted) = if params.len() > 100 {
        let wrapped_params = param_strings.join(",\n    ");

        if func_needs_py {
            (
                format!(
                    "pub fn {}{func_lifetime}(py: Python<'py>,\n    {}\n) -> {ret}",
                    func.name,
                    wrapped_params,
                    ret = ret
                ),
                "",
            )
        } else {
            (
                format!(
                    "pub {async_kw}fn {}(\n    {sync_py_prefix}{}\n) -> {ret}",
                    func.name,
                    wrapped_params,
                    ret = ret
                ),
                "",
            )
        }
    } else if func_needs_py {
        (
            format!(
                "pub fn {}{func_lifetime}(py: Python<'py>, {params}) -> {ret}",
                func.name
            ),
            "",
        )
    } else {
        (
            format!("pub {async_kw}fn {}({sync_py_prefix}{params}) -> {ret}", func.name),
            "",
        )
    };

    let total_params = func.params.len() + if func_needs_py || pyo3_sync { 1 } else { 0 };
    let sig_defaults = if cfg.needs_signature {
        function_sig_defaults(&func.params)
    } else {
        String::new()
    };
    let attr_inner = cfg
        .function_attr
        .trim_start_matches('#')
        .trim_start_matches('[')
        .trim_end_matches(']');

    crate::codegen::template_env::render(
        "generators/functions/function_definition.jinja",
        crate::alef_context! {
            has_too_many_arguments => total_params > 7,
            has_missing_errors_doc => func.error_type.is_some(),
            attr_inner => attr_inner,
            needs_signature => cfg.needs_signature,
            signature_prefix => cfg.signature_prefix,
            sig_defaults => sig_defaults,
            signature_suffix => cfg.signature_suffix,
            func_sig => func_sig,
            body => body,
        },
    )
}

/// Collect all unique trait import paths from types' methods.
///
/// Returns a deduplicated, sorted list of trait paths (e.g. `["sample_llm::LlmClient"]`)
/// that need to be imported in generated binding code so that trait methods can be called.
/// Both opaque and non-opaque types are scanned because non-opaque wrapper types also
/// delegate trait method calls to their inner core type.
pub fn collect_trait_imports(api: &ApiSurface) -> Vec<String> {
    let mut traits: AHashSet<String> = AHashSet::new();
    for typ in api.types.iter().filter(|typ| !typ.is_trait) {
        for method in &typ.methods {
            if let Some(ref trait_path) = method.trait_source {
                traits.insert(trait_path.clone());
            }
        }
    }

    let mut by_name: AHashMap<String, String> = AHashMap::new();
    for path in traits {
        let name = path.split("::").last().unwrap_or(&path).to_string();
        let entry = by_name.entry(name).or_insert_with(|| path.clone());
        // Two distinct trait paths sharing a final segment and of equal length would otherwise
        // resolve to whichever came first out of `traits` -- an `AHashSet` whose iteration order
        // is randomly seeded per process. The trailing `sorted.sort()` below orders the *output
        // list* but cannot repair a choice already made here, so break the tie explicitly
        // (shortest path wins as before; equal-length ties resolve to the lexicographically
        // smaller path) rather than leaving it to iteration order. ~keep
        if path.len() < entry.len() || (path.len() == entry.len() && path < *entry) {
            *entry = path;
        }
    }

    let mut sorted: Vec<String> = by_name.into_values().collect();
    sorted.sort();
    sorted
}

/// Check if any type has methods from trait impls whose trait_source could not be resolved.
///
/// When true, the binding crate should add a glob import of the core crate (e.g.
/// `use sample_core::*`) to bring all publicly exported traits into scope.
/// This handles traits defined in private submodules that are re-exported.
pub fn has_unresolved_trait_methods(api: &ApiSurface) -> bool {
    let mut method_counts: AHashMap<&str, (usize, usize)> = AHashMap::new();
    for typ in api.types.iter().filter(|typ| !typ.is_trait) {
        if typ.is_trait {
            continue;
        }
        for method in &typ.methods {
            let entry = method_counts.entry(&method.name).or_insert((0, 0));
            entry.0 += 1;
            if method.trait_source.is_some() {
                entry.1 += 1;
            }
        }
    }
    method_counts
        .values()
        .any(|&(total, with_source)| total >= 3 && with_source == 0)
}

/// Collect explicit type and enum names from the API surface for named imports.
///
/// Returns a sorted, deduplicated list of type and enum names that should be
/// imported from the core crate. This replaces glob imports (`use core::*`)
/// which can cause name conflicts with local binding definitions (e.g. a
/// `convert` function or `Result` type alias from the core crate shadowing
/// the binding's own `convert` wrapper or `std::result::Result`).
///
/// Only struct/enum names are included — functions and type aliases are
/// intentionally excluded because they are the source of conflicts.
pub fn collect_explicit_core_imports(api: &ApiSurface) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    for typ in api.types.iter().filter(|typ| !typ.is_trait) {
        names.insert(typ.name.clone());
    }
    for e in &api.enums {
        names.insert(e.name.clone());
    }
    names.into_iter().collect()
}

#[cfg(test)]
mod tests;
