// TODO(xberg-io/alef#338): 4 cyclomatic-complexity and 9 size/complexity findings
// in this file, currently excluded via the quality-debt baseline in poly.toml. Splitting
// these needs compiler-in-the-loop verification, not a mechanical pass. Delete this
// note and the file's baseline entry together once it goes green. Help wanted.
use crate::backends::ffi::type_map::{c_return_type_with_paths, is_passthrough_return, is_void_return};
use crate::codegen::c_consumer;
use crate::codegen::conversions::core_type_path;
use crate::codegen::generators::core_bytes_from_owned;
use crate::core::ir::{CoreWrapper, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

use super::super::helpers::{
    ffi_null_return_value, gen_ffi_unimplemented_body, gen_owned_value_to_c, null_return_value,
};
use super::params::{ParamConversionContext, gen_param_conversion_with_enums, param_has_explicit_newtype};
use super::return_handling::{
    gen_owned_c_char_to_c_with_len, return_type_needs_non_serde_named, returns_bytes_out_params, returns_c_char,
};
use super::signatures::{internal_class_component, is_owned_default_constructor};
use super::support::{ffi_doxygen_block, method_sanitized_recoverable, sanitized_recoverable};

pub(super) fn named_handle_type(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn named_type_path(type_name: &str, core_import: &str, path_map: &AHashMap<String, String>) -> String {
    path_map
        .get(type_name)
        .filter(|path| !path.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("{core_import}::{type_name}"))
}

/// One `Option<HandleRequest>` array element for each handle parameter.
pub(in crate::backends::ffi::gen_bindings) fn handle_requests(
    params: &[ParamDef],
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
) -> Vec<String> {
    params
        .iter()
        .filter_map(|parameter| {
            let type_name = named_handle_type(&parameter.ty).filter(|name| !enum_names.contains(*name))?;
            let request = format!(
                "HandleRequest {{ handle: {}, expected_type: std::any::TypeId::of::<{}>() }}",
                parameter.name,
                named_type_path(type_name, core_import, path_map)
            );
            Some(if parameter.optional {
                format!("if {} != 0 {{ Some({request}) }} else {{ None }}", parameter.name)
            } else {
                format!("Some({request})")
            })
        })
        .collect()
}

/// Whether a `&self` receiver is copied out under its lock, so the call runs without it. A
/// `Clone` receiver is cloned; a lifetime type is already deserialized from its snapshot. ~keep
pub(super) fn releases_receiver(typ: &TypeDef, receiver: Option<&ReceiverKind>) -> bool {
    matches!(receiver.unwrap_or(&ReceiverKind::Ref), ReceiverKind::Ref)
        && (typ.has_lifetime_params || typ.is_clone || typ.is_copy)
}

/// Whether a handle parameter is copied out under its lock: a shared reference to a `Clone` type,
/// or a by-value parameter, which is always cloned. A `&mut` parameter keeps its lock.
pub(super) fn releases_handle(param: &ParamDef, clone_types: &AHashSet<String>) -> bool {
    !param.is_mut && (!param.is_ref || named_handle_type(&param.ty).is_some_and(|name| clone_types.contains(name)))
}

/// The handle parameters whose locks can be released before the call.
pub(in crate::backends::ffi::gen_bindings) fn released_params<'a>(
    params: &'a [ParamDef],
    enum_names: &'a AHashSet<String>,
    clone_types: &'a AHashSet<String>,
) -> impl Iterator<Item = &'a str> {
    params
        .iter()
        .filter(|param| named_handle_type(&param.ty).is_some_and(|name| !enum_names.contains(name)))
        .filter(|param| releases_handle(param, clone_types))
        .map(|param| param.name.as_str())
}

/// Unlock `released` handles once their values are copied out, so a second call on the same
/// handle does not wait for this one.
pub(in crate::backends::ffi::gen_bindings) fn render_handle_release(out: &mut String, released: &[&str]) {
    if released.is_empty() {
        return;
    }
    let keep = released
        .iter()
        .map(|name| format!("*__alef_handle != {name}"))
        .collect::<Vec<_>>()
        .join(" && ");
    out.push_str(&format!("    __alef_guards.retain(|(__alef_handle, _)| {keep});\n"));
}

pub(in crate::backends::ffi::gen_bindings) fn gen_streaming_method_wrapper(
    typ: &TypeDef,
    method: &MethodDef,
    prefix: &str,
    core_import: &str,
    body: &str,
) -> String {
    let fn_name = c_consumer::method_symbol(prefix, &typ.name, &method.name);
    let qualified = core_type_path(typ, core_import);
    let callback_type = format!("{}StreamCallback", internal_class_component(prefix));

    let doc_comment = ffi_doxygen_block(&method.doc);

    let body_indented = format!(" {}", body.replace('\n', "\n "));

    crate::backends::ffi::template_env::render(
        "streaming_method_wrapper.jinja",
        crate::alef_context! {
            doc_comment => doc_comment.trim_end(),
            fn_name => fn_name,
            qualified => qualified,
            release_client => releases_receiver(typ, None) && !typ.has_lifetime_params,
            callback_type => callback_type,
            body_indented => body_indented,
            // The streaming wrapper is an FFI export like any other and needs the same gate
            // `gen_method_wrapper` carries: the owning type's cfg AND the method's own (which
            // already includes its `impl` block's). Emitting it unguarded exports a symbol whose
            // body calls a core method the active feature set never compiled. ~keep
            source_cfg => method.cfg_within(typ.cfg.as_deref()).unwrap_or_default(),
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub(in crate::backends::ffi::gen_bindings) fn gen_method_wrapper(
    typ: &TypeDef,
    method: &MethodDef,
    prefix: &str,
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
    serde_names: &AHashSet<String>,
    clone_types: &AHashSet<String>,
) -> String {
    gen_method_wrapper_impl(
        typ,
        method,
        prefix,
        core_import,
        path_map,
        enum_names,
        serde_names,
        clone_types,
        false,
    )
}

/// The `{symbol}_cancellable` sibling of an async method's export: identical, plus a trailing
/// cancel-token handle that aborts the blocking call. `None` for a method that does not block on
/// a future, which has nothing to cancel.
#[allow(clippy::too_many_arguments)]
pub(in crate::backends::ffi::gen_bindings) fn gen_cancellable_method_wrapper(
    typ: &TypeDef,
    method: &MethodDef,
    prefix: &str,
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
    serde_names: &AHashSet<String>,
    clone_types: &AHashSet<String>,
) -> Option<String> {
    method.is_async.then(|| {
        gen_method_wrapper_impl(
            typ,
            method,
            prefix,
            core_import,
            path_map,
            enum_names,
            serde_names,
            clone_types,
            true,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn gen_method_wrapper_impl(
    typ: &TypeDef,
    method: &MethodDef,
    prefix: &str,
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
    serde_names: &AHashSet<String>,
    clone_types: &AHashSet<String>,
    cancellable: bool,
) -> String {
    let returns_ref = method.returns_ref && !is_owned_default_constructor(method, typ);
    let type_name = &typ.name;
    let method_name = &method.name;
    let base_fn_name = c_consumer::method_symbol(prefix, &typ.name, &method.name);
    let fn_name = if cancellable {
        c_consumer::cancellable_symbol(&base_fn_name)
    } else {
        base_fn_name.clone()
    };

    let doc_comment = ffi_doxygen_block(&if cancellable {
        cancellable_doc(&method.doc, &base_fn_name, prefix, &method.params)
    } else {
        method.doc.clone()
    });

    let has_error = method.error_type.is_some();

    let is_bytes_result = returns_bytes_out_params(&method.return_type);
    let is_optional_bytes_result = is_bytes_result && matches!(method.return_type, TypeRef::Optional(_));

    let ffi_param_count = (if method.is_static { 0 } else { 1 })
        + method.params.len()
        + method.params.iter().filter(|p| matches!(p.ty, TypeRef::Bytes)).count()
        + if is_bytes_result { 3 } else { 0 }
        + usize::from(cancellable);
    let allow_clippy = if ffi_param_count > 7 {
        Some("clippy::too_many_arguments".to_string())
    } else {
        None
    };

    let qualified = core_type_path(typ, core_import);
    let qualified_with_lifetime = if typ.has_lifetime_params {
        format!("{qualified}<'static>")
    } else {
        qualified.clone()
    };
    let handle_qualified = if typ.has_lifetime_params {
        format!("SerializedHandle<{qualified_with_lifetime}>")
    } else {
        qualified.clone()
    };

    let mut ret_type = if is_bytes_result {
        "i32".to_string()
    } else if has_error && is_void_return(&method.return_type) {
        "i32".to_string()
    } else if has_error {
        match &method.return_type {
            TypeRef::Primitive(_) => c_return_type_with_paths(&method.return_type, core_import, path_map).into_owned(),
            _ => c_return_type_with_paths(&method.return_type, core_import, path_map).into_owned(),
        }
    } else {
        c_return_type_with_paths(&method.return_type, core_import, path_map).into_owned()
    };

    if ret_type.contains("Self") {
        ret_type = ret_type.replace("Self", &qualified);
    }

    if typ.has_lifetime_params
        && let TypeRef::Named(n) = &method.return_type
        && n == type_name
    {
        let bare = format!("*mut {qualified}");
        if ret_type == bare {
            ret_type = format!("*mut {qualified}<'static>");
        }
    }

    let return_needs_non_serde_named_method = return_type_needs_non_serde_named(&method.return_type, serde_names);
    let will_be_unimplemented =
        (method.sanitized && !method_sanitized_recoverable(method)) || return_needs_non_serde_named_method;

    // `AssertUnwindSafe(|| { Type::method() })` trips `clippy::redundant_closure` when the
    // closure body reduces to nothing but that bare zero-arg call: a static method with no
    // parameters, no result conversion, and nothing else emitted into the closure body. Pass
    // the callee path directly instead of opening a closure; `method_wrapper_header.jinja`
    // switches on `inline_callee` and the call-emission block below is skipped entirely when
    // this holds, since the header already embeds the call. ~keep
    let can_inline_trivially = method.is_static
        && !method.is_async
        && !cancellable
        && method.params.is_empty()
        && !will_be_unimplemented
        && !is_bytes_result
        && !has_error
        && !returns_ref
        && !method.returns_cow
        && method.return_newtype_wrapper.is_none()
        && (is_passthrough_return(&method.return_type) || is_void_return(&method.return_type));
    let inline_callee = can_inline_trivially.then(|| format!("{qualified}::{method_name}"));

    let mut params = Vec::new();
    if !method.is_static {
        let receiver_ty = match method.receiver.as_ref().unwrap_or(&ReceiverKind::Ref) {
            ReceiverKind::Ref | ReceiverKind::RefMut | ReceiverKind::Owned => "AlefHandle".to_string(),
        };
        let param_name = if will_be_unimplemented { "_this" } else { "this" };
        params.push(format!("    {param_name}: {receiver_ty}"));
    }
    for p in &method.params {
        let param_name = if will_be_unimplemented {
            format!("_{}", p.name)
        } else {
            p.name.clone()
        };
        params.push(format!(
            "    {}: {}",
            param_name,
            crate::backends::ffi::type_map::c_param_type_with_paths_and_enums(
                &p.ty,
                core_import,
                path_map,
                enum_names,
                p.is_mut,
            )
        ));
        if matches!(p.ty, TypeRef::Bytes) {
            let len_param_name = if will_be_unimplemented {
                format!("_{}_len", p.name)
            } else {
                format!("{}_len", p.name)
            };
            params.push(format!("    {}: usize", len_param_name));
        }
    }
    if is_bytes_result {
        let pfx = if will_be_unimplemented { "_" } else { "" };
        params.push(format!("    {pfx}out_ptr: *mut *mut u8"));
        params.push(format!("    {pfx}out_len: *mut usize"));
        params.push(format!("    {pfx}out_cap: *mut usize"));
    }
    if cancellable {
        let pfx = if will_be_unimplemented { "_" } else { "" };
        let token = crate::backends::ffi::cancel_token_param(&method.params);
        params.push(format!("    {pfx}{token}: AlefHandle"));
    }

    let return_type = if is_void_return(&method.return_type) && !has_error {
        None
    } else {
        Some(ret_type.clone())
    };

    let header = crate::backends::ffi::template_env::render(
        "method_wrapper_header.jinja",
        crate::alef_context! {
            doc_comment => doc_comment.trim_end(),
            allow_clippy => allow_clippy,
            fn_name => fn_name.clone(),
            params => params,
            return_type => return_type,
            // The export exists only where both gates hold: the owning type's and the method's
            // own (which already carries its `impl` block's, AND-combined at extraction). Every
            // language backend that binds this symbol drops the method under the same predicate
            // via `ApiSurface::with_cfg_filtered_deep`, so the two sides agree. ~keep
            source_cfg => method.cfg_within(typ.cfg.as_deref()).unwrap_or_default(),
            inline_callee => inline_callee.clone(),
        },
    );

    let mut out = header;

    if will_be_unimplemented {
        out.push_str(&gen_ffi_unimplemented_body(
            if is_bytes_result {
                &TypeRef::Unit
            } else {
                &method.return_type
            },
            &format!("{type_name}::{method_name}"),
            has_error || is_bytes_result,
        ));
        out.push_str(&gen_function_wrapper_footer(
            &return_type,
            &method.return_type,
            has_error || is_bytes_result,
            false,
        ));
        return out;
    }

    if is_bytes_result {
        out.push_str(&crate::backends::ffi::template_env::render(
            "bytes_result_null_check.jinja",
            crate::alef_context! {},
        ));
    }

    let fail_ret = if is_bytes_result || (has_error && is_void_return(&method.return_type)) {
        "return -1;".to_string()
    } else if is_void_return(&method.return_type) {
        "return;".to_string()
    } else {
        format!("return {};", null_return_value(&method.return_type))
    };
    let cancelled_ret = fail_ret.clone();
    if cancellable {
        out.push_str(&crate::backends::ffi::template_env::render(
            "cancel_state_resolve.jinja",
            crate::alef_context! {
                fail_ret => &fail_ret,
                token => crate::backends::ffi::cancel_token_param(&method.params),
            },
        ));
    }

    // Each entry is an `Option<HandleRequest>` array element, not a `.push()` statement: a
    // `Vec::with_capacity(n)` immediately followed by unconditional `.push()` calls trips
    // `clippy::vec_init_then_push`, and this consumer's `perf = deny` makes that a hard
    // compile error, not a lint. `[...].into_iter().flatten().collect()` builds the same
    // `Vec<HandleRequest>` from a mix of unconditional (`Some(..)`) and optional
    // (`if .. { Some(..) } else { None }`) entries without ever calling `.push()`. ~keep
    let mut handle_requests = Vec::new();
    let is_owned_receiver = method.receiver.as_ref() == Some(&ReceiverKind::Owned);
    if !method.is_static && !is_owned_receiver {
        handle_requests.push(format!(
            "        Some(HandleRequest {{ handle: this, expected_type: std::any::TypeId::of::<{handle_qualified}>() }})"
        ));
    }
    handle_requests.extend(
        self::handle_requests(&method.params, core_import, path_map, enum_names)
            .into_iter()
            .map(|request| format!("        {request}")),
    );
    if !handle_requests.is_empty() || method.receiver.as_ref() == Some(&ReceiverKind::Owned) {
        out.push_str(&crate::backends::ffi::template_env::render(
            "handle_acquisition.rs.jinja",
            crate::alef_context! {
                has_requests => !handle_requests.is_empty(),
                requests => handle_requests.join(",\n"),
                fail_ret => fail_ret.clone(),
                owned_handle => is_owned_receiver.then_some("this"),
                cancelled_release => (cancellable && is_owned_receiver)
                    .then(|| format!("let _ = remove_handle::<{handle_qualified}>(this);")),
                cancellable => cancellable,
            },
        ));
    }

    let release_receiver = !method.is_static && releases_receiver(typ, method.receiver.as_ref());
    if !method.is_static {
        let receiver_kind = method.receiver.as_ref().unwrap_or(&ReceiverKind::Ref);
        let null_check = if typ.has_lifetime_params {
            match receiver_kind {
                ReceiverKind::Ref | ReceiverKind::RefMut => crate::backends::ffi::template_env::render(
                    "snapshot_handle_self_ref.jinja",
                    crate::alef_context! {
                        fail_ret => fail_ret,
                        qualified => qualified_with_lifetime.clone(),
                        handle_qualified => handle_qualified.clone(),
                    },
                ),
                ReceiverKind::Owned => crate::backends::ffi::template_env::render(
                    "snapshot_handle_self_owned.jinja",
                    crate::alef_context! {
                        fail_ret => fail_ret,
                        qualified => qualified_with_lifetime.clone(),
                        handle_qualified => handle_qualified.clone(),
                    },
                ),
            }
        } else {
            match receiver_kind {
                ReceiverKind::Ref => crate::backends::ffi::template_env::render(
                    "null_check_self_ref.jinja",
                    crate::alef_context! {
                        fail_ret => fail_ret,
                        qualified => qualified.clone(),
                        release => release_receiver,
                    },
                ),
                ReceiverKind::RefMut => crate::backends::ffi::template_env::render(
                    "null_check_self_mut.jinja",
                    crate::alef_context! { fail_ret => fail_ret, qualified => qualified.clone() },
                ),
                ReceiverKind::Owned => crate::backends::ffi::template_env::render(
                    "null_check_self_owned.jinja",
                    crate::alef_context! { fail_ret => fail_ret, qualified => qualified.clone() },
                ),
            }
        };
        out.push_str(&crate::backends::ffi::template_env::render(
            "code_line.jinja",
            crate::alef_context! { content => null_check },
        ));
    }

    for p in &method.params {
        out.push_str(&crate::backends::ffi::template_env::render(
            "emitted_code_block.jinja",
            crate::alef_context! {
                content => gen_param_conversion_with_enums(p, &ParamConversionContext {
                    has_error,
                    is_bytes_result,
                    return_type: &method.return_type,
                    ffi_return_type: return_type.as_deref(),
                    core_import,
                    path_map,
                    enum_names,
                    clone_types,
                }),
            },
        ));
    }
    let released = release_receiver
        .then_some("this")
        .into_iter()
        .chain(released_params(&method.params, enum_names, clone_types))
        .collect::<Vec<_>>();
    render_handle_release(&mut out, &released);

    for p in &method.params {
        if matches!(p.ty, TypeRef::Map(_, _))
            && !p.optional
            && p.is_ref
            && p.map_is_btree
            && !param_has_explicit_newtype(p)
        {
            let rs = format!("{}_rs", p.name);
            let btree = format!("{}_btree", p.name);
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_btree_binding.jinja",
                crate::alef_context! {
                    btree => btree,
                    rs => rs,
                },
            ));
        }
    }

    let arg_names: Vec<String> = method
        .params
        .iter()
        .map(|p| {
            let rs = format!("{}_rs", p.name);
            match &p.ty {
                TypeRef::Path if !p.optional => {
                    if p.is_ref {
                        format!("{rs}.as_path()")
                    } else {
                        rs
                    }
                }
                TypeRef::Named(_) if !p.optional => {
                    if p.is_mut || is_owned_receiver || !p.is_ref {
                        rs
                    } else {
                        format!("&{rs}")
                    }
                }
                TypeRef::String | TypeRef::Char if !p.optional => {
                    if p.is_ref {
                        format!("&{rs}")
                    } else if p.core_wrapper == CoreWrapper::Cow {
                        format!("{rs}.into()")
                    } else {
                        rs
                    }
                }
                // A borrowed byte param is bound as `&[u8]` already; re-borrowing it would
                // reintroduce the indirection the conversion just avoided. ~keep
                TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => {
                    core_bytes_from_owned(&rs, p.optional, p.is_ref)
                }
                TypeRef::Bytes if !p.optional => rs,
                TypeRef::Bytes if p.optional => rs,
                TypeRef::String | TypeRef::Char if p.optional => {
                    if p.is_ref {
                        super::params::optional_borrowed_param_call_arg(p, &rs)
                    } else if p.core_wrapper == CoreWrapper::Cow {
                        format!("{rs}.map(std::borrow::Cow::Owned)")
                    } else {
                        rs
                    }
                }
                TypeRef::Path if p.optional => {
                    if p.is_ref {
                        format!("{rs}.as_ref().map(|s| std::path::Path::new(s.as_str()))")
                    } else {
                        rs
                    }
                }
                TypeRef::Json if !p.optional => {
                    if p.is_ref {
                        format!("&{rs}")
                    } else {
                        rs
                    }
                }
                TypeRef::Json if p.optional => {
                    if p.is_ref {
                        format!("{rs}.as_ref()")
                    } else {
                        rs
                    }
                }
                TypeRef::Vec(_inner) if !p.optional => {
                    if p.is_mut {
                        format!("&mut {rs}")
                    } else if p.is_ref && p.vec_inner_is_ref {
                        format!("&{rs}.iter().map(|s| s.as_str()).collect::<Vec<&str>>()")
                    } else if p.is_ref {
                        format!("&{rs}")
                    } else {
                        rs
                    }
                }
                TypeRef::Map(_, _) if !p.optional => {
                    if p.is_mut {
                        format!("&mut {rs}")
                    } else if p.is_ref && p.map_is_btree && !param_has_explicit_newtype(p) {
                        format!("&{}_btree", p.name)
                    } else if p.is_ref {
                        format!("&{rs}")
                    } else if p.map_is_btree && !param_has_explicit_newtype(p) {
                        format!("{rs}.into_iter().collect::<std::collections::BTreeMap<_, _>>()")
                    } else {
                        rs
                    }
                }
                TypeRef::Vec(_) if p.optional => {
                    if p.is_mut {
                        format!("{rs}.as_deref_mut()")
                    } else if p.is_ref {
                        format!("{rs}.as_deref()")
                    } else {
                        rs
                    }
                }
                TypeRef::Map(_, _) if p.optional => {
                    if p.is_mut {
                        format!("{rs}.as_deref_mut()")
                    } else if p.is_ref {
                        format!("{rs}.as_ref()")
                    } else {
                        rs
                    }
                }
                _ => rs,
            }
        })
        .collect();
    let call_args = arg_names.join(", ");

    // ~keep A void, non-fallible return needs no `let result = …;` binding at all — the call is
    // already a valid statement/tail-expression and there is nothing to convert or propagate.
    let can_inline = (is_passthrough_return(&method.return_type) || is_void_return(&method.return_type))
        && !is_bytes_result
        && !has_error
        && !returns_ref
        && !method.returns_cow
        && method.return_newtype_wrapper.is_none();

    // Skipped when `can_inline_trivially`: the header already embeds the call directly in
    // `AssertUnwindSafe(inline_callee)` (see the comment on `can_inline_trivially` above), so
    // emitting `static_method_call.jinja`'s call expression here too would duplicate it.
    if !can_inline_trivially {
        if method.is_async {
            let future = if method.is_static {
                format!("{qualified}::{method_name}({call_args}).await")
            } else {
                format!("obj.{method_name}({call_args}).await")
            };
            let call = if cancellable {
                cancellable_block_on(&future, &cancelled_ret)
            } else {
                format!("alef_block_on(get_ffi_runtime(), async {{ {future} }})")
            };
            if can_inline {
                out.push_str(&crate::backends::ffi::template_env::render(
                    "call_inline.jinja",
                    crate::alef_context! { call => call },
                ));
            } else {
                out.push_str(&crate::backends::ffi::template_env::render(
                    "call_with_result.jinja",
                    crate::alef_context! { call => call },
                ));
            }
        } else if method.is_static {
            if can_inline {
                out.push_str(&crate::backends::ffi::template_env::render("static_method_call.jinja", crate::alef_context! { qualified => qualified.clone(), method_name => method_name.clone(), call_args => call_args.clone() }));
            } else {
                out.push_str(&crate::backends::ffi::template_env::render("static_method_call_result.jinja", crate::alef_context! { qualified => qualified.clone(), method_name => method_name.clone(), call_args => call_args.clone() }));
            }
        } else if method_name == "drop" {
            out.push_str("    std::mem::drop(obj);\n");
        } else if can_inline {
            out.push_str(&crate::backends::ffi::template_env::render(
                "instance_method_call.jinja",
                crate::alef_context! { method_name => method_name.clone(), call_args => call_args.clone() },
            ));
        } else {
            out.push_str(&crate::backends::ffi::template_env::render(
                "instance_method_call_result.jinja",
                crate::alef_context! { method_name => method_name.clone(), call_args => call_args.clone() },
            ));
        }
    }

    if is_bytes_result {
        out.push_str(&crate::backends::ffi::template_env::render(
            "bytes_result_match.jinja",
            crate::alef_context! { has_error, is_optional => is_optional_bytes_result },
        ));
    } else {
        let result_expr = method
            .return_newtype_wrapper
            .as_ref()
            .map(|wrapper| crate::codegen::conversions::helpers::apply_newtype_from_core("result", wrapper))
            .unwrap_or_else(|| "result".to_string());
        if returns_ref && !has_error {
            match &method.return_type {
                TypeRef::String => {
                    out.push_str("    let result = result.to_owned();\n");
                }
                TypeRef::Char => {
                    // `char: Copy` — `.clone()` on `&char` triggers clippy::noop_method_call.
                    out.push_str("    let result = *result;\n");
                }
                TypeRef::Vec(_) => {
                    out.push_str("    let result = result.to_vec();\n");
                }
                TypeRef::Map(_, _) => {
                    out.push_str("    let result = result.clone();\n");
                }
                TypeRef::Named(_) => {
                    out.push_str("    let result = result.clone();\n");
                }
                TypeRef::Optional(inner) => match inner.as_ref() {
                    TypeRef::String => {
                        out.push_str("    let result = result.map(str::to_owned);\n");
                    }
                    TypeRef::Named(_) | TypeRef::Char | TypeRef::Vec(_) | TypeRef::Map(_, _) => {
                        out.push_str("    let result = result.cloned();\n");
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if method.returns_cow && !has_error {
            match &method.return_type {
                TypeRef::Optional(_) => out.push_str("    let result = result.map(|v| v.into_owned());\n"),
                _ => out.push_str("    let result = result.into_owned();\n"),
            }
        }
        let returns_serialized_self =
            typ.has_lifetime_params && matches!(&method.return_type, TypeRef::Named(name) if name == type_name);
        if has_error {
            if is_void_return(&method.return_type) {
                out.push_str(&crate::backends::ffi::template_env::render(
                    "error_match_void.jinja",
                    crate::alef_context! {},
                ));
            } else {
                let val_expr = method
                    .return_newtype_wrapper
                    .as_ref()
                    .map(|wrapper| crate::codegen::conversions::helpers::apply_newtype_from_core("val", wrapper))
                    .unwrap_or_else(|| "val".to_string());
                let ok_body = if returns_serialized_self {
                    crate::backends::ffi::template_env::render(
                        "serialized_value_to_c.jinja",
                        crate::alef_context! { value => &val_expr, indent => "            " },
                    )
                } else {
                    gen_owned_value_to_c(&val_expr, &method.return_type, "            ", enum_names, &fn_name)
                };
                out.push_str(&crate::backends::ffi::template_env::render(
                    "error_match_non_void.jinja",
                    crate::alef_context! {
                        ok_body => ok_body,
                        null_ret => null_return_value(&method.return_type),
                    },
                ));
            }
        } else if is_void_return(&method.return_type) {
        } else if can_inline {
        } else if returns_serialized_self {
            out.push_str(&crate::backends::ffi::template_env::render(
                "serialized_value_to_c.jinja",
                crate::alef_context! { value => &result_expr, indent => "    " },
            ));
        } else {
            out.push_str(&crate::backends::ffi::template_env::render(
                "emitted_code_block.jinja",
                crate::alef_context! {
                    content => gen_owned_value_to_c(&result_expr, &method.return_type, "    ", enum_names, &fn_name),
                },
            ));
        }
    }

    out.push_str(&gen_function_wrapper_footer(
        &return_type,
        &method.return_type,
        has_error || is_bytes_result,
        can_inline_trivially,
    ));
    out
}

/// `block_on` raced against the wrapper's cancel token, resolved into `alef_cancel` at the top of
/// the body so the handle-lock wait shares it. The `None` arm leaves the failure return to the
/// caller: `alef_block_on_in` has already recorded why (`Cancelled`).
pub(super) fn cancellable_block_on(future: &str, fail_ret: &str) -> String {
    format!(
        "match alef_block_on_in(get_ffi_runtime(), alef_cancel.as_ref(), async {{ {future} }}) {{ Some(value) => value, None => {{ {fail_ret} }} }}"
    )
}

pub(super) fn cancellable_doc(doc: &str, base_symbol: &str, prefix: &str, params: &[ParamDef]) -> String {
    let token = crate::backends::ffi::cancel_token_param(params);
    let new_symbol = c_consumer::cancel_token_new_symbol(prefix);
    let cancel_symbol = c_consumer::cancel_token_cancel_symbol(prefix);
    let note = format!(
        "Cancellable variant of `{base_symbol}`.\n\nTakes a trailing `{token}` created by \
         `{new_symbol}`. Tripping it with `{cancel_symbol}` from any thread aborts the blocking call, \
         which then fails with the `Cancelled` error code. Pass `0` for a call that is never cancelled."
    );
    if doc.is_empty() {
        note
    } else {
        format!("{note}\n\n{doc}")
    }
}

pub(super) fn gen_function_wrapper_footer(
    return_type: &Option<String>,
    rust_return_type: &TypeRef,
    has_status_return: bool,
    trivial_call: bool,
) -> String {
    // ~keep Every byte-buffer out-param return — `Bytes` and `Optional<Bytes>` alike —
    // declares an `i32` status in C, so its panic fallback must be `-1`, not the
    // null pointer `null_return_value` would hand back for the Rust type.
    let panic_return =
        if has_status_return && (is_void_return(rust_return_type) || returns_bytes_out_params(rust_return_type)) {
            "-1".to_string()
        } else {
            return_type.as_ref().map_or_else(
                || "()".to_string(),
                |ffi_return_type| ffi_null_return_value(rust_return_type, Some(ffi_return_type)).to_string(),
            )
        };
    // `trivial_call` mirrors `can_inline_trivially` in the callers above: when the header
    // already closed `AssertUnwindSafe(inline_callee))` and opened the `match` arms itself,
    // the footer must not re-close a closure body that was never opened. ~keep
    crate::backends::ffi::template_env::render(
        "function_wrapper_footer.jinja",
        crate::alef_context! { panic_return => panic_return, trivial_call => trivial_call },
    )
}

#[allow(clippy::too_many_arguments)]
pub(in crate::backends::ffi::gen_bindings) fn gen_free_function(
    func: &FunctionDef,
    prefix: &str,
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
    serde_names: &AHashSet<String>,
    clone_types: &AHashSet<String>,
    capsule_cfg: Option<&crate::core::config::FfiCapsuleTypeConfig>,
    returns_serialized_handle: bool,
) -> String {
    gen_free_function_impl(
        func,
        prefix,
        core_import,
        path_map,
        enum_names,
        serde_names,
        clone_types,
        capsule_cfg,
        returns_serialized_handle,
        false,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(in crate::backends::ffi::gen_bindings) fn gen_owned_free_function(
    func: &FunctionDef,
    prefix: &str,
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
    serde_names: &AHashSet<String>,
    clone_types: &AHashSet<String>,
    capsule_cfg: Option<&crate::core::config::FfiCapsuleTypeConfig>,
    returns_serialized_handle: bool,
    owned_param: &str,
) -> String {
    gen_free_function_impl(
        func,
        prefix,
        core_import,
        path_map,
        enum_names,
        serde_names,
        clone_types,
        capsule_cfg,
        returns_serialized_handle,
        false,
        Some(owned_param),
        None,
    )
}

/// The `{symbol}_owned` companion of a batch function whose input element opts into split-byte
/// transport (`Vec<T>` where `T::from_json_with_bytes` exists). It takes one handle slot per
/// element instead of serialising every element — bytes included — into the batch JSON payload,
/// mirroring the single-input `_owned` entry point.
///
/// Ownership: the array is `*mut AlefHandle`; each successfully consumed slot is zeroed as
/// ownership transfers, so a failure part-way through leaves the already-consumed slots at 0 and
/// every non-zero slot caller-owned. See the generated doc comment on the exported symbol.
#[allow(clippy::too_many_arguments)]
pub(in crate::backends::ffi::gen_bindings) fn gen_owned_batch_free_function(
    func: &FunctionDef,
    prefix: &str,
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
    serde_names: &AHashSet<String>,
    clone_types: &AHashSet<String>,
    capsule_cfg: Option<&crate::core::config::FfiCapsuleTypeConfig>,
    returns_serialized_handle: bool,
    owned_batch_param: &str,
) -> String {
    gen_free_function_impl(
        func,
        prefix,
        core_import,
        path_map,
        enum_names,
        serde_names,
        clone_types,
        capsule_cfg,
        returns_serialized_handle,
        false,
        None,
        Some(owned_batch_param),
    )
}

/// The `{symbol}_cancellable` sibling of an async free function's export; see
/// [`gen_cancellable_method_wrapper`]. `None` for a function that does not block on a future.
#[allow(clippy::too_many_arguments)]
pub(in crate::backends::ffi::gen_bindings) fn gen_cancellable_free_function(
    func: &FunctionDef,
    prefix: &str,
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
    serde_names: &AHashSet<String>,
    clone_types: &AHashSet<String>,
    capsule_cfg: Option<&crate::core::config::FfiCapsuleTypeConfig>,
    returns_serialized_handle: bool,
    owned_param: Option<&str>,
    owned_batch_param: Option<&str>,
) -> Option<String> {
    func.is_async.then(|| {
        gen_free_function_impl(
            func,
            prefix,
            core_import,
            path_map,
            enum_names,
            serde_names,
            clone_types,
            capsule_cfg,
            returns_serialized_handle,
            true,
            owned_param,
            owned_batch_param,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn gen_free_function_impl(
    func: &FunctionDef,
    prefix: &str,
    core_import: &str,
    path_map: &AHashMap<String, String>,
    enum_names: &AHashSet<String>,
    serde_names: &AHashSet<String>,
    clone_types: &AHashSet<String>,
    capsule_cfg: Option<&crate::core::config::FfiCapsuleTypeConfig>,
    returns_serialized_handle: bool,
    cancellable: bool,
    owned_param: Option<&str>,
    owned_batch_param: Option<&str>,
) -> String {
    let base_ffi_name = c_consumer::free_function_symbol(prefix, &func.name);
    let export_name = if owned_param.is_some() || owned_batch_param.is_some() {
        format!("{base_ffi_name}_owned")
    } else {
        base_ffi_name.clone()
    };
    let ffi_name = if cancellable {
        c_consumer::cancellable_symbol(&export_name)
    } else {
        export_name
    };
    let core_fn_path = {
        let path = func.rust_path.replace('-', "_");
        if path.starts_with(core_import) {
            path
        } else {
            format!("{core_import}::{}", func.name)
        }
    };
    let func_name = &func.name;

    let doc_comment = ffi_doxygen_block(&if cancellable {
        cancellable_doc(&func.doc, &base_ffi_name, prefix, &func.params)
    } else if let Some(param) = owned_param {
        format!(
            "{}\n\nThe {param} pointer must address a writable handle. The slot is cleared when ownership transfers, even if extraction fails. A nonzero handle remains caller-owned.",
            func.doc
        )
    } else if let Some(param) = owned_batch_param {
        format!(
            "{}\n\nThe {param} pointer must address a writable array of `{param}_len` handle slots. Each consumed slot is set to zero when ownership transfers, even if extraction fails; a non-zero slot remains caller-owned and must be freed by the caller. A null array with a non-zero `{param}_len` is an error.",
            func.doc
        )
    } else {
        func.doc.clone()
    });

    let has_error = func.error_type.is_some();

    let is_bytes_result = returns_bytes_out_params(&func.return_type);
    let is_optional_bytes_result = is_bytes_result && matches!(func.return_type, TypeRef::Optional(_));

    let ffi_param_count = func.params.len()
        + func.params.iter().filter(|p| matches!(p.ty, TypeRef::Bytes)).count()
        + if is_bytes_result { 3 } else { 0 }
        + usize::from(cancellable)
        + usize::from(owned_batch_param.is_some());
    let allow_clippy = if ffi_param_count > 7 {
        Some("clippy::too_many_arguments".to_string())
    } else {
        None
    };

    let ret_type = if is_bytes_result {
        "i32".to_string()
    } else if has_error && is_void_return(&func.return_type) {
        "i32".to_string()
    } else if let Some(cfg) = capsule_cfg {
        super::super::capsule::capsule_c_return_type(cfg)
    } else {
        c_return_type_with_paths(&func.return_type, core_import, path_map).into_owned()
    };

    let return_needs_non_serde_named = return_type_needs_non_serde_named(&func.return_type, serde_names);
    let will_be_unimplemented = (func.sanitized && !sanitized_recoverable(func)) || return_needs_non_serde_named;

    // See the mirrored comment on `can_inline_trivially` in `gen_method_wrapper` above: a
    // zero-param free function with a trivially inlinable call reduces the closure body to a
    // bare `core_fn_path()`, tripping `clippy::redundant_closure`. `returns_c_char` is excluded
    // because `free_function_header.jinja` injects a `set_last_return_len(...)` statement into
    // the closure body for that case, so the body would no longer be just the call. ~keep
    let can_inline_trivially = func.params.is_empty()
        && !func.is_async
        && !cancellable
        && !will_be_unimplemented
        && !is_bytes_result
        && !has_error
        && !func.returns_ref
        && !func.returns_cow
        && func.return_newtype_wrapper.is_none()
        && !returns_c_char(&func.return_type)
        && (is_passthrough_return(&func.return_type) || is_void_return(&func.return_type));
    let inline_callee = can_inline_trivially.then(|| core_fn_path.clone());

    let mut params = Vec::new();
    for p in &func.params {
        let param_name = if will_be_unimplemented {
            format!("_{}", p.name)
        } else {
            p.name.clone()
        };
        if owned_param == Some(p.name.as_str()) {
            params.push(format!("    {param_name}: *mut AlefHandle"));
            continue;
        }
        if owned_batch_param == Some(p.name.as_str()) {
            params.push(format!("    {param_name}: *mut AlefHandle"));
            if will_be_unimplemented {
                params.push(format!("    _{param_name}_len: usize"));
            } else {
                params.push(format!("    {param_name}_len: usize"));
            }
            continue;
        }
        params.push(format!(
            "    {}: {}",
            param_name,
            crate::backends::ffi::type_map::c_param_type_with_paths_and_enums(
                &p.ty,
                core_import,
                path_map,
                enum_names,
                p.is_mut,
            )
        ));
        if matches!(p.ty, TypeRef::Bytes) {
            let len_param_name = if will_be_unimplemented {
                format!("_{}_len", p.name)
            } else {
                format!("{}_len", p.name)
            };
            params.push(format!("    {}: usize", len_param_name));
        }
    }
    if is_bytes_result {
        let pfx = if will_be_unimplemented { "_" } else { "" };
        params.push(format!("    {pfx}out_ptr: *mut *mut u8"));
        params.push(format!("    {pfx}out_len: *mut usize"));
        params.push(format!("    {pfx}out_cap: *mut usize"));
    }
    if cancellable {
        let pfx = if will_be_unimplemented { "_" } else { "" };
        let token = crate::backends::ffi::cancel_token_param(&func.params);
        params.push(format!("    {pfx}{token}: AlefHandle"));
    }

    let return_type = if is_void_return(&func.return_type) && !has_error {
        None
    } else {
        Some(ret_type.clone())
    };

    let header = crate::backends::ffi::template_env::render(
        "free_function_header.jinja",
        crate::alef_context! {
            doc_comment => doc_comment.trim_end(),
            allow_clippy => allow_clippy,
            fn_name => ffi_name.clone(),
            params => params,
            return_type => return_type,
            source_cfg => func.cfg.as_deref().unwrap_or(""),
            // The `_len` companion exists under the base symbol only and every host calls that one, also
            // after the `_owned` and `_cancellable` siblings. ~keep
            return_len_key => returns_c_char(&func.return_type).then_some(base_ffi_name.as_str()),
            inline_callee => inline_callee.clone(),
        },
    );

    let mut out = header;

    if will_be_unimplemented {
        out.push_str(&gen_ffi_unimplemented_body(
            if is_bytes_result {
                &TypeRef::Unit
            } else {
                &func.return_type
            },
            func_name,
            has_error || is_bytes_result,
        ));
        out.push_str(&gen_function_wrapper_footer(
            &return_type,
            &func.return_type,
            has_error || is_bytes_result,
            false,
        ));
        return out;
    }

    if is_bytes_result {
        out.push_str(&crate::backends::ffi::template_env::render(
            "bytes_result_null_check.jinja",
            crate::alef_context! {},
        ));
    }

    let fail_ret = if is_bytes_result || (has_error && is_void_return(&func.return_type)) {
        "return -1;".to_string()
    } else if is_void_return(&func.return_type) {
        "return;".to_string()
    } else if capsule_cfg.is_some() {
        "return std::ptr::null();".to_string()
    } else {
        format!("return {};", null_return_value(&func.return_type))
    };
    let cancelled_ret = fail_ret.clone();
    if cancellable {
        out.push_str(&crate::backends::ffi::template_env::render(
            "cancel_state_resolve.jinja",
            crate::alef_context! {
                fail_ret => &fail_ret,
                token => crate::backends::ffi::cancel_token_param(&func.params),
            },
        ));
    }
    // See the mirrored method-wrapper block above: entries are `Option<HandleRequest>` array
    // elements consumed via `.into_iter().flatten().collect()`, not `.push()` statements, so
    // this never trips `clippy::vec_init_then_push`. ~keep
    let mut handle_requests = Vec::new();
    for parameter in &func.params {
        if owned_param == Some(parameter.name.as_str()) || owned_batch_param == Some(parameter.name.as_str()) {
            continue;
        }
        let Some(type_name) = named_handle_type(&parameter.ty) else {
            continue;
        };
        if enum_names.contains(type_name) {
            continue;
        }
        let request = format!(
            "HandleRequest {{ handle: {}, expected_type: std::any::TypeId::of::<{}>() }}",
            parameter.name,
            named_type_path(type_name, core_import, path_map)
        );
        if parameter.optional {
            handle_requests.push(format!(
                "        if {} != 0 {{ Some({request}) }} else {{ None }}",
                parameter.name
            ));
        } else {
            handle_requests.push(format!("        Some({request})"));
        }
    }
    if !handle_requests.is_empty() {
        out.push_str(&crate::backends::ffi::template_env::render(
            "handle_acquisition.rs.jinja",
            crate::alef_context! {
                has_requests => !handle_requests.is_empty(),
                requests => handle_requests.join(",\n"),
                fail_ret => fail_ret,
                owned_handle => Option::<&str>::None,
                cancellable => cancellable,
            },
        ));
    }

    for p in func
        .params
        .iter()
        .filter(|p| owned_param != Some(p.name.as_str()) && owned_batch_param != Some(p.name.as_str()))
    {
        out.push_str(&crate::backends::ffi::template_env::render(
            "emitted_code_block.jinja",
            crate::alef_context! {
                content => gen_param_conversion_with_enums(p, &ParamConversionContext {
                    has_error,
                    is_bytes_result,
                    return_type: &func.return_type,
                    ffi_return_type: return_type.as_deref(),
                    core_import,
                    path_map,
                    enum_names,
                    clone_types,
                }),
            },
        ));
    }
    let released = released_params(&func.params, enum_names, clone_types)
        .filter(|name| owned_param != Some(*name) && owned_batch_param != Some(*name))
        .collect::<Vec<_>>();
    render_handle_release(&mut out, &released);
    if let Some(name) = owned_batch_param {
        let param = func
            .params
            .iter()
            .find(|p| p.name == name)
            .expect("owned batch parameter is present");
        let TypeRef::Vec(inner) = &param.ty else {
            unreachable!("owned batch parameter is a Vec")
        };
        let TypeRef::Named(typ) = inner.as_ref() else {
            unreachable!("owned batch element is named")
        };
        let typ = named_type_path(typ, core_import, path_map);
        out.push_str(&format!(
            "        if {name}.is_null() && {name}_len != 0 {{\n            set_last_error(ALEF_INVALID_HANDLE_ERROR, \"Null batch handle array with non-zero length for '{name}'\");\n            {fail_ret}\n        }}\n        let mut {name}_rs: Vec<{typ}> = Vec::with_capacity({name}_len);\n        if !{name}.is_null() {{\n            for __alef_i in 0..{name}_len {{\n                // SAFETY: the caller supplies `{name}_len` writable handle slots.\n                let __alef_handle = unsafe {{ *{name}.add(__alef_i) }};\n                if __alef_handle == 0 {{\n                    set_last_error(ALEF_INVALID_HANDLE_ERROR, \"Null element in '{name}'\");\n                    {fail_ret}\n                }}\n                match take_handle::<{typ}>(__alef_handle) {{\n                    Ok(value) => {{\n                        // Ownership moved out; zero the slot so a mid-batch failure leaves the\n                        // caller able to free every still-non-zero slot exactly once.\n                        unsafe {{ *{name}.add(__alef_i) = 0 }};\n                        {name}_rs.push(value);\n                    }}\n                    Err(error) => {{ set_handle_error(&error); {fail_ret} }}\n                }}\n            }}\n        }}\n"
        ));
    }
    if let Some(name) = owned_param {
        let p = func
            .params
            .iter()
            .find(|p| p.name == name)
            .expect("owned parameter is present");
        let TypeRef::Named(typ) = &p.ty else {
            unreachable!("owned parameter is named")
        };
        let typ = named_type_path(typ, core_import, path_map);
        out.push_str(&format!(
            "        if {name}.is_null() {{\n            set_last_error(ALEF_INVALID_HANDLE_ERROR, \"Null ownership slot for '{name}'\");\n            {fail_ret}\n        }}\n        // SAFETY: the caller supplies a writable, exclusively borrowed handle slot.\n        let {name}_rs = match take_handle::<{typ}>(unsafe {{ *{name} }}) {{\n            Ok(value) => {{\n                unsafe {{ *{name} = 0 }};\n                value\n            }}\n            Err(error) => {{ set_handle_error(&error); {fail_ret} }}\n        }};\n"
        ));
    }

    for p in &func.params {
        if matches!(p.ty, TypeRef::Map(_, _))
            && !p.optional
            && p.is_ref
            && p.map_is_btree
            && !param_has_explicit_newtype(p)
        {
            let rs = format!("{}_rs", p.name);
            let btree = format!("{}_btree", p.name);
            out.push_str(&crate::backends::ffi::template_env::render(
                "ffi_btree_binding.jinja",
                crate::alef_context! {
                    btree => btree,
                    rs => rs,
                },
            ));
        }
    }

    let arg_names: Vec<String> = func
        .params
        .iter()
        .map(|p| {
            let rs = format!("{}_rs", p.name);
            match &p.ty {
                TypeRef::Path if !p.optional => {
                    if p.is_ref {
                        format!("{rs}.as_path()")
                    } else {
                        rs
                    }
                }
                TypeRef::String | TypeRef::Char if !p.optional => {
                    if p.is_ref {
                        format!("&{rs}")
                    } else if p.core_wrapper == CoreWrapper::Cow {
                        format!("{rs}.into()")
                    } else {
                        rs
                    }
                }
                // A borrowed byte param is bound as `&[u8]` already; re-borrowing it would
                // reintroduce the indirection the conversion just avoided. ~keep
                TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => {
                    core_bytes_from_owned(&rs, p.optional, p.is_ref)
                }
                TypeRef::Bytes if !p.optional => rs,
                TypeRef::Named(_) if !p.optional => {
                    if p.is_mut || !p.is_ref {
                        rs
                    } else {
                        format!("&{rs}")
                    }
                }
                TypeRef::Bytes if p.optional => rs,
                TypeRef::String | TypeRef::Char if p.optional => {
                    if p.is_ref {
                        super::params::optional_borrowed_param_call_arg(p, &rs)
                    } else if p.core_wrapper == CoreWrapper::Cow {
                        format!("{rs}.map(std::borrow::Cow::Owned)")
                    } else {
                        rs
                    }
                }
                TypeRef::Path if p.optional => {
                    if p.is_ref {
                        format!("{rs}.as_ref().map(|s| std::path::Path::new(s.as_str()))")
                    } else {
                        rs
                    }
                }
                TypeRef::Json if !p.optional => {
                    if p.is_ref {
                        format!("&{rs}")
                    } else {
                        rs
                    }
                }
                TypeRef::Json if p.optional => {
                    if p.is_ref {
                        format!("{rs}.as_ref()")
                    } else {
                        rs
                    }
                }
                TypeRef::Vec(_inner) if !p.optional => {
                    if p.is_mut {
                        format!("&mut {rs}")
                    } else if p.is_ref && p.vec_inner_is_ref {
                        format!("&{rs}.iter().map(|s| s.as_str()).collect::<Vec<&str>>()")
                    } else if p.is_ref {
                        format!("&{rs}")
                    } else {
                        rs
                    }
                }
                TypeRef::Map(_, _) if !p.optional => {
                    if p.is_mut {
                        format!("&mut {rs}")
                    } else if p.is_ref && p.map_is_btree && !param_has_explicit_newtype(p) {
                        format!("&{}_btree", p.name)
                    } else if p.is_ref {
                        format!("&{rs}")
                    } else if p.map_is_btree && !param_has_explicit_newtype(p) {
                        format!("{rs}.into_iter().collect::<std::collections::BTreeMap<_, _>>()")
                    } else {
                        rs
                    }
                }
                TypeRef::Vec(_) if p.optional => {
                    if p.is_mut {
                        format!("{rs}.as_deref_mut()")
                    } else if p.is_ref {
                        format!("{rs}.as_deref()")
                    } else {
                        rs
                    }
                }
                TypeRef::Map(_, _) if p.optional => {
                    if p.is_mut {
                        format!("{rs}.as_deref_mut()")
                    } else if p.is_ref {
                        format!("{rs}.as_ref()")
                    } else {
                        rs
                    }
                }
                _ => rs,
            }
        })
        .collect();
    let call_args = arg_names.join(", ");

    // ~keep A void, non-fallible return needs no `let result = …;` binding at all — the call is
    // already a valid statement/tail-expression and there is nothing to convert or propagate.
    let can_inline_fn = (is_passthrough_return(&func.return_type) || is_void_return(&func.return_type))
        && !is_bytes_result
        && !has_error
        && !func.returns_ref
        && !func.returns_cow
        && func.return_newtype_wrapper.is_none();

    // Skipped when `can_inline_trivially`: the header already embeds the call directly in
    // `AssertUnwindSafe(inline_callee)` (see the comment on `can_inline_trivially` above).
    if !can_inline_trivially {
        if func.is_async {
            let future = format!("{core_fn_path}({call_args}).await");
            let call = if cancellable {
                cancellable_block_on(&future, &cancelled_ret)
            } else {
                format!("alef_block_on(get_ffi_runtime(), async {{ {future} }})")
            };
            if can_inline_fn {
                out.push_str(&crate::backends::ffi::template_env::render(
                    "call_inline.jinja",
                    crate::alef_context! { call => call },
                ));
            } else {
                out.push_str(&crate::backends::ffi::template_env::render(
                    "call_with_result.jinja",
                    crate::alef_context! { call => call },
                ));
            }
        } else if can_inline_fn {
            out.push_str(&crate::backends::ffi::template_env::render(
                "call_inline.jinja",
                crate::alef_context! { call => format!("{core_fn_path}({call_args})") },
            ));
        } else {
            out.push_str(&crate::backends::ffi::template_env::render(
                "call_with_result.jinja",
                crate::alef_context! { call => format!("{core_fn_path}({call_args})") },
            ));
        }
    }

    if is_bytes_result {
        out.push_str(&crate::backends::ffi::template_env::render(
            "bytes_result_match.jinja",
            crate::alef_context! { has_error, is_optional => is_optional_bytes_result },
        ));
    } else {
        let result_expr = func
            .return_newtype_wrapper
            .as_ref()
            .map(|wrapper| crate::codegen::conversions::helpers::apply_newtype_from_core("result", wrapper))
            .unwrap_or_else(|| "result".to_string());
        if func.returns_ref
            && !has_error
            && matches!(&func.return_type, TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Named(_)))
        {
            out.push_str("    let result = result.cloned();\n");
        }
        if func.returns_cow && !has_error {
            match &func.return_type {
                TypeRef::Optional(_) => out.push_str("    let result = result.map(|v| v.into_owned());\n"),
                _ => out.push_str("    let result = result.into_owned();\n"),
            }
        }
        if has_error {
            if is_void_return(&func.return_type) {
                out.push_str(&crate::backends::ffi::template_env::render(
                    "error_match_void.jinja",
                    crate::alef_context! {},
                ));
            } else {
                let val_expr = func
                    .return_newtype_wrapper
                    .as_ref()
                    .map(|wrapper| crate::codegen::conversions::helpers::apply_newtype_from_core("val", wrapper))
                    .unwrap_or_else(|| "val".to_string());
                let ok_body = if returns_serialized_handle {
                    crate::backends::ffi::template_env::render(
                        "serialized_value_to_c.jinja",
                        crate::alef_context! { value => &val_expr, indent => "            " },
                    )
                } else if capsule_cfg.is_some() {
                    format!(
                        "            {}",
                        super::super::capsule::capsule_into_raw_expr(&val_expr)
                    )
                } else if returns_c_char(&func.return_type) {
                    gen_owned_c_char_to_c_with_len(&val_expr, &func.return_type, "            ", &base_ffi_name)
                } else {
                    gen_owned_value_to_c(&val_expr, &func.return_type, "            ", enum_names, &ffi_name)
                };
                let null_ret = if capsule_cfg.is_some() {
                    "std::ptr::null()"
                } else {
                    null_return_value(&func.return_type)
                };
                out.push_str(&crate::backends::ffi::template_env::render(
                    "error_match_non_void.jinja",
                    crate::alef_context! {
                        ok_body => ok_body,
                        null_ret => null_ret,
                    },
                ));
            }
        } else if is_void_return(&func.return_type) {
        } else if can_inline_fn {
        } else {
            let content = if returns_serialized_handle {
                crate::backends::ffi::template_env::render(
                    "serialized_value_to_c.jinja",
                    crate::alef_context! { value => &result_expr, indent => "    " },
                )
            } else if capsule_cfg.is_some() {
                format!("    {}", super::super::capsule::capsule_into_raw_expr(&result_expr))
            } else if returns_c_char(&func.return_type) {
                gen_owned_c_char_to_c_with_len(&result_expr, &func.return_type, "    ", &base_ffi_name)
            } else {
                gen_owned_value_to_c(&result_expr, &func.return_type, "    ", enum_names, &ffi_name)
            };
            out.push_str(&crate::backends::ffi::template_env::render(
                "emitted_code_block.jinja",
                crate::alef_context! {
                    content => content,
                },
            ));
        }
    }

    out.push_str(&gen_function_wrapper_footer(
        &return_type,
        &func.return_type,
        has_error || is_bytes_result,
        can_inline_trivially,
    ));
    out
}
